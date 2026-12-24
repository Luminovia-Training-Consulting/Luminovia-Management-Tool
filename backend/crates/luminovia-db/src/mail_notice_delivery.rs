//! Typed adapter from prepared notifications to one SMTP transaction.
//!
//! This module deliberately has no concrete connector, TLS setup, logging, or
//! retry loop. The injected connector must return a fresh authenticated/trusted
//! relay stream whose socket read/write operations use `per_io_timeout`. That
//! per-I/O timeout is independent of the round's absolute monotonic deadline.
//! The outer deadline cancels connection setup and the SMTP future together;
//! transport progress is inspected only after that cancellation to preserve
//! the before-DATA retry / after-DATA uncertainty boundary.

use std::{future::Future, io::Write, time::Duration};

use tokio::{
    io::{AsyncRead, AsyncWrite},
    time::{Instant, timeout_at},
};
use zeroize::{Zeroize, Zeroizing};

use crate::{
    mail_notice_assembly::{self, Edition, PortalOrigin, TrustedLease},
    mail_notice_round::{
        DeliveryDecision, DeliveryOutcome, DeliveryReason, InvalidPayload, NoticeLease,
        NotificationDelivery,
    },
    mail_smtp_transport::{self, Failure, Progress, Submission},
};

const MAX_PREPARED_JSON_BYTES: usize = 65_536;
const MAX_CREDENTIAL_BYTES: usize = 1024;
const MAX_PER_IO_TIMEOUT: Duration = Duration::from_secs(20);

/// A date source is invoked exactly once after a prepared payload is accepted.
pub trait MailDateSource {
    fn date_header(&mut self) -> String;
}

impl<F> MailDateSource for F
where
    F: FnMut() -> String,
{
    fn date_header(&mut self) -> String {
        self()
    }
}

/// Error categories emitted by a connector without exposing its raw error.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConnectFailure {
    Connection,
    Tls,
    RelayConfiguration,
}

/// Supplies a fresh stream for each message. Implementations own connection
/// security and must apply `per_io_timeout` separately to each socket I/O.
pub trait MailStreamConnector {
    type Stream: AsyncRead + AsyncWrite + Unpin;

    fn connect(
        &mut self,
        per_io_timeout: Duration,
    ) -> impl Future<Output = Result<Self::Stream, ConnectFailure>> + '_;
}

/// Trusted, provisioned values for a single edition/portal/relay pairing.
/// This type intentionally has no `Debug` implementation.
pub struct MailDeliveryConfig {
    pub edition: Edition,
    pub portal: PortalOrigin,
    pub smtp_username: String,
    pub smtp_password: Zeroizing<String>,
    pub ehlo: String,
    pub per_io_timeout: Duration,
}

/// Private, bounded SMTP envelope and MIME bytes; intentionally no `Debug`.
pub struct ComposedMail {
    recipient: Zeroizing<String>,
    message: Zeroizing<Vec<u8>>,
}

/// The production-neutral delivery adapter. It composes with the existing
/// validated assembler and submits with the existing phase-aware transport.
pub struct MailNoticeDelivery<C, D> {
    connector: C,
    date_source: D,
    config: MailDeliveryConfig,
}

impl<C, D> MailNoticeDelivery<C, D> {
    pub fn new(
        connector: C,
        date_source: D,
        config: MailDeliveryConfig,
    ) -> Result<Self, DeliveryConfigError> {
        if config.smtp_username.is_empty()
            || config.smtp_username.len() > MAX_CREDENTIAL_BYTES
            || config.smtp_password.is_empty()
            || config.smtp_password.len() > MAX_CREDENTIAL_BYTES
            || config.smtp_password.contains('\0')
            || config.per_io_timeout.is_zero()
            || config.per_io_timeout > MAX_PER_IO_TIMEOUT
            || config.ehlo.is_empty()
            || config.ehlo.len() > mail_smtp_transport::MAX_COMMAND_BYTES
            || !config.ehlo.is_ascii()
            || config.ehlo.bytes().any(|b| {
                b.is_ascii_whitespace() || matches!(b, b'\r' | b'\n' | b'\0' | b'<' | b'>')
            })
        {
            return Err(DeliveryConfigError);
        }
        Ok(Self {
            connector,
            date_source,
            config,
        })
    }
}

/// Stable constructor failure; contains no secret or raw input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeliveryConfigError;

impl<C, D> NotificationDelivery for MailNoticeDelivery<C, D>
where
    C: MailStreamConnector,
    D: MailDateSource,
{
    type Message = ComposedMail;

    fn validate_and_compose(
        &mut self,
        lease: &NoticeLease,
        prepared: &serde_json::Value,
    ) -> Result<Self::Message, InvalidPayload> {
        let recipient = prepared
            .as_object()
            .and_then(|object| object.get("recipient"))
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty() && value.len() <= 254)
            .ok_or(InvalidPayload)?;
        let prepared_json = bounded_json(prepared).ok_or(InvalidPayload)?;
        let date = self.date_source.date_header();
        let message = Zeroizing::new(
            mail_notice_assembly::assemble(
                &prepared_json,
                TrustedLease {
                    id: &lease.id,
                    token: &lease.lease_token,
                },
                self.config.edition,
                &self.config.portal,
                &self.config.smtp_username,
                &date,
            )
            .map_err(|_| InvalidPayload)?,
        );
        if message.len() > mail_smtp_transport::MAX_MESSAGE_BYTES {
            return Err(InvalidPayload);
        }
        Ok(ComposedMail {
            recipient: Zeroizing::new(recipient.to_owned()),
            message,
        })
    }

    async fn deliver(
        &mut self,
        _lease: &NoticeLease,
        message: Self::Message,
        global_deadline: Instant,
        _max_wait: Duration,
    ) -> DeliveryDecision {
        if Instant::now() >= global_deadline {
            return decision(("retry", "worker_deadline"));
        }
        let mut progress = Progress::new();
        let delivery = timeout_at(global_deadline, async {
            let mut stream = self.connector.connect(self.config.per_io_timeout).await?;
            let accepted = mail_smtp_transport::deliver(
                &mut stream,
                &mut progress,
                Submission {
                    ehlo: &self.config.ehlo,
                    username: &self.config.smtp_username,
                    password: &self.config.smtp_password,
                    sender: &self.config.smtp_username,
                    recipient: &message.recipient,
                    message: &message.message,
                },
            )
            .await
            .map_err(DeliveryFailure::Smtp)?;
            Ok::<_, DeliveryFailure>(accepted)
        })
        .await;

        match delivery {
            Err(_) => decision(progress.deadline_outcome()),
            Ok(Err(DeliveryFailure::Connect(kind))) => match kind {
                ConnectFailure::Connection => {
                    fixed(DeliveryOutcome::Retry, DeliveryReason::SmtpConnection)
                }
                ConnectFailure::Tls => fixed(DeliveryOutcome::Failed, DeliveryReason::SmtpTls),
                ConnectFailure::RelayConfiguration => {
                    fixed(DeliveryOutcome::Failed, DeliveryReason::SmtpRelayConfig)
                }
            },
            Ok(Err(DeliveryFailure::Smtp(error))) => decision(error.outcome()),
            Ok(Ok(_accepted)) => DeliveryDecision {
                outcome: DeliveryOutcome::Accepted,
                reason: None,
            },
        }
    }
}

fn bounded_json(value: &serde_json::Value) -> Option<Zeroizing<String>> {
    let mut output = BoundedJson(Zeroizing::new(Vec::with_capacity(MAX_PREPARED_JSON_BYTES)));
    serde_json::to_writer(&mut output, value).ok()?;
    let bytes = std::mem::take(&mut *output.0);
    match String::from_utf8(bytes) {
        Ok(serialized) => Some(Zeroizing::new(serialized)),
        Err(error) => {
            let mut bytes = error.into_bytes();
            bytes.zeroize();
            None
        }
    }
}

struct BoundedJson(Zeroizing<Vec<u8>>);

impl Write for BoundedJson {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.0.len().saturating_add(bytes.len()) > MAX_PREPARED_JSON_BYTES {
            return Err(std::io::Error::other("prepared payload too large"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

enum DeliveryFailure {
    Connect(ConnectFailure),
    Smtp(Failure),
}

impl From<ConnectFailure> for DeliveryFailure {
    fn from(value: ConnectFailure) -> Self {
        Self::Connect(value)
    }
}

impl From<Failure> for DeliveryFailure {
    fn from(value: Failure) -> Self {
        Self::Smtp(value)
    }
}

fn decision((outcome, reason): (&'static str, &'static str)) -> DeliveryDecision {
    let outcome = match outcome {
        "accepted" => DeliveryOutcome::Accepted,
        "retry" => DeliveryOutcome::Retry,
        "failed" => DeliveryOutcome::Failed,
        "uncertain" => DeliveryOutcome::Uncertain,
        _ => DeliveryOutcome::Uncertain,
    };
    let reason = match reason {
        "smtp_relay_config" => DeliveryReason::SmtpRelayConfig,
        "smtp_sender_rejected" => DeliveryReason::SmtpSenderRejected,
        "smtp_recipient_rejected" => DeliveryReason::SmtpRecipientRejected,
        "smtp_data_rejected" => DeliveryReason::SmtpDataRejected,
        "smtp_explicit_rejection" => DeliveryReason::SmtpExplicitRejection,
        "smtp_ambiguous" => DeliveryReason::SmtpAmbiguous,
        "smtp_tls" => DeliveryReason::SmtpTls,
        "smtp_connection" => DeliveryReason::SmtpConnection,
        _ => DeliveryReason::WorkerDeadline,
    };
    DeliveryDecision {
        outcome,
        reason: Some(reason),
    }
}

fn fixed(outcome: DeliveryOutcome, reason: DeliveryReason) -> DeliveryDecision {
    DeliveryDecision {
        outcome,
        reason: Some(reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invoice_repository::mail_worker::Lease;
    use serde_json::json;
    use tokio::io::DuplexStream;

    struct PairedConnector(Option<DuplexStream>, bool);

    impl MailStreamConnector for PairedConnector {
        type Stream = DuplexStream;

        async fn connect(&mut self, timeout: Duration) -> Result<Self::Stream, ConnectFailure> {
            assert!(!timeout.is_zero());
            if self.1 {
                return std::future::pending().await;
            }
            self.0.take().ok_or(ConnectFailure::Connection)
        }
    }

    const LEASE_ID: &str = "01234567-89ab-cdef-0123-456789abcdef";
    const LEASE_TOKEN: &str = "11234567-89ab-cdef-0123-456789abcdef";

    fn lease() -> NoticeLease {
        Lease {
            id: LEASE_ID.into(),
            lease_token: LEASE_TOKEN.into(),
        }
    }

    fn prepared() -> serde_json::Value {
        json!({
            "id": LEASE_ID,
            "lease_token": LEASE_TOKEN,
            "recipient": "recipient@example.test",
            "locale": "en",
            "kind": "job_matching",
            "message_id": format!("<luminovia-notification.{LEASE_ID}@luminovia.org>")
        })
    }

    fn adapter(
        connector: PairedConnector,
    ) -> MailNoticeDelivery<PairedConnector, impl MailDateSource> {
        MailNoticeDelivery::new(
            connector,
            || "Mon, 14 Dec 2026 10:00:00 GMT".to_owned(),
            MailDeliveryConfig {
                edition: Edition::Standard,
                portal: PortalOrigin::parse("https://portal.example").unwrap(),
                smtp_username: "sender@example.test".to_owned(),
                smtp_password: Zeroizing::new("secret".to_owned()),
                ehlo: "worker.example".to_owned(),
                per_io_timeout: Duration::from_secs(2),
            },
        )
        .unwrap()
    }

    async fn relay_until_data_end(relay: &mut DuplexStream, final_reply: Option<&[u8]>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        relay
            .write_all(
                b"220 ready\r\n250 relay\r\n235 ok\r\n250 sender\r\n250 rcpt\r\n354 data\r\n",
            )
            .await
            .unwrap();
        let mut captured = Vec::new();
        let mut byte = [0; 1];
        loop {
            relay.read_exact(&mut byte).await.unwrap();
            captured.push(byte[0]);
            if captured.ends_with(b"\r\n.\r\n") {
                break;
            }
        }
        assert!(
            captured
                .windows(b"\r\nDATA\r\n".len())
                .any(|w| w == b"\r\nDATA\r\n")
        );
        if let Some(reply) = final_reply {
            relay.write_all(reply).await.unwrap();
        }
    }

    #[test]
    fn maps_fixed_failure_categories_without_raw_errors() {
        assert!(decision(("uncertain", "smtp_ambiguous")).outcome == DeliveryOutcome::Uncertain);
        assert!(
            decision(("retry", "worker_deadline")).reason == Some(DeliveryReason::WorkerDeadline)
        );
        assert!(
            fixed(DeliveryOutcome::Failed, DeliveryReason::SmtpTls).reason
                == Some(DeliveryReason::SmtpTls)
        );
    }

    #[tokio::test]
    async fn smtp_success_is_accepted_and_post_data_deadline_is_uncertain() {
        let (client, mut relay) = tokio::io::duplex(8192);
        let mut delivery = adapter(PairedConnector(Some(client), false));
        let message = delivery
            .validate_and_compose(&lease(), &prepared())
            .unwrap_or_else(|_| panic!("synthetic prepared notice is valid"));
        let server = async { relay_until_data_end(&mut relay, Some(b"250 queued\r\n")).await };
        let notice = lease();
        let send = delivery.deliver(
            &notice,
            message,
            Instant::now() + Duration::from_secs(1),
            Duration::from_millis(5),
        );
        let (decision, ()) = tokio::join!(send, server);
        assert!(decision.outcome == DeliveryOutcome::Accepted);
        assert!(decision.reason.is_none());

        let (client, mut relay) = tokio::io::duplex(8192);
        let mut delivery = adapter(PairedConnector(Some(client), false));
        let message = delivery
            .validate_and_compose(&lease(), &prepared())
            .unwrap_or_else(|_| panic!("synthetic prepared notice is valid"));
        let server = async {
            relay_until_data_end(&mut relay, None).await;
            use tokio::io::AsyncReadExt;
            let mut probe = [0; 1];
            let eof = tokio::time::timeout(Duration::from_secs(1), relay.read(&mut probe))
                .await
                .expect("client closes after the DATA deadline")
                .unwrap();
            assert_eq!(eof, 0);
        };
        let deadline = Instant::now() + Duration::from_millis(30);
        let notice = lease();
        let send = delivery.deliver(&notice, message, deadline, Duration::from_millis(5));
        let (decision, ()) = tokio::join!(send, server);
        assert!(decision.outcome == DeliveryOutcome::Uncertain);
        assert!(decision.reason == Some(DeliveryReason::WorkerDeadline));
    }

    #[tokio::test]
    async fn deadline_before_connect_retries_and_explicit_rejection_is_classified() {
        let mut delivery = adapter(PairedConnector(None, true));
        let message = delivery
            .validate_and_compose(&lease(), &prepared())
            .unwrap_or_else(|_| panic!("synthetic prepared notice is valid"));
        let decision = delivery
            .deliver(
                &lease(),
                message,
                Instant::now() + Duration::from_millis(10),
                Duration::from_millis(5),
            )
            .await;
        assert!(decision.outcome == DeliveryOutcome::Retry);
        assert!(decision.reason == Some(DeliveryReason::WorkerDeadline));

        let (client, mut relay) = tokio::io::duplex(8192);
        let mut delivery = adapter(PairedConnector(Some(client), false));
        let message = delivery
            .validate_and_compose(&lease(), &prepared())
            .unwrap_or_else(|_| panic!("synthetic prepared notice is valid"));
        let server = async {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            relay
                .write_all(b"220 ready\r\n250 relay\r\n235 ok\r\n250 sender\r\n550 rejected\r\n")
                .await
                .unwrap();
            let expected = b"EHLO worker.example\r\nAUTH PLAIN AHNlbmRlckBleGFtcGxlLnRlc3QAc2VjcmV0\r\nMAIL FROM:<sender@example.test>\r\nRCPT TO:<recipient@example.test>\r\n";
            let mut captured = vec![0; expected.len()];
            relay.read_exact(&mut captured).await.unwrap();
            assert_eq!(captured, expected);
        };
        let notice = lease();
        let send = delivery.deliver(
            &notice,
            message,
            Instant::now() + Duration::from_secs(1),
            Duration::from_secs(1),
        );
        let (decision, ()) = tokio::join!(send, server);
        assert!(decision.outcome == DeliveryOutcome::Failed);
        assert!(decision.reason == Some(DeliveryReason::SmtpRecipientRejected));
    }

    #[tokio::test]
    async fn data_rejection_and_lost_final_reply_are_never_accepted() {
        let (client, mut relay) = tokio::io::duplex(8192);
        let mut delivery = adapter(PairedConnector(Some(client), false));
        let message = delivery
            .validate_and_compose(&lease(), &prepared())
            .unwrap_or_else(|_| panic!("synthetic prepared notice is valid"));
        let server = async { relay_until_data_end(&mut relay, Some(b"554 rejected\r\n")).await };
        let notice = lease();
        let send = delivery.deliver(
            &notice,
            message,
            Instant::now() + Duration::from_secs(1),
            Duration::from_secs(1),
        );
        let (decision, ()) = tokio::join!(send, server);
        assert!(decision.outcome == DeliveryOutcome::Failed);
        assert!(decision.reason == Some(DeliveryReason::SmtpDataRejected));

        let (client, mut relay) = tokio::io::duplex(8192);
        let mut delivery = adapter(PairedConnector(Some(client), false));
        let message = delivery
            .validate_and_compose(&lease(), &prepared())
            .unwrap_or_else(|_| panic!("synthetic prepared notice is valid"));
        let server = async {
            relay_until_data_end(&mut relay, None).await;
            drop(relay);
        };
        let notice = lease();
        let send = delivery.deliver(
            &notice,
            message,
            Instant::now() + Duration::from_secs(1),
            Duration::from_secs(1),
        );
        let (decision, ()) = tokio::join!(send, server);
        assert!(decision.outcome == DeliveryOutcome::Uncertain);
        assert!(decision.reason == Some(DeliveryReason::SmtpAmbiguous));
    }
}
