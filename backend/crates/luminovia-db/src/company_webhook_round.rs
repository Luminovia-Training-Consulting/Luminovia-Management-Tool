//! One finite, sequential dispatch round for company course webhooks.
//! All capabilities are injected; no network, secret, or database access lives here.

use std::future::Future;

const MAX_BATCH: usize = 10;
const MAX_BODY_BYTES: usize = 65_536;

#[derive(Clone, PartialEq, Eq)]
pub struct WebhookLease {
    pub id: String,
    pub token: String,
    pub destination: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct SignedEnvelope {
    pub destination: String,
    pub body: String,
    pub event_id: String,
    pub timestamp: String,
    pub signature: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebhookResult {
    Delivered,
    Retry,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendResult {
    Delivered,
    Retry,
    Failed,
}

pub trait WebhookQueue {
    type Error;
    fn lease<'a>(
        &'a mut self,
        destinations: &'a [String],
    ) -> impl Future<Output = Result<Option<WebhookLease>, Self::Error>> + 'a;
    fn prepare<'a>(
        &'a mut self,
        lease: &'a WebhookLease,
    ) -> impl Future<Output = Result<Option<SignedEnvelope>, Self::Error>> + 'a;
    fn finish<'a>(
        &'a mut self,
        lease: &'a WebhookLease,
        result: WebhookResult,
    ) -> impl Future<Output = Result<(), Self::Error>> + 'a;
}

pub trait ResolvedDestination {}

pub enum Resolution<D> {
    Resolved(D),
    DnsUnavailable,
    AddressDenied,
}

pub trait DestinationResolver {
    type Destination: ResolvedDestination;
    type Error;
    fn resolve<'a>(
        &'a mut self,
        alias: &'a str,
    ) -> impl Future<Output = Result<Resolution<Self::Destination>, Self::Error>> + 'a;
}

pub trait EventSender<D: ResolvedDestination> {
    type Error;
    fn send<'a>(
        &'a mut self,
        destination: &'a D,
        envelope: SignedEnvelope,
    ) -> impl Future<Output = Result<SendResult, Self::Error>> + 'a;
}

pub trait ShutdownSignal {
    fn is_shutdown(&self) -> bool;
}
impl<F: Fn() -> bool> ShutdownSignal for F {
    fn is_shutdown(&self) -> bool {
        self()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundError {
    Queue,
    Resolver,
    Sender,
    InvalidEnvelope,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RoundCounts {
    pub finished: usize,
}

impl RoundCounts {
    /// A full round may leave immediately deliverable work in the queue.
    pub fn is_full(self) -> bool {
        self.finished == MAX_BATCH
    }
}

pub async fn dispatch_round<Q, R, S, C>(
    queue: &mut Q,
    resolver: &mut R,
    sender: &mut S,
    destinations: &[String],
    shutdown: &C,
) -> Result<RoundCounts, RoundError>
where
    Q: WebhookQueue,
    R: DestinationResolver,
    S: EventSender<R::Destination>,
    C: ShutdownSignal,
{
    if destinations.is_empty() {
        return Ok(RoundCounts::default());
    }
    let mut counts = RoundCounts::default();
    while counts.finished < MAX_BATCH && !shutdown.is_shutdown() {
        let Some(lease) = queue
            .lease(destinations)
            .await
            .map_err(|_| RoundError::Queue)?
        else {
            break;
        };
        let mut outcome = WebhookResult::Cancelled;
        // Exact full alias match; unknown leases are cancelled without DNS or prepare.
        if destinations.iter().any(|name| name == &lease.destination) {
            match resolver
                .resolve(&lease.destination)
                .await
                .map_err(|_| RoundError::Resolver)?
            {
                Resolution::DnsUnavailable => outcome = WebhookResult::Retry,
                Resolution::AddressDenied => outcome = WebhookResult::Failed,
                Resolution::Resolved(destination) => {
                    // A changed alias is cancelled before inspecting any signed fields.
                    if let Some(envelope) =
                        queue.prepare(&lease).await.map_err(|_| RoundError::Queue)?
                        && envelope.destination == lease.destination
                    {
                        if !valid_envelope(&envelope) {
                            outcome = WebhookResult::Failed;
                        } else {
                            outcome = match sender
                                .send(&destination, envelope)
                                .await
                                .map_err(|_| RoundError::Sender)?
                            {
                                SendResult::Delivered => WebhookResult::Delivered,
                                SendResult::Retry => WebhookResult::Retry,
                                SendResult::Failed => WebhookResult::Failed,
                            };
                        }
                    }
                }
            }
        }
        queue
            .finish(&lease, outcome)
            .await
            .map_err(|_| RoundError::Queue)?;
        counts.finished += 1;
    }
    Ok(counts)
}

fn valid_envelope(envelope: &SignedEnvelope) -> bool {
    envelope.body.len() <= MAX_BODY_BYTES
        && !envelope.event_id.is_empty()
        && envelope.event_id.len() <= 128
        && envelope
            .event_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && !envelope.timestamp.is_empty()
        && envelope.timestamp.len() <= 12
        && envelope.timestamp.bytes().all(|b| b.is_ascii_digit())
        && envelope.signature.len() == 67
        && envelope.signature.starts_with("v1=")
        && envelope.signature[3..]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::{Cell, RefCell},
        collections::VecDeque,
        rc::Rc,
    };

    #[derive(Debug)]
    struct Pin;
    impl ResolvedDestination for Pin {}
    struct Queue {
        trace: Rc<RefCell<Vec<&'static str>>>,
        leases: VecDeque<WebhookLease>,
        prepared: VecDeque<Option<SignedEnvelope>>,
        finished: Vec<WebhookResult>,
        finish_error: bool,
        lease_names: Vec<Vec<String>>,
        prepare_refs: Vec<(String, String)>,
        finish_refs: Vec<(String, String)>,
    }
    impl WebhookQueue for Queue {
        type Error = ();
        async fn lease(&mut self, names: &[String]) -> Result<Option<WebhookLease>, ()> {
            self.trace.borrow_mut().push("lease");
            self.lease_names.push(names.to_vec());
            Ok(self.leases.pop_front())
        }
        async fn prepare(&mut self, lease: &WebhookLease) -> Result<Option<SignedEnvelope>, ()> {
            self.trace.borrow_mut().push("prepare");
            self.prepare_refs
                .push((lease.id.clone(), lease.token.clone()));
            Ok(self.prepared.pop_front().unwrap_or(None))
        }
        async fn finish(&mut self, lease: &WebhookLease, result: WebhookResult) -> Result<(), ()> {
            self.trace.borrow_mut().push("finish");
            self.finish_refs
                .push((lease.id.clone(), lease.token.clone()));
            self.finished.push(result);
            if self.finish_error { Err(()) } else { Ok(()) }
        }
    }
    struct Resolver {
        trace: Rc<RefCell<Vec<&'static str>>>,
        result: Resolution<Pin>,
    }
    impl DestinationResolver for Resolver {
        type Destination = Pin;
        type Error = ();
        async fn resolve(&mut self, alias: &str) -> Result<Resolution<Pin>, ()> {
            assert_eq!(alias, "tenant/course-sync");
            self.trace.borrow_mut().push("resolve");
            Ok(std::mem::replace(
                &mut self.result,
                Resolution::Resolved(Pin),
            ))
        }
    }
    struct Sender {
        trace: Rc<RefCell<Vec<&'static str>>>,
        result: SendResult,
        shutdown: Option<Rc<Cell<bool>>>,
        sent: usize,
    }
    impl EventSender<Pin> for Sender {
        type Error = ();
        async fn send(&mut self, _: &Pin, envelope: SignedEnvelope) -> Result<SendResult, ()> {
            self.trace.borrow_mut().push("send");
            self.sent += 1;
            assert_eq!(envelope.body, "not necessarily JSON");
            assert_eq!(envelope.signature, format!("v1={}", "a".repeat(64)));
            if let Some(s) = &self.shutdown {
                s.set(true);
            }
            Ok(self.result)
        }
    }
    fn lease(dest: &str) -> WebhookLease {
        WebhookLease {
            id: "delivery".into(),
            token: "lease".into(),
            destination: dest.into(),
        }
    }
    fn envelope(dest: &str) -> SignedEnvelope {
        SignedEnvelope {
            destination: dest.into(),
            body: "not necessarily JSON".into(),
            event_id: "event_1".into(),
            timestamp: "1795256000".into(),
            signature: format!("v1={}", "a".repeat(64)),
        }
    }
    fn setup(
        ls: Vec<WebhookLease>,
        ps: Vec<Option<SignedEnvelope>>,
        resolution: Resolution<Pin>,
    ) -> (Queue, Resolver, Sender, Rc<RefCell<Vec<&'static str>>>) {
        let trace = Rc::new(RefCell::new(Vec::new()));
        (
            Queue {
                trace: trace.clone(),
                leases: ls.into(),
                prepared: ps.into(),
                finished: vec![],
                finish_error: false,
                lease_names: vec![],
                prepare_refs: vec![],
                finish_refs: vec![],
            },
            Resolver {
                trace: trace.clone(),
                result: resolution,
            },
            Sender {
                trace: trace.clone(),
                result: SendResult::Delivered,
                shutdown: None,
                sent: 0,
            },
            trace,
        )
    }
    fn names() -> Vec<String> {
        vec!["tenant/course-sync".into()]
    }
    fn active() -> impl Fn() -> bool {
        || false
    }

    #[tokio::test]
    async fn empty_destinations_do_no_queue_work() {
        let (mut q, mut r, mut s, _) = setup(vec![lease("x")], vec![], Resolution::Resolved(Pin));
        assert_eq!(
            dispatch_round(&mut q, &mut r, &mut s, &[], &active())
                .await
                .unwrap()
                .finished,
            0
        );
        assert!(q.trace.borrow().is_empty());
    }
    #[tokio::test]
    async fn success_rechecks_then_sends_exact_signed_bytes_and_finishes() {
        let (mut q, mut r, mut s, trace) = setup(
            vec![lease("tenant/course-sync")],
            vec![Some(envelope("tenant/course-sync"))],
            Resolution::Resolved(Pin),
        );
        assert_eq!(
            dispatch_round(&mut q, &mut r, &mut s, &names(), &active())
                .await
                .unwrap()
                .finished,
            1
        );
        assert_eq!(
            &*trace.borrow(),
            &["lease", "resolve", "prepare", "send", "finish", "lease"]
        );
        assert_eq!(q.lease_names, vec![names(), names()]);
        assert_eq!(q.prepare_refs, [("delivery".into(), "lease".into())]);
        assert_eq!(q.finish_refs, [("delivery".into(), "lease".into())]);
        assert_eq!(q.finished, [WebhookResult::Delivered]);
    }
    #[tokio::test]
    async fn missing_alias_dns_denial_and_lost_authorization_finish_expected_results() {
        for (alias, resolution, prepared, expected, trace_expected) in [
            (
                "tenant/unknown",
                Resolution::Resolved(Pin),
                None,
                WebhookResult::Cancelled,
                vec!["lease", "finish", "lease"],
            ),
            (
                "tenant/course-sync",
                Resolution::DnsUnavailable,
                None,
                WebhookResult::Retry,
                vec!["lease", "resolve", "finish", "lease"],
            ),
            (
                "tenant/course-sync",
                Resolution::AddressDenied,
                None,
                WebhookResult::Failed,
                vec!["lease", "resolve", "finish", "lease"],
            ),
            (
                "tenant/course-sync",
                Resolution::Resolved(Pin),
                None,
                WebhookResult::Cancelled,
                vec!["lease", "resolve", "prepare", "finish", "lease"],
            ),
        ] {
            let (mut q, mut r, mut s, trace) =
                setup(vec![lease(alias)], vec![prepared], resolution);
            dispatch_round(&mut q, &mut r, &mut s, &names(), &active())
                .await
                .unwrap();
            assert_eq!(trace.borrow().as_slice(), trace_expected.as_slice());
            assert_eq!(q.finished, [expected]);
        }
    }
    #[tokio::test]
    async fn changed_destination_is_cancelled_before_malformed_signed_fields() {
        let mut malformed = envelope("tenant/other");
        malformed.signature = "private malformed signature".into();
        let (mut q, mut r, mut s, trace) = setup(
            vec![lease("tenant/course-sync")],
            vec![Some(malformed)],
            Resolution::Resolved(Pin),
        );
        dispatch_round(&mut q, &mut r, &mut s, &names(), &active())
            .await
            .unwrap();
        assert_eq!(q.finished, [WebhookResult::Cancelled]);
        assert_eq!(s.sent, 0);
        assert_eq!(
            &*trace.borrow(),
            &["lease", "resolve", "prepare", "finish", "lease"]
        );
        assert_eq!(q.prepare_refs, q.finish_refs);
    }
    #[tokio::test]
    async fn malformed_envelope_fails_item_without_sending_and_continues_round() {
        let mut bad = envelope("tenant/course-sync");
        bad.signature = "private malformed signature".into();
        let (mut q, mut r, mut s, _) = setup(
            vec![lease("tenant/course-sync"), lease("tenant/course-sync")],
            vec![Some(bad), Some(envelope("tenant/course-sync"))],
            Resolution::Resolved(Pin),
        );
        let counts = dispatch_round(&mut q, &mut r, &mut s, &names(), &active())
            .await
            .unwrap();
        assert_eq!(counts.finished, 2);
        assert_eq!(
            &*q.trace.borrow(),
            &[
                "lease", "resolve", "prepare", "finish", "lease", "resolve", "prepare", "send",
                "finish", "lease",
            ]
        );
        assert_eq!(
            q.finished,
            [WebhookResult::Failed, WebhookResult::Delivered]
        );
        assert_eq!(s.sent, 1);
    }
    #[tokio::test]
    async fn shutdown_during_send_finishes_current_and_does_not_lease_next() {
        let (mut q, mut r, mut s, _) = setup(
            vec![lease("tenant/course-sync"), lease("tenant/course-sync")],
            vec![Some(envelope("tenant/course-sync"))],
            Resolution::Resolved(Pin),
        );
        let stopped = Rc::new(Cell::new(false));
        s.shutdown = Some(stopped.clone());
        assert_eq!(
            dispatch_round(&mut q, &mut r, &mut s, &names(), &|| stopped.get())
                .await
                .unwrap()
                .finished,
            1
        );
        assert_eq!(
            &*q.trace.borrow(),
            &["lease", "resolve", "prepare", "send", "finish"]
        );
        assert_eq!(q.finished, [WebhookResult::Delivered]);
    }
    #[tokio::test]
    async fn finish_error_aborts_and_batch_is_capped_at_ten() {
        let (mut q, mut r, mut s, _) = setup(
            (0..11).map(|_| lease("tenant/unknown")).collect(),
            vec![],
            Resolution::Resolved(Pin),
        );
        assert_eq!(
            dispatch_round(&mut q, &mut r, &mut s, &names(), &active())
                .await
                .unwrap()
                .finished,
            10
        );
        assert_eq!(q.finished.len(), 10);
        assert_eq!(
            q.trace
                .borrow()
                .iter()
                .filter(|&&stage| stage == "lease")
                .count(),
            10
        );
        let (mut q, mut r, mut s, _) = setup(
            vec![lease("tenant/unknown")],
            vec![],
            Resolution::Resolved(Pin),
        );
        q.finish_error = true;
        assert_eq!(
            dispatch_round(&mut q, &mut r, &mut s, &names(), &active()).await,
            Err(RoundError::Queue)
        );
        assert_eq!(&*q.trace.borrow(), &["lease", "finish"]);
    }
}
