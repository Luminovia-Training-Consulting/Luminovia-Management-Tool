//! Typed AF_UNIX adapter for the existing native company webhook worker.
use crate::{
    company_webhook_round::{SignedEnvelope, WebhookLease, WebhookQueue, WebhookResult},
    identifiers::is_uuid_lower,
    worker_ipc::{Client, Error as IpcError, Family},
};
use serde::Serialize;
use serde_json::Value;
use std::{path::Path, time::Duration};
use tokio::time::Instant;
use zeroize::Zeroizing;

const WEBHOOK_CALL_DEADLINE: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Internal fixed error categories. The legacy Node wrapper collapses transport
/// failures to `webhook_backend_failed`; this adapter retains typed categories
/// for Rust callers, so its observable error granularity is intentionally richer.
pub enum QueueError {
    InvalidConfiguration,
    InvalidArgument,
    Deadline,
    Unavailable,
    PeerRejected,
    RequestTooLarge,
    InvalidReply,
    ServerRejected,
}
impl From<IpcError> for QueueError {
    fn from(e: IpcError) -> Self {
        match e {
            IpcError::Configuration => Self::InvalidConfiguration,
            IpcError::Argument => Self::InvalidArgument,
            IpcError::Deadline => Self::Deadline,
            IpcError::Unavailable => Self::Unavailable,
            IpcError::Peer => Self::PeerRejected,
            IpcError::Large => Self::RequestTooLarge,
            IpcError::Reply => Self::InvalidReply,
            IpcError::Declined(_) | IpcError::Server => Self::ServerRejected,
        }
    }
}
pub struct CompanyWebhookQueue<'a> {
    client: Client<'a>,
}
impl<'a> CompanyWebhookQueue<'a> {
    pub fn new(key: &'a Zeroizing<String>, path: &'a Path, uid: u32) -> Result<Self, QueueError> {
        Ok(Self {
            client: Client::new(key, path, uid, Family::Webhook)?,
        })
    }
}
#[derive(Serialize)]
struct LeaseArgs<'a> {
    p_destinations: &'a [String],
}
#[derive(Serialize)]
struct PrepareArgs<'a> {
    p_id: &'a str,
    p_token: &'a str,
}
#[derive(Serialize)]
struct FinishArgs<'a> {
    p_id: &'a str,
    p_token: &'a str,
    p_result: &'static str,
}
pub fn valid_alias(s: &str) -> bool {
    let Some((company, alias)) = s.split_once('/') else {
        return false;
    };
    is_uuid_lower(company)
        && alias.len() <= 40
        && alias.starts_with(|c: char| c.is_ascii_lowercase())
        && alias
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn decode_lease(value: Value) -> Result<Option<WebhookLease>, IpcError> {
    if value.is_null() {
        return Ok(None);
    }
    let row = value.as_object().ok_or(IpcError::Reply)?;
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .ok_or(IpcError::Reply)?;
    let token = row
        .get("token")
        .and_then(Value::as_str)
        .ok_or(IpcError::Reply)?;
    let destination = row
        .get("destination")
        .and_then(Value::as_str)
        .ok_or(IpcError::Reply)?;
    if row.len() != 3 || !is_uuid_lower(id) || !is_uuid_lower(token) || !valid_alias(destination) {
        return Err(IpcError::Reply);
    }
    Ok(Some(WebhookLease {
        id: id.to_owned(),
        token: token.to_owned(),
        destination: destination.to_owned(),
    }))
}
fn decode_envelope(value: Value) -> Result<Option<SignedEnvelope>, IpcError> {
    if value.is_null() {
        return Ok(None);
    }
    let m = value.as_object().ok_or(IpcError::Reply)?;
    if m.len() != 5 {
        return Err(IpcError::Reply);
    }
    let field = |key: &str| {
        m.get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or(IpcError::Reply)
    };
    Ok(Some(SignedEnvelope {
        destination: field("destination")?,
        body: field("body")?,
        event_id: field("event_id")?,
        timestamp: field("timestamp")?,
        signature: field("signature")?,
    }))
}
impl WebhookQueue for CompanyWebhookQueue<'_> {
    type Error = QueueError;
    async fn lease<'a>(
        &'a mut self,
        destinations: &'a [String],
    ) -> Result<Option<WebhookLease>, Self::Error> {
        if destinations.is_empty()
            || destinations.len() > 100
            || destinations.iter().any(|d| !valid_alias(d))
        {
            return Err(QueueError::InvalidArgument);
        }
        let now = Instant::now();
        self.client
            .call(
                "lease_company_course_webhook",
                LeaseArgs {
                    p_destinations: destinations,
                },
                now,
                now + WEBHOOK_CALL_DEADLINE,
                WEBHOOK_CALL_DEADLINE,
                decode_lease,
            )
            .await
            .map_err(Into::into)
    }
    async fn prepare<'a>(
        &'a mut self,
        lease: &'a WebhookLease,
    ) -> Result<Option<SignedEnvelope>, Self::Error> {
        if !is_uuid_lower(&lease.id) || !is_uuid_lower(&lease.token) {
            return Err(QueueError::InvalidArgument);
        }
        let now = Instant::now();
        // The round owns body/signature semantics and destination drift cancellation.
        self.client
            .call(
                "prepare_company_course_webhook",
                PrepareArgs {
                    p_id: &lease.id,
                    p_token: &lease.token,
                },
                now,
                now + WEBHOOK_CALL_DEADLINE,
                WEBHOOK_CALL_DEADLINE,
                decode_envelope,
            )
            .await
            .map_err(Into::into)
    }
    async fn finish<'a>(
        &'a mut self,
        lease: &'a WebhookLease,
        result: WebhookResult,
    ) -> Result<(), Self::Error> {
        if !is_uuid_lower(&lease.id) || !is_uuid_lower(&lease.token) {
            return Err(QueueError::InvalidArgument);
        }
        let outcome = match result {
            WebhookResult::Delivered => "delivered",
            WebhookResult::Retry => "retry",
            WebhookResult::Failed => "failed",
            WebhookResult::Cancelled => "cancelled",
        };
        let now = Instant::now();
        self.client
            .call(
                "finish_company_course_webhook",
                FinishArgs {
                    p_id: &lease.id,
                    p_token: &lease.token,
                    p_result: outcome,
                },
                now,
                now + WEBHOOK_CALL_DEADLINE,
                WEBHOOK_CALL_DEADLINE,
                |_| Ok(()),
            )
            .await
            .map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker_ipc::{Error, encode_request, mac};
    use hmac::Mac;
    use std::{
        fs,
        os::unix::fs::DirBuilderExt,
        sync::atomic::{AtomicU64, Ordering},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{UnixListener, UnixStream},
        time::timeout,
    };
    #[test]
    fn webhook_operation_names_and_arguments_match_native_worker_wire() {
        let destinations = vec!["19c6e270-e55b-73d1-87d8-4e01f1f75043/updates".to_owned()];
        assert_eq!(encode_request("lease_company_course_webhook",&LeaseArgs{p_destinations:&destinations},16384).unwrap().as_slice(),b"lease_company_course_webhook\0{\"p_destinations\":[\"19c6e270-e55b-73d1-87d8-4e01f1f75043/updates\"]}");
        let reference = PrepareArgs {
            p_id: "19c6e270-e55b-73d1-87d8-4e01f1f75043",
            p_token: "70b40bbe-4059-4ad9-9536-fc88c933a62f",
        };
        assert_eq!(encode_request("prepare_company_course_webhook",&reference,16384).unwrap().as_slice(),b"prepare_company_course_webhook\0{\"p_id\":\"19c6e270-e55b-73d1-87d8-4e01f1f75043\",\"p_token\":\"70b40bbe-4059-4ad9-9536-fc88c933a62f\"}");
        let finish = FinishArgs {
            p_id: reference.p_id,
            p_token: reference.p_token,
            p_result: "delivered",
        };
        assert_eq!(encode_request("finish_company_course_webhook",&finish,16384).unwrap().as_slice(),b"finish_company_course_webhook\0{\"p_id\":\"19c6e270-e55b-73d1-87d8-4e01f1f75043\",\"p_token\":\"70b40bbe-4059-4ad9-9536-fc88c933a62f\",\"p_result\":\"delivered\"}");
        assert!(matches!(
            encode_request("finish_company_course_webhook", &finish, 8),
            Err(Error::Large)
        ));
    }

    #[tokio::test]
    async fn typed_adapter_preserves_unknown_alias_drift_and_false_finish_body() {
        let uid = UnixStream::pair().unwrap().0.peer_cred().unwrap().uid();
        if uid == 0 {
            return;
        }
        let dir =
            std::env::temp_dir().join(format!("luminovia-webhook-typed-{}", std::process::id()));
        let mut b = fs::DirBuilder::new();
        b.mode(0o700);
        b.create(&dir).unwrap();
        let path = dir.join("typed.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let key = Zeroizing::new("cd".repeat(32));
        let skey = key.clone();
        let server = tokio::spawn(async move {
            let specs:[(&[u8],&[u8]);3]=[
                (b"lease_company_course_webhook\0{\"p_destinations\":[\"19c6e270-e55b-73d1-87d8-4e01f1f75043/updates\"]}",br#"{"data":{"id":"19c6e270-e55b-73d1-87d8-4e01f1f75043","token":"70b40bbe-4059-4ad9-9536-fc88c933a62f","destination":"19c6e270-e55b-73d1-87d8-4e01f1f75043/unknown"},"error":null}"#),
                (b"prepare_company_course_webhook\0{\"p_id\":\"19c6e270-e55b-73d1-87d8-4e01f1f75043\",\"p_token\":\"70b40bbe-4059-4ad9-9536-fc88c933a62f\"}",br#"{"data":{"destination":"19c6e270-e55b-73d1-87d8-4e01f1f75043/changed","body":"{}","event_id":"fixture","timestamp":"1","signature":"v1=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"error":null}"#),
                (b"finish_company_course_webhook\0{\"p_id\":\"19c6e270-e55b-73d1-87d8-4e01f1f75043\",\"p_token\":\"70b40bbe-4059-4ad9-9536-fc88c933a62f\",\"p_result\":\"delivered\"}",br#"{"data":false,"error":null}"#),
            ];
            for (expected, reply) in specs {
                let (mut peer, _) = listener.accept().await.unwrap();
                let challenge = [7u8; 32];
                peer.write_all(&challenge).await.unwrap();
                let n = peer.read_u32().await.unwrap() as usize;
                let mut tag = [0; 32];
                peer.read_exact(&mut tag).await.unwrap();
                let mut body = vec![0; n];
                peer.read_exact(&mut body).await.unwrap();
                assert_eq!(body, expected);
                mac(skey.as_bytes(), Family::Webhook, 1, &challenge, &body)
                    .verify_slice(&tag)
                    .unwrap();
                let mut signed = mac(skey.as_bytes(), Family::Webhook, 2, &challenge, reply)
                    .finalize()
                    .into_bytes();
                peer.write_all(&(reply.len() as u32).to_be_bytes())
                    .await
                    .unwrap();
                peer.write_all(&signed).await.unwrap();
                peer.write_all(reply).await.unwrap();
                signed.fill(0);
            }
        });
        let mut q = CompanyWebhookQueue::new(&key, &path, uid).unwrap();
        let ds = vec!["19c6e270-e55b-73d1-87d8-4e01f1f75043/updates".to_owned()];
        let lease = q.lease(&ds).await.unwrap().unwrap();
        assert_eq!(
            lease.destination,
            "19c6e270-e55b-73d1-87d8-4e01f1f75043/unknown"
        );
        let envelope = q.prepare(&lease).await.unwrap().unwrap();
        assert_eq!(
            envelope.destination,
            "19c6e270-e55b-73d1-87d8-4e01f1f75043/changed"
        );
        q.finish(&lease, WebhookResult::Delivered).await.unwrap();
        server.await.unwrap();
        drop(key);
        let _ = fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn oversized_webhook_reply_fails_without_fallback_or_second_connection() {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let uid = UnixStream::pair().unwrap().0.peer_cred().unwrap().uid();
        if uid == 0 {
            return;
        }
        let dir = std::env::temp_dir().join(format!(
            "luminovia-webhook-ipc-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(&dir).unwrap();
        let path = dir.join("webhook.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let key = Zeroizing::new("ab".repeat(32));
        let server_key = key.clone();
        let server = tokio::spawn(async move {
            let (mut peer, _) = listener.accept().await.unwrap();
            let challenge = [9u8; 32];
            peer.write_all(&challenge).await.unwrap();
            let size = peer.read_u32().await.unwrap() as usize;
            let mut tag = [0u8; 32];
            peer.read_exact(&mut tag).await.unwrap();
            let mut request = vec![0; size];
            peer.read_exact(&mut request).await.unwrap();
            let verifier = mac(
                server_key.as_bytes(),
                Family::Webhook,
                1,
                &challenge,
                &request,
            );
            verifier.verify_slice(&tag).unwrap();
            peer.write_all(&((Family::Webhook.response_limit() + 1) as u32).to_be_bytes())
                .await
                .unwrap();
            timeout(Duration::from_millis(30), listener.accept())
                .await
                .is_err()
        });
        let mut queue = CompanyWebhookQueue::new(&key, &path, uid).unwrap();
        let destinations = vec!["19c6e270-e55b-73d1-87d8-4e01f1f75043/updates".to_owned()];
        assert!(matches!(
            queue.lease(&destinations).await,
            Err(QueueError::InvalidReply)
        ));
        assert!(server.await.unwrap());
        drop(key);
        let _ = fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn wrong_family_reply_is_rejected_without_retry() {
        let uid = UnixStream::pair().unwrap().0.peer_cred().unwrap().uid();
        if uid == 0 {
            return;
        }
        let dir =
            std::env::temp_dir().join(format!("luminovia-webhook-family-{}", std::process::id()));
        let mut b = fs::DirBuilder::new();
        b.mode(0o700);
        b.create(&dir).unwrap();
        let path = dir.join("family.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let key = Zeroizing::new("ef".repeat(32));
        let skey = key.clone();
        let server = tokio::spawn(async move {
            let (mut peer, _) = listener.accept().await.unwrap();
            let challenge = [4u8; 32];
            peer.write_all(&challenge).await.unwrap();
            let n = peer.read_u32().await.unwrap() as usize;
            let mut tag = [0; 32];
            peer.read_exact(&mut tag).await.unwrap();
            let mut request = vec![0; n];
            peer.read_exact(&mut request).await.unwrap();
            mac(skey.as_bytes(), Family::Webhook, 1, &challenge, &request)
                .verify_slice(&tag)
                .unwrap();
            let reply = br#"{"data":null,"error":null}"#;
            let tag = mac(skey.as_bytes(), Family::Mail, 2, &challenge, reply)
                .finalize()
                .into_bytes();
            peer.write_all(&(reply.len() as u32).to_be_bytes())
                .await
                .unwrap();
            peer.write_all(&tag).await.unwrap();
            peer.write_all(reply).await.unwrap();
            timeout(Duration::from_millis(30), listener.accept())
                .await
                .is_err()
        });
        let mut q = CompanyWebhookQueue::new(&key, &path, uid).unwrap();
        let ds = vec!["19c6e270-e55b-73d1-87d8-4e01f1f75043/updates".to_owned()];
        assert!(matches!(q.lease(&ds).await, Err(QueueError::InvalidReply)));
        assert!(server.await.unwrap());
        drop(key);
        let _ = fs::remove_dir_all(dir);
    }
}
