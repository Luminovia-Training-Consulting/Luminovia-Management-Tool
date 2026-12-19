//! Ported from `scripts/notification-mail-api-check.mjs`.
//! Real disposable Auth/PostgREST -> Rust worker -> loopback-only SMTP.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::time::{Duration, SystemTime};

use base64::{Engine, engine::general_purpose::STANDARD};
use luminovia_backend::mail_notice_assembly::{Edition, PortalOrigin};
use luminovia_backend::mail_notice_delivery::{
    ConnectFailure, MailDeliveryConfig, MailNoticeDelivery, MailStreamConnector,
};
use luminovia_backend::mail_notice_round::{self, NoticeLease, NotificationQueue, TokioClock};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout};
use zeroize::Zeroizing;

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{ApiFixture, SupabaseClient, TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::random_uuid;

const MAX_SMTP_COMMAND_BYTES: usize = 8192;
const MAX_CAPTURED_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

struct FixtureQueue<'a> {
    service: &'a SupabaseClient,
}

impl NotificationQueue for FixtureQueue<'_> {
    type Error = QaError;

    async fn refresh_reminders(
        &mut self,
        limit: u32,
        _deadline: Instant,
        _max_wait: Duration,
    ) -> Result<u32, Self::Error> {
        let val = checked(
            self.service
                .rpc(
                    "refresh_notification_reminders",
                    json!({ "p_limit": limit }),
                )
                .await?,
            "refresh_notification_reminders",
        )?;
        val.as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| QaError::new("refresh_notification_reminders must return integer"))
    }

    async fn lease_emails(
        &mut self,
        limit: usize,
        _deadline: Instant,
        _max_wait: Duration,
    ) -> Result<Vec<NoticeLease>, Self::Error> {
        let p_limit = i32::try_from(limit).map_err(|_| QaError::new("invalid batch limit"))?;
        let val = checked(
            self.service
                .rpc("lease_notification_emails", json!({ "p_limit": p_limit }))
                .await?,
            "lease_notification_emails",
        )?;
        let items = val
            .as_array()
            .ok_or_else(|| QaError::new("lease_notification_emails must return array"))?;
        let mut leases = Vec::with_capacity(items.len());
        for item in items {
            let id = item["id"]
                .as_str()
                .ok_or_else(|| QaError::new("lease missing id"))?
                .to_owned();
            let lease_token = item["lease_token"]
                .as_str()
                .ok_or_else(|| QaError::new("lease missing lease_token"))?
                .to_owned();
            leases.push(NoticeLease { id, lease_token });
        }
        Ok(leases)
    }

    async fn prepare(
        &mut self,
        lease: &NoticeLease,
        _deadline: Instant,
        _max_wait: Duration,
    ) -> Result<Option<Value>, Self::Error> {
        let val = checked(
            self.service
                .rpc(
                    "prepare_notification_email",
                    json!({
                        "p_id": lease.id,
                        "p_lease_token": lease.lease_token,
                    }),
                )
                .await?,
            "prepare_notification_email",
        )?;
        Ok((!val.is_null()).then_some(val))
    }

    async fn finish(
        &mut self,
        lease: &NoticeLease,
        outcome: &'static str,
        reason: Option<&'static str>,
        _deadline: Instant,
        _max_wait: Duration,
    ) -> Result<bool, Self::Error> {
        let val = checked(
            self.service
                .rpc(
                    "finish_notification_email",
                    json!({
                        "p_id": lease.id,
                        "p_lease_token": lease.lease_token,
                        "p_outcome": outcome,
                        "p_error_code": reason,
                    }),
                )
                .await?,
            "finish_notification_email",
        )?;
        val.as_bool()
            .ok_or_else(|| QaError::new("finish_notification_email must return boolean"))
    }
}

struct LoopbackSmtpConnector {
    addr: SocketAddr,
}

impl MailStreamConnector for LoopbackSmtpConnector {
    type Stream = TcpStream;

    async fn connect(&mut self, per_io_timeout: Duration) -> Result<Self::Stream, ConnectFailure> {
        timeout(per_io_timeout, TcpStream::connect(self.addr))
            .await
            .map_err(|_| ConnectFailure::Connection)?
            .map_err(|_| ConnectFailure::Connection)
    }
}

async fn handle_smtp_connection(
    stream: &mut TcpStream,
    mode: &str,
) -> Result<Option<Vec<u8>>, QaError> {
    let mut reader = BufReader::new(stream);
    reader
        .get_mut()
        .write_all(b"220 loopback ready\r\n")
        .await?;
    reader.get_mut().flush().await?;

    let mut captured = None;
    loop {
        let mut line = Vec::new();
        let n = reader.read_until(b'\n', &mut line).await?;
        if n == 0 {
            break;
        }
        if line.len() > MAX_SMTP_COMMAND_BYTES {
            return Err(QaError::new("SMTP command line exceeded bound"));
        }
        let cmd = line.strip_suffix(b"\r\n").unwrap_or(&line);
        let verb = cmd
            .split(|b| *b == b' ')
            .next()
            .unwrap_or(cmd)
            .to_ascii_uppercase();
        match verb.as_slice() {
            b"EHLO" | b"HELO" | b"MAIL" | b"RCPT" | b"RSET" | b"NOOP" => {
                reader.get_mut().write_all(b"250 ok\r\n").await?;
                reader.get_mut().flush().await?;
            }
            b"AUTH" => {
                reader.get_mut().write_all(b"235 authenticated\r\n").await?;
                reader.get_mut().flush().await?;
            }
            b"DATA" => {
                reader
                    .get_mut()
                    .write_all(b"354 end with <CR><LF>.<CR><LF>\r\n")
                    .await?;
                reader.get_mut().flush().await?;
                let mut raw = Vec::new();
                loop {
                    let mut data_line = Vec::new();
                    let read = reader.read_until(b'\n', &mut data_line).await?;
                    if read == 0 {
                        return Err(QaError::new("Unexpected EOF during SMTP DATA"));
                    }
                    if data_line == b".\r\n" {
                        break;
                    }
                    if raw.len().saturating_add(data_line.len()) > MAX_CAPTURED_MESSAGE_BYTES {
                        return Err(QaError::new("Captured SMTP message exceeded bound"));
                    }
                    let unstuffed = data_line.strip_prefix(b".").unwrap_or(&data_line);
                    raw.extend_from_slice(unstuffed);
                }
                captured = Some(raw);
                if mode == "ambiguous_data" {
                    // Drop the socket with no reply after DATA end to simulate lost final reply.
                    break;
                }
                reader.get_mut().write_all(b"250 queued\r\n").await?;
                reader.get_mut().flush().await?;
            }
            b"QUIT" => {
                reader.get_mut().write_all(b"221 bye\r\n").await?;
                reader.get_mut().flush().await?;
                break;
            }
            _ => {
                reader.get_mut().write_all(b"500 unsupported\r\n").await?;
                reader.get_mut().flush().await?;
            }
        }
    }
    Ok(captured)
}

struct ParsedMime {
    message_id: String,
    recipient: String,
    subject: String,
    body: String,
}

fn decode_utf8_b_word(token: &str) -> Option<Vec<u8>> {
    let inner = token.strip_suffix("?=")?;
    let (prefix, payload) = inner.split_at_checked(10)?;
    if !prefix.eq_ignore_ascii_case("=?utf-8?b?") {
        return None;
    }
    STANDARD.decode(payload).ok()
}

fn decode_encoded_words(value: &str) -> Result<String, QaError> {
    let mut out = String::new();
    let mut pending = Vec::new();
    for token in value.split_ascii_whitespace() {
        if let Some(decoded) = decode_utf8_b_word(token) {
            pending.extend_from_slice(&decoded);
        } else {
            if !pending.is_empty() {
                let text = String::from_utf8(std::mem::take(&mut pending))
                    .map_err(|_| QaError::new("Invalid UTF-8 in encoded header word"))?;
                out.push_str(&text);
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(token);
        }
    }
    if !pending.is_empty() {
        let text = String::from_utf8(pending)
            .map_err(|_| QaError::new("Invalid UTF-8 in encoded header word"))?;
        out.push_str(&text);
    }
    Ok(out)
}

fn parse_captured_mime(raw: &[u8]) -> Result<ParsedMime, QaError> {
    let text =
        std::str::from_utf8(raw).map_err(|_| QaError::new("Captured MIME is not valid UTF-8"))?;
    let (header_block, body_block) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| QaError::new("Captured MIME missing header/body separator"))?;

    let mut headers: Vec<(String, String)> = Vec::new();
    for line in header_block.split("\r\n") {
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some((_, value)) = headers.last_mut() {
                value.push(' ');
                value.push_str(line.trim_start());
            } else {
                return Err(QaError::new("Captured MIME starts with continuation line"));
            }
        } else if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        } else {
            return Err(QaError::new("Captured MIME contains malformed header line"));
        }
    }

    let find = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    };
    let message_id = find("message-id")
        .ok_or_else(|| QaError::new("Captured MIME missing Message-ID"))?
        .to_owned();
    let recipient = find("to")
        .ok_or_else(|| QaError::new("Captured MIME missing To"))?
        .to_owned();
    let raw_subject =
        find("subject").ok_or_else(|| QaError::new("Captured MIME missing Subject"))?;
    let subject = decode_encoded_words(raw_subject)?;

    let body = if find("content-transfer-encoding")
        .is_some_and(|enc| enc.eq_ignore_ascii_case("base64"))
    {
        let compact: Vec<u8> = body_block
            .bytes()
            .filter(|b| !matches!(b, b'\r' | b'\n' | b' ' | b'\t'))
            .collect();
        let decoded = STANDARD
            .decode(compact)
            .map_err(|_| QaError::new("Captured MIME body invalid base64"))?;
        let text = String::from_utf8(decoded)
            .map_err(|_| QaError::new("Captured MIME body invalid UTF-8"))?;
        text.replace("\r\n", "\n")
    } else {
        body_block.replace("\r\n", "\n")
    };

    Ok(ParsedMime {
        message_id,
        recipient,
        subject,
        body,
    })
}

async fn run_worker(service: &SupabaseClient, mode: &str) -> Result<Value, QaError> {
    if !matches!(mode, "accepted" | "ambiguous_data") {
        return Err(QaError::new(format!(
            "Unsupported loopback SMTP fixture mode: {mode}"
        )));
    }

    let portal = PortalOrigin::parse("http://127.0.0.1:5273")
        .map_err(|_| QaError::new("Invalid portal origin fixture"))?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;

    let mut queue = FixtureQueue { service };
    let mut delivery = MailNoticeDelivery::new(
        LoopbackSmtpConnector { addr },
        || httpdate::fmt_http_date(SystemTime::now()),
        MailDeliveryConfig {
            edition: Edition::Standard,
            portal,
            smtp_username: "info@example.invalid".to_owned(),
            smtp_password: Zeroizing::new("fictional-smtp-fixture".to_owned()),
            ehlo: "localhost".to_owned(),
            per_io_timeout: Duration::from_secs(5),
        },
    )
    .map_err(|_| QaError::new("Loopback mail delivery configuration rejected"))?;

    let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
    let mode_owned = mode.to_owned();
    let server_task = tokio::spawn(async move {
        let mut messages = Vec::new();
        loop {
            tokio::select! {
                _ = &mut shutdown_rx => break,
                accepted = listener.accept() => {
                    let (mut stream, _) = accepted.map_err(QaError::from)?;
                    if let Some(raw) = handle_smtp_connection(&mut stream, &mode_owned).await? {
                        messages.push(raw);
                    }
                }
            }
        }
        Ok::<Vec<Vec<u8>>, QaError>(messages)
    });

    let round_result = mail_notice_round::run_round(
        &mut queue,
        &mut delivery,
        &TokioClock,
        false,
        10,
        Duration::from_secs(30),
        Duration::from_secs(5),
    )
    .await;

    let _ = shutdown_tx.send(());
    let raw_messages = match timeout(Duration::from_secs(5), server_task).await {
        Ok(Ok(Ok(messages))) => messages,
        Ok(Ok(Err(err))) => return Err(err),
        Ok(Err(_)) => return Err(QaError::new("Loopback SMTP server task failed")),
        Err(_) => return Err(QaError::new("Loopback SMTP server did not shut down")),
    };

    let counts = round_result
        .map_err(|err| QaError::new(format!("Loopback mail worker round failed: {err:?}")))?;

    let mut ids = Vec::with_capacity(raw_messages.len());
    let mut recipients = Vec::with_capacity(raw_messages.len());
    let mut subjects = Vec::with_capacity(raw_messages.len());
    let mut bodies = Vec::with_capacity(raw_messages.len());
    for raw in raw_messages {
        let parsed = parse_captured_mime(&raw)?;
        ids.push(parsed.message_id);
        recipients.push(parsed.recipient);
        subjects.push(parsed.subject);
        bodies.push(parsed.body);
    }

    Ok(json!({
        "counts": {
            "accepted": counts.accepted,
            "retry": counts.retry,
            "failed": counts.failed,
            "uncertain": counts.uncertain,
            "suppressed": counts.suppressed,
            "rpc_errors": counts.rpc_errors,
        },
        "messages": ids.len(),
        "ids": ids,
        "recipients": recipients,
        "subjects": subjects,
        "bodies": bodies,
    }))
}

async fn outbox_state(fixture: &ApiFixture, notification_id: &str) -> Result<String, QaError> {
    fixture
        .sql(&format!(
            "select state\n             from private.notification_email_outbox\n             where notification_id = {}",
            q(notification_id)
        ))
        .await
}

fn is_lower_uuid_like(s: &str) -> bool {
    s.len() == 36
        && s.bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-'))
}

#[derive(Clone)]
struct CompanyScope {
    label: &'static str,
    id: String,
    run: String,
}

#[allow(clippy::too_many_arguments)]
fn verify_delivery(
    result: &Value,
    delivery_id: &str,
    learner_email: &str,
    subject: &str,
    body_start: &str,
    template: &str,
    private_question: &str,
    private_answer: &str,
) {
    assert_eq!(result["counts"]["accepted"], 1);
    assert_eq!(result["counts"]["rpc_errors"], 0);
    assert_eq!(result["messages"], 1);
    assert_eq!(result["recipients"], json!([learner_email]));
    assert_eq!(
        result["ids"],
        json!([format!(
            "<luminovia-notification.{delivery_id}@luminovia.org>"
        )])
    );
    assert_eq!(result["subjects"], json!([subject]));
    let body = result["bodies"][0]
        .as_str()
        .expect("Expected string email body");
    assert!(body.starts_with(body_start));
    assert!(body.contains("http://127.0.0.1:5273/notifications"));
    assert!(!body.contains(template));
    assert!(!body.contains(private_question));
    assert!(!body.contains(private_answer));
}

async fn set_company_premium(
    admin: &TestActor,
    company: &CompanyScope,
    enabled: bool,
    version: i64,
) -> Result<(), QaError> {
    let label = format!("Commit company {} Premium change", company.label);
    let result = checked(
        admin
            .client
            .rpc(
                "set_company_premium",
                json!({
                    "p_organisation_id": company.id,
                    "p_enabled": enabled,
                    "p_expected_version": version,
                    "p_request_id": random_uuid(),
                }),
            )
            .await?,
        &label,
    )?;
    assert_eq!(
        result,
        json!({ "status": "updated", "enabled": enabled, "version": version + 1 })
    );
    Ok(())
}

async fn ask_and_answer_course_question(
    fixture: &ApiFixture,
    learner: &TestActor,
    admin: &TestActor,
    company: &CompanyScope,
    private_question: &str,
    private_answer: &str,
) -> Result<(String, String), QaError> {
    let created = checked(
        learner
            .client
            .rpc(
                "course_workspace_action",
                json!({
                    "p_run_id": company.run,
                    "p_action": "question",
                    "p_payload": { "body": private_question },
                    "p_expected_version": 0,
                }),
            )
            .await?,
        "Ask a question as the enrolled learner",
    )?;
    let question = created["id"]
        .as_str()
        .ok_or_else(|| QaError::new("question action missing id"))?;
    assert!(is_lower_uuid_like(question));

    checked(
        admin
            .client
            .rpc(
                "course_workspace_action",
                json!({
                    "p_run_id": company.run,
                    "p_action": "answer",
                    "p_payload": { "id": question, "answer": private_answer },
                    "p_expected_version": 1,
                }),
            )
            .await?,
        "Commit course answer as the permitted admin",
    )?;

    let receipt = fixture
        .sql(&format!(
            "select row_to_json(receipt) from (\n\
            select n.id as notification_id,o.id as delivery_id,o.state\n\
            from public.notifications n\n\
            join private.notification_email_outbox o on o.notification_id=n.id\n\
            where n.user_id={} and n.kind='course_answer' and n.resource_id={}\n\
        ) receipt",
            q(&learner.id),
            q(question),
        ))
        .await?;
    let parsed: Value = serde_json::from_str(&receipt)?;
    assert_eq!(parsed["state"], "pending");
    let notification_id = parsed["notification_id"]
        .as_str()
        .ok_or_else(|| QaError::new("receipt missing notification_id"))?
        .to_owned();
    let delivery_id = parsed["delivery_id"]
        .as_str()
        .ok_or_else(|| QaError::new("receipt missing delivery_id"))?
        .to_owned();
    Ok((notification_id, delivery_id))
}

async fn learner_inbox_ids(learner: &TestActor) -> Result<HashSet<String>, QaError> {
    let inbox = checked(
        learner.client.rpc_empty("notification_inbox").await?,
        "Read currently visible participant notices",
    )?;
    let ids = inbox["items"]
        .as_array()
        .ok_or_else(|| QaError::new("notification_inbox items must be array"))?
        .iter()
        .filter_map(|item| item.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    Ok(ids)
}

#[tokio::test]
async fn api_notification_mail() {
    if !qa::require_portal_test_mode("api_notification_mail") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("mail-worker-owner", "lecturer").await?;
        let peer = fixture.actor("mail-worker-peer", "lecturer").await?;
        {
            let service = fixture.service.clone();
            let owner_id = owner.id.clone();
            let peer_id = peer.id.clone();
            fixture.defer(async move {
                checked(
                    service
                        .from("notifications")
                        .delete()
                        .in_list("user_id", &[&owner_id, &peer_id])
                        .execute()
                        .await?,
                    "Remove own email notification fixtures",
                )?;
                Ok(())
            });
        }

        // The disposable seed can enqueue notifications for sample accounts.
        // Park every pre-existing pending delivery so the real service-wide
        // worker leases only this fixture's notices, then restore exact schedules.
        let parked = fixture
            .sql(&format!(
                "\n        with prior as (\n            select o.id, o.available_at\n            from private.notification_email_outbox o\n            left join public.notifications n on n.id = o.notification_id\n            where o.state = 'pending'\n              and (n.user_id is null or n.user_id not in ({}, {}))\n            for update of o\n        ), moved as (\n            update private.notification_email_outbox o\n            set available_at = 'infinity'::timestamptz\n            from prior where prior.id = o.id\n            returning prior.id, prior.available_at\n        )\n        select coalesce(jsonb_agg(to_jsonb(moved)), '[]'::jsonb) from moved\n    ",
                q(&owner.id),
                q(&peer.id),
            ))
            .await?;
        {
            let fixture_ref = fixture.clone();
            let parked_restore = parked.clone();
            fixture.defer(async move {
                fixture_ref
                    .sql(&format!(
                        "\n        update private.notification_email_outbox o\n        set available_at = prior.available_at\n        from jsonb_to_recordset({}::jsonb) as prior(id uuid, available_at timestamptz)\n        where o.id = prior.id and o.state = 'pending' and o.available_at = 'infinity'::timestamptz\n    ",
                        q(&parked_restore),
                    ))
                    .await?;
                Ok(())
            });
        }

        // Other unrelated deliveries must never be leased by this fixture.
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*)\n             from private.notification_email_outbox o\n             left join public.notifications n on n.id = o.notification_id\n             where (o.state in ('leased', 'sending')\n                    or (o.state = 'pending' and o.available_at <= now()))\n               and (n.user_id is null or n.user_id not in ({}, {}))",
                    q(&owner.id),
                    q(&peer.id),
                ))
                .await?,
            "0",
            "No unrelated delivery belongs in this disposable fixture"
        );

        let preferences = checked(
            owner.client.rpc_empty("delivery_preferences").await?,
            "Read actual channel defaults",
        )?;
        assert_eq!(preferences["email_enabled"], true);

        let mut current = checked(
            owner
                .client
                .rpc(
                    "save_delivery_preferences",
                    json!({
                        "p_expected_version": preferences["version"],
                        "p_payload": {
                            "email_enabled": true,
                            "quiet_start": Value::Null,
                            "quiet_end": Value::Null,
                            "time_zone": "Australia/Brisbane",
                        },
                    }),
                )
                .await?,
            "Set own delivery time zone using real Auth",
        )?;

        for (rpc_name, args) in [
            ("lease_notification_emails", json!({ "p_limit": 1 })),
            ("refresh_notification_reminders", json!({ "p_limit": 1 })),
            (
                "prepare_notification_email",
                json!({ "p_id": random_uuid(), "p_lease_token": random_uuid() }),
            ),
            (
                "finish_notification_email",
                json!({
                    "p_id": random_uuid(),
                    "p_lease_token": random_uuid(),
                    "p_outcome": "accepted",
                }),
            ),
        ] {
            assert_eq!(
                owner.client.rpc(rpc_name, args).await?.error_code(),
                Some("42501"),
                "Browser identity cannot call {rpc_name}"
            );
        }

        assert_eq!(
            checked(
                peer.client.rpc_empty("delivery_preferences").await?,
                "Peer isolation",
            )?["email_enabled"],
            true
        );

        let accepted = random_uuid();
        checked(
            fixture
                .service
                .from("notifications")
                .insert(json!({
                    "id": accepted,
                    "user_id": owner.id,
                    "kind": "claim_cancelled",
                    "resource_id": random_uuid(),
                }))
                .execute()
                .await?,
            "Commit own fictional cancellation notice",
        )?;
        assert_eq!(outbox_state(&fixture, &accepted).await?, "pending");

        let first = run_worker(&fixture.service, "accepted").await?;
        assert_eq!(first["counts"]["accepted"], 1);
        assert_eq!(first["counts"]["rpc_errors"], 0);
        assert_eq!(first["messages"], 1);
        assert_eq!(first["recipients"], json!([owner.email]));
        let accepted_outbox_id = fixture
            .sql(&format!(
                "select id from private.notification_email_outbox where notification_id={}",
                q(&accepted)
            ))
            .await?;
        assert_eq!(
            first["ids"][0],
            format!("<luminovia-notification.{accepted_outbox_id}@luminovia.org>")
        );
        assert_eq!(outbox_state(&fixture, &accepted).await?, "accepted");

        let uncertain = random_uuid();
        checked(
            fixture
                .service
                .from("notifications")
                .insert(json!({
                    "id": uncertain,
                    "user_id": owner.id,
                    "kind": "claim_cancelled",
                    "resource_id": random_uuid(),
                }))
                .execute()
                .await?,
            "Commit own fictional cancellation notice",
        )?;
        let lost_reply = run_worker(&fixture.service, "ambiguous_data").await?;
        assert_eq!(lost_reply["counts"]["uncertain"], 1);
        assert_eq!(lost_reply["messages"], 1);
        assert_eq!(outbox_state(&fixture, &uncertain).await?, "uncertain");
        let repeated = run_worker(&fixture.service, "accepted").await?;
        assert_eq!(
            repeated["messages"], 0,
            "A later scheduled batch cannot resend uncertain DATA"
        );
        assert_eq!(outbox_state(&fixture, &uncertain).await?, "uncertain");

        let suppressed = random_uuid();
        checked(
            fixture
                .service
                .from("notifications")
                .insert(json!({
                    "id": suppressed,
                    "user_id": owner.id,
                    "kind": "claim_cancelled",
                    "resource_id": random_uuid(),
                }))
                .execute()
                .await?,
            "Commit own fictional cancellation notice",
        )?;
        assert_eq!(outbox_state(&fixture, &suppressed).await?, "pending");
        current = checked(
            owner
                .client
                .rpc(
                    "save_delivery_preferences",
                    json!({
                        "p_expected_version": current["version"],
                        "p_payload": {
                            "email_enabled": false,
                            "quiet_start": Value::Null,
                            "quiet_end": Value::Null,
                            "time_zone": "Australia/Brisbane",
                        },
                    }),
                )
                .await?,
            "Withdraw opt-in after enqueue, before delivery",
        )?;
        assert_eq!(current["email_enabled"], false);
        let revoked = run_worker(&fixture.service, "accepted").await?;
        assert_eq!(revoked["messages"], 0);
        assert_eq!(revoked["counts"]["suppressed"], 1);
        assert_eq!(outbox_state(&fixture, &suppressed).await?, "suppressed");
        println!(
            "Actual Auth/PostgREST/Rust-worker/loopback-SMTP acceptance, uncertain fencing, opt-out recheck and browser worker denial passed."
        );

        // The participant has two independent company-course scopes. Its existing
        // delivery choice is seeded for this test; participant settings stay scoped.
        let admin = fixture.actor("premium-mail-admin", "admin").await?;
        let learner = fixture.actor("premium-mail-learner", "participant").await?;
        let template = random_uuid();
        let company_a = CompanyScope {
            label: "A",
            id: random_uuid(),
            run: random_uuid(),
        };
        let company_b = CompanyScope {
            label: "B",
            id: random_uuid(),
            run: random_uuid(),
        };
        let companies = [company_a.clone(), company_b.clone()];
        let company_ids = format!("{},{}", q(&company_a.id), q(&company_b.id));
        let run_ids = format!("{},{}", q(&company_a.run), q(&company_b.run));
        {
            let fixture_ref = fixture.clone();
            let admin_id = admin.id.clone();
            let learner_id = learner.id.clone();
            let template_id = template.clone();
            fixture.defer(async move {
                fixture_ref
                    .sql(&format!(
                        "\n        delete from public.notifications where user_id in ({}, {});\n        delete from private.company_premium_commands where organisation_id in ({company_ids});\n        delete from private.company_premium_audit where organisation_id in ({company_ids});\n        delete from private.company_premium_settings where organisation_id in ({company_ids});\n        delete from public.course_enrolments where course_run_id in ({run_ids});\n        delete from public.course_runs where id in ({run_ids});\n        delete from public.course_templates where id = {};\n        delete from public.organisations where id in ({company_ids});\n    ",
                        q(&admin_id),
                        q(&learner_id),
                        q(&template_id),
                    ))
                    .await?;
                Ok(())
            });
        }

        fixture
            .sql(&format!(
                "\n        insert into public.course_templates(id, title)\n        values ({}, 'Fictional Premium SMTP course');\n        update private.delivery_preferences set email_enabled = true\n        where user_id = {};\n        update public.profiles set locale = 'en' where id = {};\n    ",
                q(&template),
                q(&learner.id),
                q(&learner.id),
            ))
            .await?;

        let reference = checked(
            fixture
                .service
                .from("profiles")
                .select("luminovia_user_id")
                .eq("id", &learner.id)
                .single()
                .execute()
                .await?,
            "Read own fictional learner reference",
        )?;
        let lv_id = reference["luminovia_user_id"]
            .as_str()
            .ok_or_else(|| QaError::new("learner profile missing luminovia_user_id"))?;

        for company in &companies {
            let org_name = format!("Fictional Premium SMTP {}", company.label);
            fixture
                .sql(&format!(
                    "\n            insert into public.organisations(id, name) values\n                ({}, {});\n            insert into public.course_runs(id, template_id, organisation_id, published)\n            values ({}, {}, {}, true);\n        ",
                    q(&company.id),
                    q(&org_name),
                    q(&company.run),
                    q(&template),
                    q(&company.id),
                ))
                .await?;
            set_company_premium(&admin, company, true, 0).await?;
            checked(
                admin
                    .client
                    .rpc(
                        "request_company_participant_link",
                        json!({
                            "p_organisation_id": company.id,
                            "p_luminovia_user_id": lv_id,
                            "p_request_id": random_uuid(),
                        }),
                    )
                    .await?,
                "Request scoped link",
            )?;
            let invitations = checked(
                learner
                    .client
                    .rpc_empty("my_company_participant_invitations")
                    .await?,
                "Read learner invitations",
            )?;
            let invitation = invitations
                .as_array()
                .and_then(|arr| arr.iter().find(|row| row["organisation_id"] == company.id))
                .ok_or_else(|| QaError::new("Expected invitation for company"))?;
            checked(
                learner
                    .client
                    .rpc(
                        "accept_company_participant_invitation",
                        json!({
                            "p_organisation_id": company.id,
                            "p_expected_version": invitation["version"],
                            "p_request_id": random_uuid(),
                        }),
                    )
                    .await?,
                "Accept scoped link",
            )?;
            checked(
                admin
                    .client
                    .rpc(
                        "manage_course_enrolment",
                        json!({
                            "p_course_run_id": company.run,
                            "p_user_id": learner.id,
                            "p_status": "enrolled",
                        }),
                    )
                    .await?,
                "Enrol learner within the respective company",
            )?;
        }

        let private_question = "Fictional private question not for mail";
        let private_answer = "Fictional private answer not for mail";
        let (pending_a_notif, _pending_a_delivery) = ask_and_answer_course_question(
            &fixture,
            &learner,
            &admin,
            &company_a,
            private_question,
            private_answer,
        )
        .await?;
        let (pending_b_notif, pending_b_delivery) = ask_and_answer_course_question(
            &fixture,
            &learner,
            &admin,
            &company_b,
            private_question,
            private_answer,
        )
        .await?;
        assert!(learner_inbox_ids(&learner).await?.contains(&pending_a_notif));

        set_company_premium(&admin, &company_a, false, 1).await?;
        let while_off = learner_inbox_ids(&learner).await?;
        assert!(!while_off.contains(&pending_a_notif));
        assert!(while_off.contains(&pending_b_notif));

        let off_result = run_worker(&fixture.service, "accepted").await?;
        assert_eq!(off_result["counts"]["suppressed"], 1);
        assert_eq!(outbox_state(&fixture, &pending_a_notif).await?, "suppressed");
        assert_eq!(outbox_state(&fixture, &pending_b_notif).await?, "accepted");
        verify_delivery(
            &off_result,
            &pending_b_delivery,
            &learner.email,
            "Luminovia: Reply to a course question",
            "Reply to a course question",
            &template,
            private_question,
            private_answer,
        );

        set_company_premium(&admin, &company_a, true, 2).await?;
        assert!(learner_inbox_ids(&learner).await?.contains(&pending_a_notif));
        assert_eq!(
            run_worker(&fixture.service, "accepted").await?["messages"],
            0,
            "Reactivation cannot replay prior email"
        );
        assert_eq!(outbox_state(&fixture, &pending_a_notif).await?, "suppressed");
        assert_eq!(outbox_state(&fixture, &pending_b_notif).await?, "accepted");

        fixture
            .sql(&format!(
                "update public.profiles set locale = 'de' where id = {}",
                q(&learner.id)
            ))
            .await?;
        let (fresh_a_notif, fresh_a_delivery) = ask_and_answer_course_question(
            &fixture,
            &learner,
            &admin,
            &company_a,
            private_question,
            private_answer,
        )
        .await?;
        let fresh_result = run_worker(&fixture.service, "accepted").await?;
        verify_delivery(
            &fresh_result,
            &fresh_a_delivery,
            &learner.email,
            "Luminovia: Antwort auf eine Kursfrage",
            "Antwort auf eine Kursfrage",
            &template,
            private_question,
            private_answer,
        );
        assert_ne!(fresh_result["ids"][0], off_result["ids"][0]);
        assert_eq!(outbox_state(&fixture, &fresh_a_notif).await?, "accepted");
        assert_eq!(
            run_worker(&fixture.service, "accepted").await?["messages"],
            0
        );

        println!(
            "PASS Premium LMS two-company Auth/PostgREST/loopback SMTP: A OFF, B delivered, A ON without historical mail replay, private payload redaction and DE/EN Message-ID verification."
        );
        Ok(())
    })
    .await
    .expect("api_notification_mail failed");
}
