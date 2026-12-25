//! One finite, bounded notification-mail round.
//!
//! The queue and delivery are injected so this module performs no network or
//! database work itself. `NotificationDelivery::deliver` owns cancellation of
//! its SMTP future and must classify interruption before DATA as retry and at
//! or after DATA as uncertain. The coordinator deliberately never wraps that
//! future in an outer timeout, which could discard DATA-stage progress.

use std::{collections::HashSet, future::Future, time::Duration};

use serde_json::Value;
use tokio::time::{Instant, timeout};

pub use crate::invoice_repository::mail_worker::Lease as NoticeLease;

const MAX_BATCH: usize = 20;
const MAX_CALL_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_ROUND_BUDGET: Duration = Duration::from_secs(240);
const MAX_REFRESHED: u32 = 100_000;

/// Monotonic time source, injectable for deterministic orchestration tests.
pub trait RoundClock {
    fn now(&self) -> Instant;
}

pub struct TokioClock;

impl RoundClock for TokioClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// Stable delivery outcome names accepted by the outbox finish RPC.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeliveryOutcome {
    Accepted,
    Retry,
    Failed,
    Uncertain,
}

impl DeliveryOutcome {
    fn wire(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Retry => "retry",
            Self::Failed => "failed",
            Self::Uncertain => "uncertain",
        }
    }
}

/// Worker-owned reason codes only; arbitrary transport text is never persisted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeliveryReason {
    PayloadInvalid,
    SmtpRelayConfig,
    SmtpSenderRejected,
    SmtpRecipientRejected,
    SmtpDataRejected,
    SmtpExplicitRejection,
    SmtpAmbiguous,
    SmtpTls,
    SmtpConnection,
    WorkerDeadline,
}

impl DeliveryReason {
    fn wire(self) -> &'static str {
        match self {
            Self::PayloadInvalid => "payload_invalid",
            Self::SmtpRelayConfig => "smtp_relay_config",
            Self::SmtpSenderRejected => "smtp_sender_rejected",
            Self::SmtpRecipientRejected => "smtp_recipient_rejected",
            Self::SmtpDataRejected => "smtp_data_rejected",
            Self::SmtpExplicitRejection => "smtp_explicit_rejection",
            Self::SmtpAmbiguous => "smtp_ambiguous",
            Self::SmtpTls => "smtp_tls",
            Self::SmtpConnection => "smtp_connection",
            Self::WorkerDeadline => "worker_deadline",
        }
    }
}

pub struct DeliveryDecision {
    pub outcome: DeliveryOutcome,
    pub reason: Option<DeliveryReason>,
}

/// Marker for a prepared payload rejected by the supplied validator.
pub struct InvalidPayload;

/// Narrow asynchronous boundary for the four mail-worker RPC operations.
/// Implementations must honor `max_wait` and the absolute monotonic deadline.
pub trait NotificationQueue {
    type Error;

    fn refresh_reminders<'a>(
        &'a mut self,
        limit: u32,
        deadline: Instant,
        max_wait: Duration,
    ) -> impl Future<Output = Result<u32, Self::Error>> + 'a;

    fn lease_emails<'a>(
        &'a mut self,
        limit: usize,
        deadline: Instant,
        max_wait: Duration,
    ) -> impl Future<Output = Result<Vec<NoticeLease>, Self::Error>> + 'a;

    fn prepare<'a>(
        &'a mut self,
        lease: &'a NoticeLease,
        deadline: Instant,
        max_wait: Duration,
    ) -> impl Future<Output = Result<Option<Value>, Self::Error>> + 'a;

    fn finish<'a>(
        &'a mut self,
        lease: &'a NoticeLease,
        outcome: &'static str,
        reason: Option<&'static str>,
        deadline: Instant,
        max_wait: Duration,
    ) -> impl Future<Output = Result<bool, Self::Error>> + 'a;
}

/// Validation/composition belongs to the C-015 adapter; no JSON schema is
/// duplicated here. A validation failure is fenced as `payload_invalid`.
pub trait NotificationDelivery {
    type Message;

    fn validate_and_compose(
        &mut self,
        lease: &NoticeLease,
        prepared: &Value,
    ) -> Result<Self::Message, InvalidPayload>;

    /// Owns its in-flight cancellation. In particular, do not externally drop
    /// a future after DATA; return `Retry/WorkerDeadline` before DATA and
    /// `Uncertain/WorkerDeadline` once DATA could have been transmitted.
    fn deliver<'a>(
        &'a mut self,
        lease: &'a NoticeLease,
        message: Self::Message,
        global_deadline: Instant,
        max_wait: Duration,
    ) -> impl Future<Output = DeliveryDecision> + 'a;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RoundCounts {
    pub accepted: u32,
    pub retry: u32,
    pub failed: u32,
    pub uncertain: u32,
    pub suppressed: u32,
    pub rpc_errors: u32,
}

impl RoundCounts {
    fn record(&mut self, outcome: DeliveryOutcome) {
        let counter = match outcome {
            DeliveryOutcome::Accepted => &mut self.accepted,
            DeliveryOutcome::Retry => &mut self.retry,
            DeliveryOutcome::Failed => &mut self.failed,
            DeliveryOutcome::Uncertain => &mut self.uncertain,
        };
        *counter = counter.saturating_add(1);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundError {
    InvalidConfiguration,
    RefreshRpc,
    InvalidReminderCount,
    LeaseRpcOrResponse,
}

/// Run one finite batch. Queue calls are externally timed as a final bound;
/// only the delivery adapter may interrupt/classify SMTP cancellation.
/// Options controlling a single finite notification-mail round.
#[derive(Debug, Clone, Copy)]
pub struct RoundOptions {
    pub academy: bool,
    pub batch_limit: usize,
    pub budget: Duration,
    pub call_timeout: Duration,
}

pub async fn run_round<Q, D, C>(
    queue: &mut Q,
    delivery: &mut D,
    clock: &C,
    academy: bool,
    batch_limit: usize,
    budget: Duration,
    call_timeout: Duration,
) -> Result<RoundCounts, RoundError>
where
    Q: NotificationQueue,
    D: NotificationDelivery,
    C: RoundClock,
{
    run_round_with_stop(
        queue,
        delivery,
        clock,
        RoundOptions {
            academy,
            batch_limit,
            budget,
            call_timeout,
        },
        || false,
    )
    .await
}

/// Same as `run_round`, checking `stopped()` before preparing each leased item
/// so shutdown does not process the rest of a 20-item batch.
pub async fn run_round_with_stop<Q, D, C, S>(
    queue: &mut Q,
    delivery: &mut D,
    clock: &C,
    options: RoundOptions,
    stopped: S,
) -> Result<RoundCounts, RoundError>
where
    Q: NotificationQueue,
    D: NotificationDelivery,
    C: RoundClock,
    S: Fn() -> bool,
{
    let RoundOptions {
        academy,
        batch_limit,
        budget,
        call_timeout,
    } = options;
    if batch_limit == 0
        || batch_limit > MAX_BATCH
        || budget.is_zero()
        || budget > MAX_ROUND_BUDGET
        || call_timeout.is_zero()
        || call_timeout > MAX_CALL_TIMEOUT
    {
        return Err(RoundError::InvalidConfiguration);
    }

    let mut counts = RoundCounts::default();
    let global_deadline = clock.now() + budget;

    if !academy {
        let Some(wait) = bounded_wait(clock, global_deadline, call_timeout) else {
            counts.rpc_errors = 1;
            return Ok(counts);
        };
        let refresh = timeout(wait, queue.refresh_reminders(100, global_deadline, wait)).await;
        if clock.now() >= global_deadline {
            counts.rpc_errors = 1;
            return Ok(counts);
        }
        match refresh {
            Ok(Ok(value)) if value <= MAX_REFRESHED => {}
            Ok(Ok(_)) => return Err(RoundError::InvalidReminderCount),
            _ => return Err(RoundError::RefreshRpc),
        }
    }

    let Some(wait) = bounded_wait(clock, global_deadline, call_timeout) else {
        counts.rpc_errors = 1;
        return Ok(counts);
    };
    let lease_result = timeout(wait, queue.lease_emails(batch_limit, global_deadline, wait)).await;
    if clock.now() >= global_deadline {
        counts.rpc_errors = 1;
        return Ok(counts);
    }
    let leases = match lease_result {
        Ok(Ok(leases)) if valid_leases(&leases, batch_limit) => leases,
        _ => return Err(RoundError::LeaseRpcOrResponse),
    };

    for lease in leases {
        if stopped() {
            break;
        }
        let Some(wait) = bounded_wait(clock, global_deadline, call_timeout) else {
            counts.rpc_errors = counts.rpc_errors.saturating_add(1);
            break;
        };
        let prepare_result = timeout(wait, queue.prepare(&lease, global_deadline, wait)).await;
        let prepared = match prepare_result {
            Ok(Ok(prepared)) => prepared,
            _ => {
                // Prepare may have committed; keep its lease fenced and never send.
                counts.rpc_errors = counts.rpc_errors.saturating_add(1);
                if clock.now() >= global_deadline {
                    break;
                }
                continue;
            }
        };
        if clock.now() >= global_deadline {
            counts.rpc_errors = counts.rpc_errors.saturating_add(1);
            break;
        }
        let Some(prepared) = prepared else {
            counts.suppressed = counts.suppressed.saturating_add(1);
            continue;
        };

        let composed = delivery.validate_and_compose(&lease, &prepared);
        if clock.now() >= global_deadline {
            // Includes synchronous payload validation/composition time. No
            // SMTP began, so leave this lease fenced without a finish call.
            counts.rpc_errors = counts.rpc_errors.saturating_add(1);
            break;
        }
        let decision = match composed {
            Ok(message) => match bounded_wait(clock, global_deadline, call_timeout) {
                Some(wait) => {
                    delivery
                        .deliver(&lease, message, global_deadline, wait)
                        .await
                }
                None => {
                    // The deadline interrupted preparation before SMTP began.
                    // Leave the lease fenced; do not synthesize a finish.
                    counts.rpc_errors = counts.rpc_errors.saturating_add(1);
                    break;
                }
            },
            Err(_) => DeliveryDecision {
                outcome: DeliveryOutcome::Failed,
                reason: Some(DeliveryReason::PayloadInvalid),
            },
        };
        counts.record(decision.outcome);

        // The extra reserve is granted only when delivery returned after the
        // global deadline. A finish begun inside the budget remains bounded by it.
        let finish_deadline = if clock.now() >= global_deadline {
            clock.now() + call_timeout
        } else {
            global_deadline
        };
        let Some(wait) = bounded_wait(clock, finish_deadline, call_timeout) else {
            counts.rpc_errors = counts.rpc_errors.saturating_add(1);
            continue;
        };
        match timeout(
            wait,
            queue.finish(
                &lease,
                decision.outcome.wire(),
                decision.reason.map(DeliveryReason::wire),
                finish_deadline,
                wait,
            ),
        )
        .await
        {
            Ok(Ok(true)) => {}
            Ok(Ok(false)) | Ok(Err(_)) => {
                counts.rpc_errors = counts.rpc_errors.saturating_add(1);
            }
            Err(_) => {
                counts.rpc_errors = counts.rpc_errors.saturating_add(1);
                if clock.now() >= global_deadline {
                    break;
                }
            }
        }
    }

    Ok(counts)
}

fn bounded_wait<C: RoundClock>(clock: &C, deadline: Instant, cap: Duration) -> Option<Duration> {
    deadline
        .checked_duration_since(clock.now())
        .filter(|remaining| !remaining.is_zero())
        .map(|remaining| remaining.min(cap))
}

fn valid_leases(leases: &[NoticeLease], max: usize) -> bool {
    if leases.len() > max {
        return false;
    }
    let mut ids = HashSet::with_capacity(leases.len());
    leases.iter().all(|lease| {
        canonical_uuid(&lease.id)
            && canonical_uuid(&lease.lease_token)
            && ids.insert(lease.id.as_str())
    })
}

fn canonical_uuid(value: &str) -> bool {
    luminovia_domain::identifiers::parse_uuid_bytes(value).is_ok()
        && value.bytes().all(|byte| !byte.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    const ID: &str = "00000000-0000-4000-8000-000000000001";
    const TOKEN: &str = "00000000-0000-4000-8000-000000000002";
    const ID2: &str = "00000000-0000-4000-8000-000000000003";
    const TOKEN2: &str = "00000000-0000-4000-8000-000000000004";

    #[derive(Clone)]
    struct FakeClock(Rc<Cell<Instant>>);

    impl FakeClock {
        fn advance(&self, duration: Duration) {
            self.0.set(self.0.get() + duration);
        }
    }

    impl RoundClock for FakeClock {
        fn now(&self) -> Instant {
            self.0.get()
        }
    }

    fn lease(id: &str, token: &str) -> NoticeLease {
        NoticeLease {
            id: id.into(),
            lease_token: token.into(),
        }
    }

    struct FakeQueue {
        clock: FakeClock,
        leases: Vec<NoticeLease>,
        prepared: Vec<Result<Option<Value>, ()>>,
        finish_result: Vec<bool>,
        refresh_error: bool,
        lease_error: bool,
        refresh_advance: Duration,
        lease_advance: Duration,
        prepare_advance: Duration,
        trace: Vec<String>,
        finish_args: Vec<(&'static str, Option<&'static str>, Instant, Duration)>,
    }

    impl NotificationQueue for FakeQueue {
        type Error = ();

        async fn refresh_reminders(
            &mut self,
            limit: u32,
            _deadline: Instant,
            max_wait: Duration,
        ) -> Result<u32, Self::Error> {
            assert_eq!(limit, 100);
            assert!(max_wait <= MAX_CALL_TIMEOUT);
            self.trace.push("refresh".into());
            self.clock.advance(self.refresh_advance);
            if self.refresh_error { Err(()) } else { Ok(0) }
        }

        async fn lease_emails(
            &mut self,
            limit: usize,
            _deadline: Instant,
            max_wait: Duration,
        ) -> Result<Vec<NoticeLease>, Self::Error> {
            assert!(limit <= MAX_BATCH);
            assert!(max_wait <= MAX_CALL_TIMEOUT);
            self.trace.push("lease".into());
            self.clock.advance(self.lease_advance);
            if self.lease_error {
                Err(())
            } else {
                Ok(std::mem::take(&mut self.leases))
            }
        }

        async fn prepare(
            &mut self,
            _lease: &NoticeLease,
            _deadline: Instant,
            max_wait: Duration,
        ) -> Result<Option<Value>, Self::Error> {
            assert!(max_wait <= MAX_CALL_TIMEOUT);
            self.trace.push("prepare".into());
            self.clock.advance(self.prepare_advance);
            self.prepared.remove(0)
        }

        async fn finish(
            &mut self,
            _lease: &NoticeLease,
            outcome: &'static str,
            reason: Option<&'static str>,
            deadline: Instant,
            max_wait: Duration,
        ) -> Result<bool, Self::Error> {
            assert!(max_wait <= MAX_CALL_TIMEOUT);
            self.trace.push("finish".into());
            self.finish_args.push((outcome, reason, deadline, max_wait));
            Ok(if self.finish_result.is_empty() {
                true
            } else {
                self.finish_result.remove(0)
            })
        }
    }

    struct FakeDelivery {
        clock: FakeClock,
        decisions: Vec<DeliveryDecision>,
        invalid: bool,
        validation_advance: Duration,
        advance: Duration,
        sends: usize,
    }

    impl NotificationDelivery for FakeDelivery {
        type Message = ();

        fn validate_and_compose(
            &mut self,
            _lease: &NoticeLease,
            _prepared: &Value,
        ) -> Result<Self::Message, InvalidPayload> {
            self.clock.advance(self.validation_advance);
            if self.invalid {
                Err(InvalidPayload)
            } else {
                Ok(())
            }
        }

        async fn deliver(
            &mut self,
            _lease: &NoticeLease,
            _message: Self::Message,
            _global_deadline: Instant,
            max_wait: Duration,
        ) -> DeliveryDecision {
            assert!(max_wait <= MAX_CALL_TIMEOUT);
            self.sends += 1;
            self.clock.advance(self.advance);
            self.decisions.remove(0)
        }
    }

    fn setup(
        leases: Vec<NoticeLease>,
        prepared: Vec<Result<Option<Value>, ()>>,
        decisions: Vec<DeliveryDecision>,
    ) -> (FakeClock, FakeQueue, FakeDelivery) {
        let clock = FakeClock(Rc::new(Cell::new(Instant::now())));
        let queue = FakeQueue {
            clock: clock.clone(),
            leases,
            prepared,
            finish_result: Vec::new(),
            refresh_error: false,
            lease_error: false,
            refresh_advance: Duration::ZERO,
            lease_advance: Duration::ZERO,
            prepare_advance: Duration::ZERO,
            trace: Vec::new(),
            finish_args: Vec::new(),
        };
        let delivery = FakeDelivery {
            clock: clock.clone(),
            decisions,
            invalid: false,
            validation_advance: Duration::ZERO,
            advance: Duration::ZERO,
            sends: 0,
        };
        (clock, queue, delivery)
    }

    fn accepted() -> DeliveryDecision {
        DeliveryDecision {
            outcome: DeliveryOutcome::Accepted,
            reason: None,
        }
    }

    fn config() -> (Duration, Duration) {
        (Duration::from_secs(30), Duration::from_secs(20))
    }

    #[tokio::test]
    async fn standard_refreshes_and_finishes_after_counting_delivery() {
        let (clock, mut q, mut d) = setup(
            vec![lease(ID, TOKEN), lease(ID2, TOKEN2)],
            vec![Ok(Some(Value::Null)), Ok(None)],
            vec![accepted()],
        );
        let (budget, call) = config();
        let counts = run_round(&mut q, &mut d, &clock, false, 2, budget, call)
            .await
            .unwrap();
        assert_eq!(counts.accepted, 1);
        assert_eq!(counts.suppressed, 1);
        assert_eq!(counts.rpc_errors, 0);
        assert_eq!(
            q.trace,
            ["refresh", "lease", "prepare", "finish", "prepare"]
        );
        assert_eq!(q.finish_args[0].0, "accepted");
    }

    #[tokio::test]
    async fn academy_skips_refresh_and_invalid_payload_finishes_without_send() {
        let (clock, mut q, mut d) =
            setup(vec![lease(ID, TOKEN)], vec![Ok(Some(Value::Null))], vec![]);
        d.invalid = true;
        let (budget, call) = config();
        let counts = run_round(&mut q, &mut d, &clock, true, 1, budget, call)
            .await
            .unwrap();
        assert_eq!(counts.failed, 1);
        assert_eq!(d.sends, 0);
        assert_eq!(q.trace, ["lease", "prepare", "finish"]);
        assert_eq!(q.finish_args[0].0, "failed");
        assert_eq!(q.finish_args[0].1, Some("payload_invalid"));
    }

    #[tokio::test]
    async fn prepare_failure_stays_fenced_and_null_is_suppressed() {
        let (clock, mut q, mut d) = setup(
            vec![lease(ID, TOKEN), lease(ID2, TOKEN2)],
            vec![Err(()), Ok(None)],
            vec![],
        );
        let (budget, call) = config();
        let counts = run_round(&mut q, &mut d, &clock, true, 2, budget, call)
            .await
            .unwrap();
        assert_eq!(counts.rpc_errors, 1);
        assert_eq!(counts.suppressed, 1);
        assert_eq!(d.sends, 0);
        assert_eq!(q.trace, ["lease", "prepare", "prepare"]);
    }

    #[tokio::test]
    async fn validation_deadline_leaves_lease_fenced_without_finish() {
        let (clock, mut q, mut d) =
            setup(vec![lease(ID, TOKEN)], vec![Ok(Some(Value::Null))], vec![]);
        d.validation_advance = Duration::from_secs(6);
        let counts = run_round(
            &mut q,
            &mut d,
            &clock,
            true,
            1,
            Duration::from_secs(5),
            Duration::from_secs(2),
        )
        .await
        .unwrap();
        assert_eq!(counts.rpc_errors, 1);
        assert_eq!(counts.failed, 0);
        assert_eq!(d.sends, 0);
        assert_eq!(q.finish_args.len(), 0);
    }

    #[tokio::test]
    async fn malformed_duplicate_leases_stop_before_prepare() {
        for leases in [
            vec![lease(ID, TOKEN), lease(ID, TOKEN2)],
            vec![lease("00000000-0000-4000-8000-00000000000A", TOKEN)],
            vec![lease(ID, "not-a-uuid")],
        ] {
            let (clock, mut q, mut d) = setup(leases, vec![], vec![]);
            let (budget, call) = config();
            assert!(matches!(
                run_round(&mut q, &mut d, &clock, true, 2, budget, call).await,
                Err(RoundError::LeaseRpcOrResponse)
            ));
            assert_eq!(q.trace, ["lease"]);
        }
    }

    #[tokio::test]
    async fn absolute_deadlines_stop_refresh_lease_and_prepare_at_one_error() {
        let (clock, mut q, mut d) = setup(vec![], vec![], vec![]);
        q.refresh_advance = Duration::from_secs(5);
        let counts = run_round(
            &mut q,
            &mut d,
            &clock,
            false,
            1,
            Duration::from_secs(5),
            Duration::from_secs(2),
        )
        .await
        .unwrap();
        assert_eq!(counts.rpc_errors, 1);
        assert_eq!(q.trace, ["refresh"]);

        let (clock, mut q, mut d) = setup(vec![], vec![], vec![]);
        q.lease_advance = Duration::from_secs(5);
        let counts = run_round(
            &mut q,
            &mut d,
            &clock,
            false,
            1,
            Duration::from_secs(5),
            Duration::from_secs(2),
        )
        .await
        .unwrap();
        assert_eq!(counts.rpc_errors, 1);
        assert_eq!(q.trace, ["refresh", "lease"]);

        let (clock, mut q, mut d) = setup(
            vec![lease(ID, TOKEN), lease(ID2, TOKEN2)],
            vec![Ok(Some(Value::Null))],
            vec![],
        );
        q.prepare_advance = Duration::from_secs(5);
        let counts = run_round(
            &mut q,
            &mut d,
            &clock,
            true,
            2,
            Duration::from_secs(5),
            Duration::from_secs(2),
        )
        .await
        .unwrap();
        assert_eq!(counts.rpc_errors, 1);
        assert_eq!(q.trace, ["lease", "prepare"]);
    }

    #[tokio::test]
    async fn ordinary_refresh_and_lease_errors_remain_top_level() {
        let (clock, mut q, mut d) = setup(vec![], vec![], vec![]);
        q.refresh_error = true;
        assert!(matches!(
            run_round(
                &mut q,
                &mut d,
                &clock,
                false,
                1,
                Duration::from_secs(30),
                Duration::from_secs(20),
            )
            .await,
            Err(RoundError::RefreshRpc)
        ));

        let (clock, mut q, mut d) = setup(vec![], vec![], vec![]);
        q.lease_error = true;
        assert!(matches!(
            run_round(
                &mut q,
                &mut d,
                &clock,
                true,
                1,
                Duration::from_secs(30),
                Duration::from_secs(20),
            )
            .await,
            Err(RoundError::LeaseRpcOrResponse)
        ));
    }

    #[tokio::test]
    async fn delivery_outcomes_are_counted_and_finish_failure_never_resends() {
        for (outcome, expected) in [
            (DeliveryOutcome::Accepted, "accepted"),
            (DeliveryOutcome::Retry, "retry"),
            (DeliveryOutcome::Failed, "failed"),
            (DeliveryOutcome::Uncertain, "uncertain"),
        ] {
            let (clock, mut q, mut d) = setup(
                vec![lease(ID, TOKEN)],
                vec![Ok(Some(Value::Null))],
                vec![DeliveryDecision {
                    outcome,
                    reason: Some(DeliveryReason::SmtpAmbiguous),
                }],
            );
            q.finish_result.push(false);
            let (budget, call) = config();
            let counts = run_round(&mut q, &mut d, &clock, true, 1, budget, call)
                .await
                .unwrap();
            assert_eq!(q.finish_args[0].0, expected);
            assert_eq!(q.finish_args[0].1, Some("smtp_ambiguous"));
            assert_eq!(counts.rpc_errors, 1);
            assert_eq!(d.sends, 1);
            assert!(q.finish_args[0].3 <= MAX_CALL_TIMEOUT);
            match outcome {
                DeliveryOutcome::Accepted => assert_eq!(counts.accepted, 1),
                DeliveryOutcome::Retry => assert_eq!(counts.retry, 1),
                DeliveryOutcome::Failed => assert_eq!(counts.failed, 1),
                DeliveryOutcome::Uncertain => assert_eq!(counts.uncertain, 1),
            }
        }
    }

    #[tokio::test]
    async fn operation_limits_and_duration_bounds_are_rejected() {
        let (_, mut q, mut d) = setup(vec![], vec![], vec![]);
        let clock = FakeClock(Rc::new(Cell::new(Instant::now())));
        assert!(matches!(
            run_round(
                &mut q,
                &mut d,
                &clock,
                true,
                MAX_BATCH + 1,
                Duration::from_secs(30),
                MAX_CALL_TIMEOUT,
            )
            .await,
            Err(RoundError::InvalidConfiguration)
        ));
        assert!(q.trace.is_empty());
    }

    #[tokio::test]
    async fn expired_delivery_gets_finish_reserve_then_stops_before_next_lease() {
        let (clock, mut q, mut d) = setup(
            vec![lease(ID, TOKEN), lease(ID2, TOKEN2)],
            vec![Ok(Some(Value::Null)), Ok(Some(Value::Null))],
            vec![accepted()],
        );
        d.advance = Duration::from_secs(6);
        let budget = Duration::from_secs(5);
        let call = Duration::from_secs(2);
        let counts = run_round(&mut q, &mut d, &clock, true, 2, budget, call)
            .await
            .unwrap();
        assert_eq!(counts.accepted, 1);
        assert_eq!(counts.rpc_errors, 1);
        assert_eq!(q.finish_args.len(), 1);
        assert_eq!(q.finish_args[0].3, call);
        assert_eq!(q.trace, ["lease", "prepare", "finish"]);
    }

    #[tokio::test]
    async fn stop_between_leased_items_skips_remaining_prepare() {
        let (clock, mut q, mut d) = setup(
            vec![lease(ID, TOKEN), lease(ID2, TOKEN2)],
            vec![Ok(Some(Value::Null)), Ok(Some(Value::Null))],
            vec![accepted()],
        );
        let checks = Cell::new(0u8);
        let counts = run_round_with_stop(
            &mut q,
            &mut d,
            &clock,
            RoundOptions {
                academy: true,
                batch_limit: 2,
                budget: Duration::from_secs(30),
                call_timeout: Duration::from_secs(20),
            },
            || {
                let n = checks.get();
                checks.set(n + 1);
                n >= 1
            },
        )
        .await
        .unwrap();
        assert_eq!(counts.accepted, 1);
        assert_eq!(d.sends, 1);
        assert_eq!(q.trace, ["lease", "prepare", "finish"]);
    }
}
