//! Signed company course/accounting webhook verifier, durable inbox, and receiver.
//! Ported from `scripts/examples/verify-company-course-webhook.mjs` and
//! `scripts/examples/company-course-webhook-receiver.mjs`.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use hmac::{Hmac, KeyInit, Mac};
use jiff::Timestamp;
use luminovia_backend::hex::{decode_lower, is_lower_hex};
use luminovia_backend::identifiers::is_uuid_lower;
use luminovia_backend::sysutil::now_utc_iso;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;
use tokio::sync::Mutex;

pub const WEBHOOK_BODY_LIMIT: usize = 65_536;

const ACCOUNTING_TYPES: &[&str] = &[
    "invoice.registered",
    "payment.recorded",
    "payment.reversed",
    "credit_note.applied",
    "credit_note.reversed",
    "refund.recorded",
    "refund.reversed",
];

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedWebhookEvent {
    pub id: String,
    pub event_type: String,
    pub version: i64,
    pub occurred_at: String,
    pub resource_field: &'static str,
    pub resource_id: String,
}

impl VerifiedWebhookEvent {
    fn canonical_json(&self) -> String {
        let mut map = Map::new();
        map.insert("id".to_owned(), Value::String(self.id.clone()));
        map.insert("type".to_owned(), Value::String(self.event_type.clone()));
        map.insert("version".to_owned(), json!(self.version));
        map.insert(
            "occurred_at".to_owned(),
            Value::String(self.occurred_at.clone()),
        );
        map.insert(
            self.resource_field.to_owned(),
            Value::String(self.resource_id.clone()),
        );
        Value::Object(map).to_string()
    }
}

pub fn is_webhook_signing_secret(secret: &str) -> bool {
    is_lower_hex(secret, 64)
}

fn parse_webhook_timestamp(s: &str) -> Option<i64> {
    if s.is_empty() || s.len() > 12 || s.starts_with('0') || !s.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    s.parse::<i64>().ok()
}

pub fn verify_company_course_webhook(
    body: &[u8],
    headers: &HeaderMap,
    secret: &str,
    now_ms: i64,
) -> Option<VerifiedWebhookEvent> {
    if body.is_empty() || body.len() > WEBHOOK_BODY_LIMIT || !is_webhook_signing_secret(secret) {
        return None;
    }
    let timestamp = headers.get("x-luminovia-timestamp")?.to_str().ok()?;
    let signature = headers.get("x-luminovia-signature")?.to_str().ok()?;
    let event_id = headers.get("x-luminovia-event-id")?.to_str().ok()?;

    let ts_secs = parse_webhook_timestamp(timestamp)?;
    if !is_uuid_lower(event_id) || (now_ms - ts_secs * 1000).abs() > 300_000 {
        return None;
    }
    let sig_hex = signature.strip_prefix("v1=")?;
    if !is_lower_hex(sig_hex, 64) {
        return None;
    }

    let key_bytes = decode_lower(secret)?;
    let sig_bytes = decode_lower(sig_hex)?;
    let mut mac = HmacSha256::new_from_slice(&key_bytes).ok()?;
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(body);
    let expected = mac.finalize().into_bytes();
    if expected.as_slice().ct_eq(&sig_bytes).unwrap_u8() != 1 {
        return None;
    }

    let text = std::str::from_utf8(body).ok()?;
    let val: Value = serde_json::from_str(text).ok()?;
    let obj = val.as_object()?;
    if obj.len() != 5 {
        return None;
    }
    if obj.get("id").and_then(Value::as_str) != Some(event_id)
        || obj.get("version").and_then(Value::as_i64) != Some(1)
    {
        return None;
    }
    let event_type = obj.get("type").and_then(Value::as_str)?.to_owned();
    let occurred_at = obj.get("occurred_at").and_then(Value::as_str)?.to_owned();
    // Reject invalid calendar dates and non-RFC3339 timestamps.
    occurred_at.parse::<Timestamp>().ok()?;

    let (resource_field, resource_val) = if event_type.starts_with("course.") {
        ("course_id", obj.get("course_id").and_then(Value::as_str)?)
    } else if ACCOUNTING_TYPES.contains(&event_type.as_str()) {
        ("invoice_id", obj.get("invoice_id").and_then(Value::as_str)?)
    } else {
        return None;
    };
    if !is_uuid_lower(resource_val) {
        return None;
    }

    Some(VerifiedWebhookEvent {
        id: event_id.to_owned(),
        event_type,
        version: 1,
        occurred_at,
        resource_field,
        resource_id: resource_val.to_owned(),
    })
}

#[derive(Debug, Serialize, Deserialize)]
struct InboxRow {
    id: String,
    event: Value,
    received_at: String,
}

struct InboxState {
    path: PathBuf,
    entries: HashMap<String, String>,
}

pub struct WebhookInbox {
    inner: Mutex<InboxState>,
}

impl WebhookInbox {
    pub fn open(path: &Path) -> Result<Self, String> {
        if !path.is_absolute() {
            return Err("invalid_webhook_receiver_configuration".to_owned());
        }
        let mut entries = HashMap::new();
        if path.exists() {
            let file = File::open(path).map_err(|e| format!("open inbox failed: {e}"))?;
            let reader = BufReader::new(file);
            for line in reader.lines() {
                let line = line.map_err(|e| format!("read inbox failed: {e}"))?;
                if line.trim().is_empty() {
                    continue;
                }
                let row: InboxRow =
                    serde_json::from_str(&line).map_err(|e| format!("corrupt inbox row: {e}"))?;
                entries.insert(row.id, row.event.to_string());
            }
        } else {
            let _ = OpenOptions::new()
                .create_new(true)
                .write(true)
                .truncate(false)
                .open(path)
                .map_err(|e| format!("create inbox failed: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
            }
        }
        Ok(Self {
            inner: Mutex::new(InboxState {
                path: path.to_path_buf(),
                entries,
            }),
        })
    }

    pub async fn accept(
        &self,
        event: &VerifiedWebhookEvent,
        received: &str,
    ) -> Result<bool, String> {
        let mut guard = self.inner.lock().await;
        let envelope = event.canonical_json();
        if let Some(prev_json) = guard.entries.get(&event.id) {
            if *prev_json == envelope {
                return Ok(true);
            }
            let prev: Value = serde_json::from_str(prev_json).map_err(|e| e.to_string())?;
            let curr: Value = serde_json::from_str(&envelope).map_err(|e| e.to_string())?;
            let prev_ts = prev
                .get("occurred_at")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<Timestamp>().ok());
            let curr_ts = event.occurred_at.parse::<Timestamp>().ok();
            let same_instant = prev_ts.is_some() && prev_ts == curr_ts;
            let same_rest = prev.get("id") == curr.get("id")
                && prev.get("type") == curr.get("type")
                && prev.get("version") == curr.get("version")
                && prev.get(event.resource_field) == curr.get(event.resource_field);
            return Ok(same_instant && same_rest);
        }

        let row = InboxRow {
            id: event.id.clone(),
            event: serde_json::from_str(&envelope).map_err(|e| e.to_string())?,
            received_at: received.to_owned(),
        };
        let mut line = serde_json::to_string(&row).map_err(|e| e.to_string())?;
        line.push('\n');

        let mut file = OpenOptions::new()
            .create(false)
            .append(true)
            .open(&guard.path)
            .map_err(|e| format!("open inbox for append failed: {e}"))?;
        file.write_all(line.as_bytes())
            .map_err(|e| format!("write inbox failed: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("sync inbox failed: {e}"))?;
        guard.entries.insert(event.id.clone(), envelope);
        Ok(true)
    }
}

#[derive(Clone)]
struct ReceiverState {
    inbox: Arc<WebhookInbox>,
    secret: String,
}

fn reply_empty(status: StatusCode, extra: &[(&str, &str)]) -> Response {
    let mut builder = Response::builder()
        .status(status)
        .header("Cache-Control", "no-store");
    for &(k, v) in extra {
        builder = builder.header(k, v);
    }
    builder
        .body(Body::empty())
        .unwrap_or_else(|_| status.into_response())
}

async fn handle_webhook(State(state): State<ReceiverState>, req: Request<Body>) -> Response {
    if req.uri().path_and_query().map(|pq| pq.as_str()) != Some("/course-events") {
        return reply_empty(StatusCode::NOT_FOUND, &[("Connection", "close")]);
    }
    if req.method() != Method::POST {
        return reply_empty(
            StatusCode::METHOD_NOT_ALLOWED,
            &[("Allow", "POST"), ("Connection", "close")],
        );
    }
    let content_type = req
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .map(|s| s.trim().to_ascii_lowercase());
    let encoding = req
        .headers()
        .get("content-encoding")
        .and_then(|v| v.to_str().ok());
    if content_type.as_deref() != Some("application/json")
        || encoding.is_some_and(|e| e != "identity")
    {
        return reply_empty(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            &[("Connection", "close")],
        );
    }
    if req
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<usize>().ok())
        .is_some_and(|len| len > WEBHOOK_BODY_LIMIT)
    {
        return reply_empty(StatusCode::PAYLOAD_TOO_LARGE, &[("Connection", "close")]);
    }

    let headers = req.headers().clone();
    let Ok(bytes) = axum::body::to_bytes(req.into_body(), WEBHOOK_BODY_LIMIT).await else {
        return reply_empty(StatusCode::PAYLOAD_TOO_LARGE, &[("Connection", "close")]);
    };

    let now_ms = Timestamp::now().as_millisecond();
    let Some(event) = verify_company_course_webhook(&bytes, &headers, &state.secret, now_ms) else {
        return reply_empty(StatusCode::UNAUTHORIZED, &[]);
    };

    match state.inbox.accept(&event, &now_utc_iso()).await {
        Ok(true) => reply_empty(StatusCode::NO_CONTENT, &[]),
        Ok(false) => reply_empty(StatusCode::CONFLICT, &[]),
        Err(_) => reply_empty(StatusCode::SERVICE_UNAVAILABLE, &[]),
    }
}

pub fn webhook_router(database_path: &Path, secret: &str) -> Result<Router, String> {
    if !database_path.is_absolute() || !is_webhook_signing_secret(secret) {
        return Err("invalid_webhook_receiver_configuration".to_owned());
    }
    let inbox = Arc::new(WebhookInbox::open(database_path)?);
    let state = ReceiverState {
        inbox,
        secret: secret.to_owned(),
    };
    Ok(Router::new()
        .fallback(any(handle_webhook))
        .with_state(state))
}

pub fn read_latest_receipts(database_path: &Path, limit: usize) -> Result<Vec<Value>, String> {
    let file = File::open(database_path).map_err(|e| format!("open receipts failed: {e}"))?;
    let mut rows = Vec::new();
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|e| format!("read receipts failed: {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let row: InboxRow =
            serde_json::from_str(&line).map_err(|e| format!("invalid receipt row: {e}"))?;
        rows.push(json!({ "event": row.event, "received_at": row.received_at }));
    }
    rows.reverse();
    rows.truncate(limit);
    Ok(rows)
}

pub async fn run_webhook_receiver(args: &[String]) -> ExitCode {
    if args.len() > 1 {
        eprintln!(
            "Course webhook receiver failed. Check its private database path, signing key and local port."
        );
        return ExitCode::FAILURE;
    }
    let Some(db_env) = std::env::var("LUMINOVIA_WEBHOOK_RECEIVER_DB")
        .ok()
        .filter(|s| !s.is_empty())
    else {
        eprintln!(
            "Course webhook receiver failed. Check its private database path, signing key and local port."
        );
        return ExitCode::FAILURE;
    };
    let db_path = PathBuf::from(db_env);
    if !db_path.is_absolute() {
        eprintln!(
            "Course webhook receiver failed. Check its private database path, signing key and local port."
        );
        return ExitCode::FAILURE;
    }

    if args.first().map(String::as_str) == Some("receipts") {
        match read_latest_receipts(&db_path, 50) {
            Ok(rows) => {
                for r in rows {
                    println!("{r}");
                }
                return ExitCode::SUCCESS;
            }
            Err(_) => {
                eprintln!(
                    "Course webhook receiver failed. Check its private database path, signing key and local port."
                );
                return ExitCode::FAILURE;
            }
        }
    }
    if !args.is_empty() {
        eprintln!(
            "Course webhook receiver failed. Check its private database path, signing key and local port."
        );
        return ExitCode::FAILURE;
    }

    let secret = std::env::var("LUMINOVIA_WEBHOOK_RECEIVER_SECRET").unwrap_or_default();
    let port: u16 = match std::env::var("LUMINOVIA_WEBHOOK_RECEIVER_PORT") {
        Ok(val) => match val.parse() {
            Ok(p) => p,
            Err(_) => {
                eprintln!(
                    "Course webhook receiver failed. Check its private database path, signing key and local port."
                );
                return ExitCode::FAILURE;
            }
        },
        Err(_) => 8788,
    };

    let Ok(app) = webhook_router(&db_path, &secret) else {
        eprintln!(
            "Course webhook receiver failed. Check its private database path, signing key and local port."
        );
        return ExitCode::FAILURE;
    };
    let Ok(listener) = TcpListener::bind(("127.0.0.1", port)).await else {
        eprintln!(
            "Course webhook receiver failed. Check its private database path, signing key and local port."
        );
        return ExitCode::FAILURE;
    };
    if let Ok(addr) = listener.local_addr() {
        println!(
            "Course webhook receiver listening on http://127.0.0.1:{}/course-events",
            addr.port()
        );
    }
    let _ = axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await;
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use luminovia_backend::hex::encode_lower;
    use luminovia_backend::identifiers::random_uuid_v4;
    use tempfile::TempDir;

    const SECRET: &str = "abababababababababababababababababababababababababababababababab";

    fn sign_webhook(payload: &Value, secret: &str, now_ms: i64) -> (Vec<u8>, HeaderMap) {
        let ts = (now_ms / 1000).to_string();
        let body = payload.to_string().into_bytes();
        let key = decode_lower(secret).unwrap();
        let mut mac = HmacSha256::new_from_slice(&key).unwrap();
        mac.update(ts.as_bytes());
        mac.update(b".");
        mac.update(&body);
        let sig = encode_lower(&mac.finalize().into_bytes());
        let mut headers = HeaderMap::new();
        headers.insert("content-type", HeaderValue::from_static("application/json"));
        headers.insert(
            "x-luminovia-event-id",
            HeaderValue::from_str(payload["id"].as_str().unwrap()).unwrap(),
        );
        headers.insert("x-luminovia-timestamp", HeaderValue::from_str(&ts).unwrap());
        headers.insert(
            "x-luminovia-signature",
            HeaderValue::from_str(&format!("v1={sig}")).unwrap(),
        );
        (body, headers)
    }

    #[test]
    fn verifier_uses_raw_bytes_timestamp_and_matching_event_id() {
        let now = 1_795_256_000_000i64;
        let payload = json!({
            "id": "11111111-2222-3333-4444-555555555555",
            "type": "course.schedule_changed",
            "version": 1,
            "occurred_at": "2026-11-21T10:00:00+00:00",
            "course_id": "55555555-4444-3333-2222-111111111111"
        });
        let (body, headers) = sign_webhook(&payload, SECRET, now);
        assert!(verify_company_course_webhook(&body, &headers, SECRET, now).is_some());

        let mut padded = body.clone();
        padded.push(b' ');
        assert!(verify_company_course_webhook(&padded, &headers, SECRET, now).is_none());
        assert!(verify_company_course_webhook(&body, &headers, SECRET, now + 300_001).is_none());
        assert!(verify_company_course_webhook(&body, &headers, &"a".repeat(64), now).is_none());

        let mut mismatched = headers.clone();
        mismatched.insert(
            "x-luminovia-event-id",
            HeaderValue::from_static("55555555-4444-3333-2222-111111111111"),
        );
        assert!(verify_company_course_webhook(&body, &mismatched, SECRET, now).is_none());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn receiver_persists_dedupes_and_rejects_conflicts_over_http() {
        let dir = TempDir::new().unwrap();
        let db = dir.path().join("inbox.ndjson");
        let app = webhook_router(&db, SECRET).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let url = format!("http://{addr}/course-events");
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let now_ms = Timestamp::now().as_millisecond();

        let ev = json!({
            "id": random_uuid_v4().unwrap(),
            "type": "payment.recorded",
            "version": 1,
            "occurred_at": "2026-03-01T10:00:00.123456+01:00",
            "invoice_id": random_uuid_v4().unwrap()
        });
        let (body, hdrs) = sign_webhook(&ev, SECRET, now_ms);
        let send = |b: Vec<u8>, h: HeaderMap| client.post(&url).headers(h).body(b).send();

        assert_eq!(
            send(body.clone(), hdrs.clone()).await.unwrap().status(),
            204
        );
        assert_eq!(send(body, hdrs).await.unwrap().status(), 204);

        // Equivalent instant in UTC is accepted as replay.
        let mut eq_ev = ev.clone();
        eq_ev["occurred_at"] = json!("2026-03-01T09:00:00.123456+00:00");
        let (eq_b, eq_h) = sign_webhook(&eq_ev, SECRET, now_ms);
        assert_eq!(send(eq_b, eq_h).await.unwrap().status(), 204);

        // Sub-millisecond change conflicts.
        let mut bad_time = ev.clone();
        bad_time["occurred_at"] = json!("2026-03-01T09:00:00.123457+00:00");
        let (bt_b, bt_h) = sign_webhook(&bad_time, SECRET, now_ms);
        assert_eq!(send(bt_b, bt_h).await.unwrap().status(), 409);

        // Different resource ID conflicts.
        let mut conflict = ev.clone();
        conflict["invoice_id"] = json!(random_uuid_v4().unwrap());
        let (cf_b, cf_h) = sign_webhook(&conflict, SECRET, now_ms);
        assert_eq!(send(cf_b, cf_h).await.unwrap().status(), 409);

        // Wrong path / method / content-type.
        assert_eq!(client.get(&url).send().await.unwrap().status(), 405);
        assert_eq!(
            client
                .post(format!("http://{addr}/other"))
                .send()
                .await
                .unwrap()
                .status(),
            404
        );

        let receipts = read_latest_receipts(&db, 50).unwrap();
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0]["event"]["id"], ev["id"]);
    }
}
