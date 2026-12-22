//! Ported from `scripts/academy-course-webhooks-db-tests.mjs`.
//! Exercise both licensed academy editions against the shared queue and real signed receiver.
//! Includes private Rust port of `scripts/testing/company-course-webhook-http.mjs`
//! and `scripts/examples/company-course-webhook-receiver.mjs`.

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::future::Future;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    Router,
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use hmac::{Hmac, KeyInit, Mac};
use luminovia_backend::hex::is_lower_hex;
use luminovia_backend::identifiers::is_uuid_lower;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, renew_academy_installation_licence, sign_academy_licence,
};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

type HmacSha256 = Hmac<Sha256>;
const WEBHOOK_BODY_LIMIT: usize = 65_536;
const MAX_BATCH: usize = 10;

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        let hi = match pair[0] {
            b'0'..=b'9' => pair[0] - b'0',
            b'a'..=b'f' => pair[0] - b'a' + 10,
            _ => return None,
        };
        let lo = match pair[1] {
            b'0'..=b'9' => pair[1] - b'0',
            b'a'..=b'f' => pair[1] - b'a' + 10,
            _ => return None,
        };
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn is_webhook_signing_secret(secret: &str) -> bool {
    is_lower_hex(secret, 64)
}

fn is_accounting_event_type(ty: &str) -> bool {
    matches!(
        ty,
        "invoice.registered"
            | "payment.recorded"
            | "payment.reversed"
            | "credit_note.applied"
            | "credit_note.reversed"
            | "refund.recorded"
            | "refund.reversed"
    )
}

fn occurrence_time(value: &str) -> Option<(i64, i32)> {
    let ts = jiff::Timestamp::from_str(value).ok()?;
    Some((ts.as_second(), ts.subsec_nanosecond()))
}

fn verify_company_course_webhook(
    body: &[u8],
    headers: &HeaderMap,
    secret: &str,
    now_epoch_ms: i64,
) -> Option<Value> {
    if body.is_empty() || body.len() > WEBHOOK_BODY_LIMIT || !is_webhook_signing_secret(secret) {
        return None;
    }
    let timestamp = headers.get("x-luminovia-timestamp")?.to_str().ok()?;
    let signature = headers.get("x-luminovia-signature")?.to_str().ok()?;
    let event_id = headers.get("x-luminovia-event-id")?.to_str().ok()?;
    if timestamp.is_empty()
        || timestamp.len() > 12
        || !timestamp.bytes().all(|b| b.is_ascii_digit())
        || timestamp.starts_with('0')
        || !is_uuid_lower(event_id)
    {
        return None;
    }
    let ts_sec: i64 = timestamp.parse().ok()?;
    if (now_epoch_ms - ts_sec * 1000).abs() > 300_000 {
        return None;
    }
    let sig_hex = signature.strip_prefix("v1=")?;
    if !is_lower_hex(sig_hex, 64) {
        return None;
    }
    let secret_bytes = decode_hex(secret)?;
    let sig_bytes = decode_hex(sig_hex)?;
    let mut mac = HmacSha256::new_from_slice(&secret_bytes).ok()?;
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(body);
    let expected = mac.finalize().into_bytes();
    if !bool::from(expected.as_slice().ct_eq(&sig_bytes)) {
        return None;
    }
    let text = std::str::from_utf8(body).ok()?;
    let event: Value = serde_json::from_str(text).ok()?;
    let obj = event.as_object()?;
    if obj.get("id").and_then(Value::as_str) != Some(event_id)
        || obj.len() != 5
        || obj.get("version").and_then(Value::as_i64) != Some(1)
    {
        return None;
    }
    let ty = obj.get("type").and_then(Value::as_str)?;
    let occurred_at = obj.get("occurred_at").and_then(Value::as_str)?;
    occurrence_time(occurred_at)?;
    let resource = if ty.starts_with("course.") {
        obj.get("course_id").and_then(Value::as_str)
    } else if is_accounting_event_type(ty) {
        obj.get("invoice_id").and_then(Value::as_str)
    } else {
        None
    }?;
    if !is_uuid_lower(resource) {
        return None;
    }
    Some(event)
}

#[derive(Clone, Serialize, Deserialize)]
struct InboxEntry {
    id: String,
    event_json: String,
    received_at: String,
}

fn canonical_inbox_envelope(event: &Value, occurred_override: Option<&str>) -> Option<Value> {
    let ty = event.get("type")?.as_str()?;
    let id = event.get("id")?.as_str()?;
    let version = event.get("version")?.as_i64()?;
    let occurred_at = occurred_override.or_else(|| event.get("occurred_at")?.as_str())?;
    let mut map = serde_json::Map::new();
    map.insert("id".to_owned(), Value::String(id.to_owned()));
    map.insert("type".to_owned(), Value::String(ty.to_owned()));
    map.insert("version".to_owned(), Value::from(version));
    map.insert(
        "occurred_at".to_owned(),
        Value::String(occurred_at.to_owned()),
    );
    if ty.starts_with("course.") {
        map.insert(
            "course_id".to_owned(),
            Value::String(event.get("course_id")?.as_str()?.to_owned()),
        );
    } else {
        map.insert(
            "invoice_id".to_owned(),
            Value::String(event.get("invoice_id")?.as_str()?.to_owned()),
        );
    }
    Some(Value::Object(map))
}

struct FileInbox {
    path: PathBuf,
    entries: Vec<InboxEntry>,
}

impl FileInbox {
    fn open(path: &Path) -> Result<Self, QaError> {
        let entries = if path.exists() {
            let mut buf = String::new();
            File::open(path)?.read_to_string(&mut buf)?;
            if buf.trim().is_empty() {
                Vec::new()
            } else {
                serde_json::from_str(&buf)?
            }
        } else {
            Vec::new()
        };
        Ok(Self {
            path: path.to_path_buf(),
            entries,
        })
    }

    fn persist(&self) -> Result<(), QaError> {
        let tmp = self.path.with_extension("tmp");
        let data = serde_json::to_vec(&self.entries)?;
        {
            let mut file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&tmp)?;
            file.write_all(&data)?;
            file.sync_all()?;
        }
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    fn accept(&mut self, event: &Value, received_at: &str) -> Result<bool, QaError> {
        let id = event["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing event id"))?
            .to_owned();
        let occurred_at = event["occurred_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing occurred_at"))?;
        let envelope_val = canonical_inbox_envelope(event, None)
            .ok_or_else(|| QaError::new("invalid event envelope"))?;
        let envelope = serde_json::to_string(&envelope_val)?;

        if let Some(existing) = self.entries.iter().find(|entry| entry.id == id) {
            if existing.event_json == envelope {
                return Ok(true);
            }
            let retained: Value = serde_json::from_str(&existing.event_json)?;
            let retained_occ = retained["occurred_at"]
                .as_str()
                .ok_or_else(|| QaError::new("retained occurred_at missing"))?;
            if retained_occ != occurred_at {
                let Some(t1) = occurrence_time(occurred_at) else {
                    return Ok(false);
                };
                let Some(t2) = occurrence_time(retained_occ) else {
                    return Ok(false);
                };
                if t1 != t2 {
                    return Ok(false);
                }
            }
            let normalized = canonical_inbox_envelope(&retained, Some(occurred_at))
                .ok_or_else(|| QaError::new("invalid retained envelope"))?;
            return Ok(normalized == envelope_val);
        }

        self.entries.push(InboxEntry {
            id,
            event_json: envelope,
            received_at: received_at.to_owned(),
        });
        self.persist()?;
        Ok(true)
    }

    fn read_events(path: &Path) -> Result<Vec<Value>, QaError> {
        let inbox = Self::open(path)?;
        inbox
            .entries
            .into_iter()
            .map(|entry| Ok(serde_json::from_str(&entry.event_json)?))
            .collect()
    }
}

#[derive(Clone)]
struct ReceiverState {
    secret: String,
    inbox: Arc<Mutex<FileInbox>>,
}

struct OwnedHttpServer {
    url: String,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
}

impl OwnedHttpServer {
    async fn start(app: Router) -> Result<Self, QaError> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let (tx, rx) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = rx.await;
                })
                .await;
        });
        Ok(Self {
            url: format!("http://127.0.0.1:{}", addr.port()),
            shutdown: Some(tx),
            task: Some(task),
        })
    }

    async fn close(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

impl Drop for OwnedHttpServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

fn reply_status(status: StatusCode, extra: &[(&str, &str)]) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    for (k, v) in extra {
        if let (Ok(name), Ok(val)) = (
            header::HeaderName::from_bytes(k.as_bytes()),
            HeaderValue::from_str(v),
        ) {
            headers.insert(name, val);
        }
    }
    (status, headers).into_response()
}

async fn handle_receiver(State(state): State<ReceiverState>, request: Request) -> Response {
    if request.uri().path() != "/course-events" {
        return reply_status(StatusCode::NOT_FOUND, &[("connection", "close")]);
    }
    if request.method() != Method::POST {
        return reply_status(
            StatusCode::METHOD_NOT_ALLOWED,
            &[("allow", "POST"), ("connection", "close")],
        );
    }
    let content_type = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .map(|s| s.trim().to_ascii_lowercase());
    let encoding = request
        .headers()
        .get(header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok());
    if content_type.as_deref() != Some("application/json")
        || encoding.is_some_and(|enc| enc != "identity")
    {
        return reply_status(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            &[("connection", "close")],
        );
    }
    if let Some(len) = request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<usize>().ok())
        && len > WEBHOOK_BODY_LIMIT
    {
        return reply_status(StatusCode::PAYLOAD_TOO_LARGE, &[("connection", "close")]);
    }

    let req_headers = request.headers().clone();
    let Ok(body) = to_bytes(request.into_body(), WEBHOOK_BODY_LIMIT).await else {
        return reply_status(StatusCode::PAYLOAD_TOO_LARGE, &[("connection", "close")]);
    };
    let now = now_ms();
    let Some(event) = verify_company_course_webhook(&body, &req_headers, &state.secret, now) else {
        return reply_status(StatusCode::UNAUTHORIZED, &[]);
    };
    let received_at = match format_utc_millis(now) {
        Ok(ts) => ts,
        Err(_) => return reply_status(StatusCode::SERVICE_UNAVAILABLE, &[]),
    };
    let accepted = {
        let mut guard = match state.inbox.lock() {
            Ok(g) => g,
            Err(_) => return reply_status(StatusCode::SERVICE_UNAVAILABLE, &[]),
        };
        guard.accept(&event, &received_at)
    };
    match accepted {
        Ok(true) => reply_status(StatusCode::NO_CONTENT, &[]),
        Ok(false) => reply_status(StatusCode::CONFLICT, &[]),
        Err(_) => reply_status(StatusCode::SERVICE_UNAVAILABLE, &[]),
    }
}

async fn start_receiver(inbox_path: &Path, secret: &str) -> Result<OwnedHttpServer, QaError> {
    if !inbox_path.is_absolute() || !is_webhook_signing_secret(secret) {
        return Err(QaError::new("invalid_webhook_receiver_configuration"));
    }
    let inbox = Arc::new(Mutex::new(FileInbox::open(inbox_path)?));
    let state = ReceiverState {
        secret: secret.to_owned(),
        inbox,
    };
    let app = Router::new().fallback(handle_receiver).with_state(state);
    OwnedHttpServer::start(app).await
}

#[derive(Clone)]
struct BridgeState {
    db: Arc<TestDatabase>,
    key: String,
    destination: String,
    enforce_portal_gate: bool,
    calls: Arc<Mutex<Vec<String>>>,
}

async fn handle_bridge(State(state): State<BridgeState>, request: Request) -> Response {
    if request.method() != Method::POST {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let apikey_ok = request
        .headers()
        .get("apikey")
        .and_then(|v| v.to_str().ok())
        == Some(state.key.as_str());
    let auth_ok = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        == Some(format!("Bearer {}", state.key).as_str());
    if !apikey_ok || !auth_ok {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let route = request.uri().path().to_owned();
    let Ok(bytes) = to_bytes(request.into_body(), 65_536).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(body) = serde_json::from_slice::<Value>(&bytes) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    {
        let mut calls = state.calls.lock().expect("calls mutex");
        calls.push(route.clone());
    }
    let gate = if state.enforce_portal_gate {
        let rest_path = route.strip_prefix("/rest/v1").unwrap_or(&route);
        format!(
            "set request.method='POST'; set request.path={}; select public.require_portal_access(); ",
            q(rest_path)
        )
    } else {
        String::new()
    };
    match route.as_str() {
        "/rest/v1/rpc/lease_company_course_webhook" => {
            if body != json!({ "p_destinations": [state.destination] }) {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
            let stmt = format!(
                "set role service_role; {gate}select coalesce(public.lease_company_course_webhook(array[{}]),'null')",
                q(&state.destination)
            );
            match state.db.sql(&stmt).await {
                Ok(val) => (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, "application/json")],
                    val,
                )
                    .into_response(),
                Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            }
        }
        "/rest/v1/rpc/prepare_company_course_webhook" => {
            let (Some(p_id), Some(p_token)) = (
                body.get("p_id").and_then(Value::as_str),
                body.get("p_token").and_then(Value::as_str),
            ) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            let stmt = format!(
                "set role service_role; {gate}select coalesce(public.prepare_company_course_webhook({},{}),'null')",
                q(p_id),
                q(p_token),
            );
            match state.db.sql(&stmt).await {
                Ok(val) => {
                    let out = match serde_json::from_str::<Value>(&val) {
                        Ok(Value::Object(obj)) => {
                            let (Some(dest), Some(secret), Some(event)) = (
                                obj.get("destination").and_then(Value::as_str),
                                obj.get("signing_secret").and_then(Value::as_str),
                                obj.get("event"),
                            ) else {
                                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                            };
                            let (Some(event_id), Some(secret_bytes), Ok(body_str)) = (
                                event.get("id").and_then(Value::as_str),
                                decode_hex(secret),
                                serde_json::to_string(event),
                            ) else {
                                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                            };
                            let timestamp = (now_ms() / 1000).to_string();
                            let Ok(mut mac) = HmacSha256::new_from_slice(&secret_bytes) else {
                                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                            };
                            mac.update(timestamp.as_bytes());
                            mac.update(b".");
                            mac.update(body_str.as_bytes());
                            let sig_bytes = mac.finalize().into_bytes();
                            let signature = format!(
                                "v1={}",
                                sig_bytes
                                    .iter()
                                    .map(|b| format!("{b:02x}"))
                                    .collect::<String>()
                            );
                            json!({
                                "destination": dest,
                                "body": body_str,
                                "event_id": event_id,
                                "timestamp": timestamp,
                                "signature": signature,
                            })
                            .to_string()
                        }
                        Ok(other) => other.to_string(),
                        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
                    };
                    (
                        StatusCode::OK,
                        [(header::CONTENT_TYPE, "application/json")],
                        out,
                    )
                        .into_response()
                }
                Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            }
        }
        "/rest/v1/rpc/finish_company_course_webhook" => {
            let (Some(p_id), Some(p_token), Some(p_result)) = (
                body.get("p_id").and_then(Value::as_str),
                body.get("p_token").and_then(Value::as_str),
                body.get("p_result").and_then(Value::as_str),
            ) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            let stmt = format!(
                "set role service_role; {gate}\n          select public.finish_company_course_webhook({},{},{})",
                q(p_id),
                q(p_token),
                q(p_result),
            );
            match state.db.sql(&stmt).await {
                Ok(_) => StatusCode::NO_CONTENT.into_response(),
                Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            }
        }
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn call_webhook_rpc(
    http: &reqwest::Client,
    api_url: &str,
    service_key: &str,
    name: &str,
    args: &Value,
) -> Result<Value, QaError> {
    let resp = http
        .post(format!("{api_url}/rest/v1/rpc/{name}"))
        .header("Content-Type", "application/json")
        .header("apikey", service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .json(args)
        .send()
        .await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(QaError::new(format!(
            "Webhook RPC {name} failed with HTTP {}",
            status.as_u16()
        )));
    }
    if status == reqwest::StatusCode::NO_CONTENT {
        return Ok(Value::Null);
    }
    Ok(resp.json::<Value>().await?)
}

#[derive(Clone)]
struct SignedMessage {
    body: String,
    event_id: String,
    timestamp: String,
    signature: String,
}

async fn post_receiver(
    http: &reqwest::Client,
    receiver_url: &str,
    msg: &SignedMessage,
) -> Result<u16, QaError> {
    let resp = http
        .post(format!("{receiver_url}/course-events"))
        .header("Content-Type", "application/json")
        .header("X-Luminovia-Event-Id", &msg.event_id)
        .header("X-Luminovia-Timestamp", &msg.timestamp)
        .header("X-Luminovia-Signature", &msg.signature)
        .body(msg.body.clone())
        .send()
        .await?;
    Ok(resp.status().as_u16())
}

struct ReplacementOutcome {
    subscription: Value,
    resource: String,
}

type AsyncAction<'a> = Pin<Box<dyn Future<Output = Result<(), QaError>> + Send + 'a>>;
type AsyncValueAction<'a> = Pin<Box<dyn Future<Output = Result<Value, QaError>> + Send + 'a>>;

struct WebhookVerifyArgs<'a> {
    db: Arc<TestDatabase>,
    destination: &'a str,
    subscription: &'a Value,
    course: &'a str,
    enforce_portal_gate: bool,
    publish_next: Box<dyn FnMut() -> AsyncAction<'a> + Send + 'a>,
    revoke: Box<dyn FnMut() -> AsyncAction<'a> + Send + 'a>,
    read_history: Box<dyn FnMut() -> AsyncValueAction<'a> + Send + 'a>,
    publish_after_revocation: Box<dyn FnMut() -> AsyncAction<'a> + Send + 'a>,
    subscribe_replacement: Box<dyn FnMut() -> AsyncValueAction<'a> + Send + 'a>,
    rotated_course: &'a str,
    publish_rotated: Box<dyn FnMut() -> AsyncAction<'a> + Send + 'a>,
}

async fn verify_webhook_delivery_http(
    mut args: WebhookVerifyArgs<'_>,
) -> Result<(String, String), QaError> {
    let resource_key = "course_id";
    let resource_id = args.course.to_owned();
    let subscription_id = args.subscription["id"]
        .as_str()
        .ok_or_else(|| QaError::new("subscription.id missing"))?
        .to_owned();
    let subscription_secret = args.subscription["signing_secret"]
        .as_str()
        .ok_or_else(|| QaError::new("subscription.signing_secret missing"))?
        .to_owned();

    let key = format!(
        "{}{}",
        random_uuid().replace('-', ""),
        random_uuid().replace('-', "")
    )[..48]
        .to_owned();
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let bridge_state = BridgeState {
        db: args.db.clone(),
        key: key.clone(),
        destination: args.destination.to_owned(),
        enforce_portal_gate: args.enforce_portal_gate,
        calls: calls.clone(),
    };
    let bridge_app = Router::new()
        .fallback(handle_bridge)
        .with_state(bridge_state);
    let mut backend = OwnedHttpServer::start(bridge_app).await?;

    let dir = tempfile::TempDir::new()?;
    let inbox_path = dir.path().join("events.json");
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()?;

    let mut receiver = start_receiver(&inbox_path, &subscription_secret).await?;
    let mut next_receiver: Option<OwnedHttpServer> = None;

    let mut receiver_events: Vec<Value> = Vec::new();
    let expected_types: HashSet<String> = HashSet::from(["course.published".to_owned()]);
    let mut first_message: Option<SignedMessage> = None;
    let mut expected_resource = resource_id.clone();

    let api_url = backend.url.clone();
    let destination = args.destination.to_owned();

    // Helper closure-free dispatch function operating on explicit mutable state.
    struct DispatchCtx<'a> {
        http: &'a reqwest::Client,
        api_url: &'a str,
        key: &'a str,
        destination: &'a str,
        resource_key: &'a str,
        expected_types: &'a HashSet<String>,
        receiver_events: &'a mut Vec<Value>,
        first_message: &'a mut Option<SignedMessage>,
        expected_resource: &'a str,
    }

    async fn run_dispatch_with_hook<'a, F, Fut>(
        ctx: &mut DispatchCtx<'a>,
        receiver_url: &str,
        next_receiver_url: Option<&str>,
        mut on_resolve: F,
    ) -> Result<usize, QaError>
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = Result<(), QaError>>,
    {
        let mut processed = 0_usize;
        while processed < MAX_BATCH {
            let lease = call_webhook_rpc(
                ctx.http,
                ctx.api_url,
                ctx.key,
                "lease_company_course_webhook",
                &json!({ "p_destinations": [ctx.destination] }),
            )
            .await?;
            if lease.is_null() {
                break;
            }
            let mut outcome = "cancelled";
            let lease_dest = lease["destination"]
                .as_str()
                .ok_or_else(|| QaError::new("lease.destination missing"))?;
            let lease_id = lease["id"]
                .as_str()
                .ok_or_else(|| QaError::new("lease.id missing"))?;
            let lease_token = lease["token"]
                .as_str()
                .ok_or_else(|| QaError::new("lease.token missing"))?;
            if lease_dest == ctx.destination {
                on_resolve().await?;
                let prepared = call_webhook_rpc(
                    ctx.http,
                    ctx.api_url,
                    ctx.key,
                    "prepare_company_course_webhook",
                    &json!({ "p_id": lease_id, "p_token": lease_token }),
                )
                .await?;
                if !prepared.is_null() && prepared["destination"].as_str() == Some(lease_dest) {
                    let body = prepared["body"]
                        .as_str()
                        .ok_or_else(|| QaError::new("prepared.body missing"))?
                        .to_owned();
                    let event_id = prepared["event_id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("prepared.event_id missing"))?
                        .to_owned();
                    let timestamp = prepared["timestamp"]
                        .as_str()
                        .ok_or_else(|| QaError::new("prepared.timestamp missing"))?
                        .to_owned();
                    let signature = prepared["signature"]
                        .as_str()
                        .ok_or_else(|| QaError::new("prepared.signature missing"))?
                        .to_owned();
                    let message = SignedMessage {
                        body,
                        event_id,
                        timestamp,
                        signature,
                    };
                    let event: Value = serde_json::from_str(&message.body)?;
                    assert_eq!(event[ctx.resource_key], ctx.expected_resource);
                    assert_eq!(message.event_id, event["id"].as_str().unwrap_or_default());
                    let event_type = event["type"]
                        .as_str()
                        .ok_or_else(|| QaError::new("event.type missing"))?;
                    assert!(
                        ctx.expected_types.contains(event_type),
                        "Expected signed event type, got {event_type}"
                    );
                    let mut keys: Vec<String> = event
                        .as_object()
                        .ok_or_else(|| QaError::new("event must be object"))?
                        .keys()
                        .cloned()
                        .collect();
                    keys.sort();
                    let mut expected_keys = vec![
                        ctx.resource_key.to_owned(),
                        "id".to_owned(),
                        "occurred_at".to_owned(),
                        "type".to_owned(),
                        "version".to_owned(),
                    ];
                    expected_keys.sort();
                    assert_eq!(keys, expected_keys);

                    if ctx.first_message.is_none() {
                        *ctx.first_message = Some(message.clone());
                    }
                    if ctx.receiver_events.len() == 1 {
                        assert_eq!(
                            message.body,
                            ctx.first_message.as_ref().expect("first_message").body
                        );
                    }
                    if let Some(next_url) = next_receiver_url {
                        assert_eq!(post_receiver(ctx.http, receiver_url, &message).await?, 401);
                        assert_eq!(post_receiver(ctx.http, next_url, &message).await?, 204);
                    } else {
                        assert_eq!(post_receiver(ctx.http, receiver_url, &message).await?, 204);
                    }
                    ctx.receiver_events.push(event);
                    outcome = if ctx.receiver_events.len() == 1 {
                        "retry"
                    } else {
                        "delivered"
                    };
                }
            }
            call_webhook_rpc(
                ctx.http,
                ctx.api_url,
                ctx.key,
                "finish_company_course_webhook",
                &json!({ "p_id": lease_id, "p_token": lease_token, "p_result": outcome }),
            )
            .await?;
            processed += 1;
        }
        Ok(processed)
    }

    async fn run_dispatch<'a>(
        ctx: &mut DispatchCtx<'a>,
        receiver_url: &str,
        next_receiver_url: Option<&str>,
    ) -> Result<usize, QaError> {
        run_dispatch_with_hook(ctx, receiver_url, next_receiver_url, || async { Ok(()) }).await
    }

    let current_delivery = |db: Arc<TestDatabase>, sub_id: String, res_id: String| async move {
        db.sql_json(&format!(
            "select to_jsonb(d) from private.company_course_webhook_deliveries d
         where subscription_id={} and {resource_key}={} and event_type='course.published'",
            q(&sub_id),
            q(&res_id),
        ))
        .await
    };

    async fn check_history<'w>(
        read_history: &mut (dyn FnMut() -> AsyncValueAction<'w> + Send + 'w),
        row: &Value,
        event: &Value,
        sub_id: &str,
    ) -> Result<(), QaError> {
        let row_event_id = row["event_id"].as_str().unwrap_or_default().to_owned();
        let event_id = event["id"].as_str().unwrap_or_default().to_owned();
        assert_eq!(
            row_event_id, event_id,
            "The queue and receiver share an event ID"
        );
        let history = read_history().await?;
        let receipt = history
            .as_array()
            .and_then(|arr| arr.iter().find(|s| s["id"] == sub_id))
            .and_then(|s| s["deliveries"].as_array())
            .and_then(|ds| ds.iter().find(|d| d["id"] == row["id"]))
            .cloned()
            .ok_or_else(|| QaError::new("delivery receipt missing in history"))?;
        assert_eq!(
            receipt,
            json!({
                "id": row["id"],
                "event_id": event["id"],
                "event_type": event["type"],
                "occurred_at": event["occurred_at"],
                "state": row["state"],
                "attempts": row["attempts"],
            })
        );
        Ok(())
    }

    let res = async {
        {
            let mut ctx = DispatchCtx {
                http: &http,
                api_url: &api_url,
                key: &key,
                destination: &destination,
                resource_key,
                expected_types: &expected_types,
                receiver_events: &mut receiver_events,
                first_message: &mut first_message,
                expected_resource: &expected_resource,
            };
            assert_eq!(run_dispatch(&mut ctx, &receiver.url, None).await?, 1);
        }
        assert_eq!(receiver_events.len(), 1);
        let mut row =
            current_delivery(args.db.clone(), subscription_id.clone(), resource_id.clone()).await?;
        assert_eq!(row["state"], "pending");
        assert_eq!(row["attempts"], 1);
        assert!(row["lease_token"].is_null());
        check_history(
            &mut *args.read_history,
            &row,
            &receiver_events[0],
            &subscription_id,
        )
        .await?;

        {
            let mut ctx = DispatchCtx {
                http: &http,
                api_url: &api_url,
                key: &key,
                destination: &destination,
                resource_key,
                expected_types: &expected_types,
                receiver_events: &mut receiver_events,
                first_message: &mut first_message,
                expected_resource: &expected_resource,
            };
            assert_eq!(
                run_dispatch(&mut ctx, &receiver.url, None).await?,
                0,
                "Database backoff blocks premature HTTP delivery"
            );
        }
        let row_id = row["id"]
            .as_str()
            .ok_or_else(|| QaError::new("row.id missing"))?;
        args.db
            .sql(&format!(
                "update private.company_course_webhook_deliveries set available_at=now() where id={}",
                q(row_id)
            ))
            .await?;
        receiver.close().await;
        receiver = start_receiver(&inbox_path, &subscription_secret).await?;

        {
            let mut ctx = DispatchCtx {
                http: &http,
                api_url: &api_url,
                key: &key,
                destination: &destination,
                resource_key,
                expected_types: &expected_types,
                receiver_events: &mut receiver_events,
                first_message: &mut first_message,
                expected_resource: &expected_resource,
            };
            assert_eq!(run_dispatch(&mut ctx, &receiver.url, None).await?, 1);
        }
        assert_eq!(receiver_events.len(), 2);
        assert_eq!(receiver_events[0], receiver_events[1]);
        row = current_delivery(args.db.clone(), subscription_id.clone(), resource_id.clone()).await?;
        assert_eq!(row["state"], "delivered");
        assert_eq!(row["attempts"], 2);
        assert!(row["lease_token"].is_null());
        check_history(
            &mut *args.read_history,
            &row,
            &receiver_events[0],
            &subscription_id,
        )
        .await?;
        {
            let recorded = calls.lock().expect("calls mutex").clone();
            assert_eq!(
                &recorded[..4],
                &[
                    "/rest/v1/rpc/lease_company_course_webhook".to_owned(),
                    "/rest/v1/rpc/prepare_company_course_webhook".to_owned(),
                    "/rest/v1/rpc/finish_company_course_webhook".to_owned(),
                    "/rest/v1/rpc/lease_company_course_webhook".to_owned(),
                ]
            );
        }

        let accepted = receiver_events.len();
        let mut receipts: Vec<Value> = Vec::new();
        let mut receipt_ids: HashSet<String> = HashSet::new();
        for event in &receiver_events {
            let id = event["id"]
                .as_str()
                .ok_or_else(|| QaError::new("event.id missing"))?
                .to_owned();
            if receipt_ids.insert(id) {
                receipts.push(event.clone());
            }
        }
        assert_eq!(
            receipts.len(),
            accepted - 1,
            "Only the first acknowledgement is lost"
        );
        assert_eq!(FileInbox::read_events(&inbox_path)?, receipts);
        assert_eq!(
            args.db
                .sql(&format!(
                    "select count(*) from private.company_course_webhook_deliveries
          where subscription_id={} and state='delivered'",
                    q(&subscription_id)
                ))
                .await?,
            receipts.len().to_string()
        );

        (args.publish_next)().await?;
        {
            let mut ctx = DispatchCtx {
                http: &http,
                api_url: &api_url,
                key: &key,
                destination: &destination,
                resource_key,
                expected_types: &expected_types,
                receiver_events: &mut receiver_events,
                first_message: &mut first_message,
                expected_resource: &expected_resource,
            };
            assert_eq!(
                run_dispatch_with_hook(&mut ctx, &receiver.url, None, || (*args.revoke)()).await?,
                1
            );
        }
        assert_eq!(
            receiver_events.len(),
            accepted,
            "Revocation after leasing must stop network delivery"
        );
        assert_eq!(
            args.db
                .sql(&format!(
                    "select count(*) from private.company_course_webhook_deliveries
          where subscription_id={} and state='cancelled'",
                    q(&subscription_id)
                ))
                .await?,
            "1"
        );

        (args.publish_after_revocation)().await?;
        {
            let mut ctx = DispatchCtx {
                http: &http,
                api_url: &api_url,
                key: &key,
                destination: &destination,
                resource_key,
                expected_types: &expected_types,
                receiver_events: &mut receiver_events,
                first_message: &mut first_message,
                expected_resource: &expected_resource,
            };
            assert_eq!(
                run_dispatch(&mut ctx, &receiver.url, None).await?,
                0,
                "Revoked subscriptions cannot receive future events"
            );
        }
        let replacement_sub = (args.subscribe_replacement)().await?;
        let replacement = ReplacementOutcome {
            subscription: replacement_sub,
            resource: args.rotated_course.to_owned(),
        };
        let replacement_id = replacement.subscription["id"]
            .as_str()
            .ok_or_else(|| QaError::new("replacement.id missing"))?
            .to_owned();
        let replacement_secret = replacement.subscription["signing_secret"]
            .as_str()
            .ok_or_else(|| QaError::new("replacement.signing_secret missing"))?
            .to_owned();
        assert_ne!(replacement_id, subscription_id);
        // Do not include signing keys in assertion error output.
        assert!(replacement_secret != subscription_secret);

        let next_srv = start_receiver(&inbox_path, &replacement_secret).await?;
        assert_eq!(
            post_receiver(
                &http,
                &next_srv.url,
                first_message.as_ref().expect("first_message")
            )
            .await?,
            401
        );
        next_receiver = Some(next_srv);
        expected_resource = replacement.resource;
        (args.publish_rotated)().await?;
        {
            let mut ctx = DispatchCtx {
                http: &http,
                api_url: &api_url,
                key: &key,
                destination: &destination,
                resource_key,
                expected_types: &expected_types,
                receiver_events: &mut receiver_events,
                first_message: &mut first_message,
                expected_resource: &expected_resource,
            };
            assert_eq!(
                run_dispatch(
                    &mut ctx,
                    &receiver.url,
                    next_receiver.as_ref().map(|r| r.url.as_str()),
                )
                .await?,
                1
            );
        }
        assert_eq!(receiver_events.len(), accepted + 1);
        let newest = receiver_events
            .last()
            .cloned()
            .ok_or_else(|| QaError::new("newest event missing"))?;
        let newest_id = newest["id"]
            .as_str()
            .ok_or_else(|| QaError::new("newest.id missing"))?
            .to_owned();
        assert!(receipt_ids.insert(newest_id.clone()));
        receipts.push(newest.clone());
        assert_eq!(FileInbox::read_events(&inbox_path)?, receipts);

        let delivered = args
            .db
            .sql_json(&format!(
                "select to_jsonb(d) from private.company_course_webhook_deliveries d
          where subscription_id={} and event_id={}",
                q(&replacement_id),
                q(&newest_id)
            ))
            .await?;
        assert_eq!(delivered["state"], "delivered");
        assert_eq!(delivered["attempts"], 1);
        check_history(
            &mut *args.read_history,
            &delivered,
            &newest,
            &replacement_id,
        )
        .await?;

        Ok::<(String, String), QaError>((subscription_id, replacement_id))
    }
    .await;

    if let Some(mut next) = next_receiver {
        next.close().await;
    }
    receiver.close().await;
    backend.close().await;
    drop(dir);
    res
}

async fn run_academy_course_webhooks(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_course_webhooks", |db| async move {
        let edition = edition_owned.as_str();
        let admin = random_uuid();
        let manager = random_uuid();
        let participant = random_uuid();
        let company = random_uuid();
        let foreign = random_uuid();
        let course = random_uuid();
        let next = random_uuid();
        let after_revocation = random_uuid();
        let rotated_course = random_uuid();
        let outside = random_uuid();
        let template = random_uuid();

        let now = now_ms();
        let date = |days: f64| -> Result<String, QaError> {
            let offset_ms = (days * 86_400_000.0).round() as i64;
            format_utc_millis(now + offset_ms)
        };
        let terms = AcademyTerms {
            installation_id: random_uuid(),
            edition: edition.to_owned(),
            release_commit: "ca".repeat(20),
            issued_at: date(-4.0)?,
            starts_at: date(-3.0)?,
            expires_at: date(2.0)?,
            grace_until: date(4.0)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 10,
                storage_bytes: 4_000_000,
                api_requests_per_minute: 100,
            },
        };
        let keys = AcademyKeyPair::generate()?;
        let envelope_str = sign_academy_licence(&terms, &keys.signing_key)?;
        let expected = AcademyExpected::from(&terms);
        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope: envelope_str.clone(),
                public_key: keys.verifying_key,
                expected: expected.clone(),
                now_ms: Some(now),
                first_administrator: None,
                release_pdf_brand: None,
            },
        )
        .await?;
        configure_academy_course_access(
            &db,
            &AcademyCourseAccessOptions {
                envelope: envelope_str,
                public_key: keys.verifying_key,
                expected: expected.clone(),
                now_ms: Some(now),
                enabled: true,
                release_pdf_brand: None,
            },
        )
        .await?;

        db.sql(&format!(
            "
      insert into auth.users(id,email,email_confirmed_at) values
        ({admin},'webhook-admin@example.invalid',now()),
        ({manager},'webhook-manager@example.invalid',now()),
        ({participant},'webhook-participant@example.invalid',now());
      insert into public.user_roles(user_id,role) values
        ({admin},'admin'),({manager},'management'),({participant},'participant');
      insert into public.organisations(id,name) values ({company},'Example academy organisation'),({foreign},'Unrelated organisation');
      insert into public.course_templates(id,title) values ({template},'Fictional private course');
      insert into public.course_runs(id,template_id,organisation_id) values
        ({course},{template},{company}),({next},{template},{company}),
        ({after_revocation},{template},{company}),({rotated_course},{template},{company}),
        ({outside},{template},{foreign});",
            admin = q(&admin),
            manager = q(&manager),
            participant = q(&participant),
            company = q(&company),
            foreign = q(&foreign),
            template = q(&template),
            course = q(&course),
            next = q(&next),
            after_revocation = q(&after_revocation),
            rotated_course = q(&rotated_course),
            outside = q(&outside),
        ))
        .await?;

        let request = |name: &str, method: &str, profile: &str| {
            let headers = json!({ "content-profile": profile }).to_string();
            format!(
                "set local request.method={}; set local request.path={}; set local request.headers={}; select public.require_portal_access(); ",
                q(method),
                q(&format!("/rpc/{name}")),
                q(&headers),
            )
        };
        let rpc = |who: String, name: &'static str, args: String, method: &'static str| {
            let db = db.clone();
            let req = request(name, method, "public");
            async move { db.actor(&who, &format!("{req}select public.{name}({args})")).await }
        };
        let subscribe = |who: &str, organisation: &str, alias: &str| {
            let fut = rpc(
                who.to_owned(),
                "academy_subscribe_course_webhook",
                format!("{},{}", q(organisation), q(alias)),
                "POST",
            );
            async move { Ok::<Value, QaError>(serde_json::from_str(&fut.await?)?) }
        };
        let list = |who: &str, organisation: &str| {
            let fut = rpc(
                who.to_owned(),
                "company_course_webhook_list",
                q(organisation),
                "POST",
            );
            async move { Ok::<Value, QaError>(serde_json::from_str(&fut.await?)?) }
        };
        let revoke = |who: &str, organisation: &str, subscription: &str| {
            rpc(
                who.to_owned(),
                "academy_revoke_course_webhook",
                format!("{},{}", q(organisation), q(subscription)),
                "POST",
            )
        };
        let read_service = |name: &str, args: String, with_gate: bool| {
            let db = db.clone();
            let gate = if with_gate {
                request(name, "POST", "public")
            } else {
                String::new()
            };
            let stmt = format!(
                "begin; set local role service_role; {gate}select coalesce(public.{name}({args}),'null'); commit;"
            );
            async move { db.sql_json(&stmt).await }
        };
        let lease = |alias: &str, organisation: &str, with_gate: bool| {
            read_service(
                "lease_company_course_webhook",
                format!("array[{}]", q(&format!("{organisation}/{alias}"))),
                with_gate,
            )
        };
        let prepare = |receipt: &Value, with_gate: bool| {
            let id = receipt["id"].as_str().unwrap_or_default().to_owned();
            let token = receipt["token"].as_str().unwrap_or_default().to_owned();
            read_service(
                "prepare_company_course_webhook",
                format!("{},{}", q(&id), q(&token)),
                with_gate,
            )
        };
        let publish = |id: &str| {
            let db = db.clone();
            let stmt = format!("update public.course_runs set published=true where id={}", q(id));
            async move { db.sql(&stmt).await.map(|_| ()) }
        };

        for who in [&manager, &participant] {
            let err = subscribe(who, &company, "timing")
                .await
                .expect_err("non-admin cannot subscribe");
            assert!(err.matches("42501"), "{err}");
            let err = list(who, &company)
                .await
                .expect_err("non-admin cannot list webhooks");
            assert!(err.matches("42501"), "{err}");
        }
        let err = rpc(
            admin.clone(),
            "academy_subscribe_course_webhook",
            format!("{},'timing'", q(&company)),
            "GET",
        )
        .await
        .expect_err("GET rejected for subscribe");
        assert!(err.matches("42501"), "{err}");
        let err = rpc(
            admin.clone(),
            "lease_company_course_webhook",
            "array['unknown']".to_owned(),
            "POST",
        )
        .await
        .expect_err("admin cannot lease");
        assert!(err.matches("42501"), "{err}");

        let course_index_keys = |who: &str| {
            let fut = rpc(
                who.to_owned(),
                "company_integration_keys",
                q(&company),
                "POST",
            );
            async move { Ok::<Value, QaError>(serde_json::from_str(&fut.await?)?) }
        };
        let err = course_index_keys(&manager)
            .await
            .expect_err("manager cannot read integration keys");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(course_index_keys(&admin).await?, json!([]));
        let err = subscribe(&admin, &company, "https://example.invalid")
            .await
            .expect_err("invalid alias rejected");
        assert!(err.matches("22023"), "{err}");
        let err = subscribe(&admin, &random_uuid(), "unknown")
            .await
            .expect_err("unknown organisation rejected");
        assert!(err.matches("42501"), "{err}");

        // Concurrent duplicate aliases may expose a signing secret only once.
        let (sub_a, sub_b) = tokio::join!(
            subscribe(&admin, &company, "timing"),
            subscribe(&admin, &company, "timing"),
        );
        let (signing, dup_err) = match (sub_a, sub_b) {
            (Ok(s), Err(e)) | (Err(e), Ok(s)) => (s, e),
            _ => panic!("expected exactly one winner and one duplicate error"),
        };
        assert!(dup_err.matches("23505"), "{dup_err}");
        let secret_str = signing["signing_secret"]
            .as_str()
            .ok_or_else(|| QaError::new("signing_secret missing"))?;
        assert!(is_lower_hex(secret_str, 64), "signing_secret format");
        let signing_id = signing["id"]
            .as_str()
            .ok_or_else(|| QaError::new("signing.id missing"))?
            .to_owned();

        let err = subscribe(&admin, &company, "timing")
            .await
            .expect_err("duplicate timing alias rejected");
        assert!(err.matches("23505"), "{err}");
        assert_eq!(
            list(&admin, &company).await?.as_array().map(Vec::len),
            Some(1)
        );
        assert_eq!(course_index_keys(&admin).await?, json!([]));
        let list_json = list(&admin, &company).await?.to_string();
        assert!(
            !list_json.contains("secret") && !list_json.contains("credential"),
            "list output leaked secret/credential: {list_json}"
        );
        assert_eq!(list(&admin, &foreign).await?, json!([]));
        let err = revoke(&admin, &foreign, &signing_id)
            .await
            .expect_err("cross-org revoke denied");
        assert!(err.matches("42501"), "{err}");
        db.sql(&format!(
            "begin; update public.course_runs set published=true where id={}; rollback;",
            q(&course)
        ))
        .await?;
        assert!(lease("timing", &company, true).await?.is_null());
        publish(&outside).await?;
        assert!(lease("timing", &company, true).await?.is_null());
        assert!(lease("timing", &foreign, true).await?.is_null());
        publish(&course).await?;

        let dest = format!("{company}/timing");
        let (retired_id, active_id) = verify_webhook_delivery_http(WebhookVerifyArgs {
            db: db.clone(),
            destination: &dest,
            subscription: &signing,
            course: &course,
            enforce_portal_gate: true,
            publish_next: Box::new(|| Box::pin(publish(&next))),
            revoke: Box::new(|| {
                let fut = revoke(&admin, &company, &signing_id);
                Box::pin(async move { fut.await.map(|_| ()) })
            }),
            read_history: Box::new(|| Box::pin(list(&admin, &company))),
            publish_after_revocation: Box::new(|| Box::pin(publish(&after_revocation))),
            subscribe_replacement: Box::new(|| Box::pin(subscribe(&admin, &company, "timing"))),
            rotated_course: &rotated_course,
            publish_rotated: Box::new(|| Box::pin(publish(&rotated_course))),
        })
        .await?;

        let after_revoke = list(&admin, &company).await?;
        let after_revoke_arr = after_revoke
            .as_array()
            .ok_or_else(|| QaError::new("after_revoke must be array"))?;
        let old = after_revoke_arr
            .iter()
            .find(|s| s["id"] == retired_id)
            .ok_or_else(|| QaError::new("retired subscription missing"))?;
        assert_eq!(old["active"], false);
        let mut old_states: Vec<&str> = old["deliveries"]
            .as_array()
            .ok_or_else(|| QaError::new("old.deliveries missing"))?
            .iter()
            .filter_map(|d| d["state"].as_str())
            .collect();
        old_states.sort();
        assert_eq!(old_states, vec!["cancelled", "delivered"]);
        let active_sub = after_revoke_arr
            .iter()
            .find(|s| s["id"] == active_id)
            .ok_or_else(|| QaError::new("active subscription missing"))?;
        assert_eq!(active_sub["active"], true);

        revoke(&admin, &company, &active_id).await?;
        assert_eq!(
            db.sql("select count(*) from private.company_integration_keys where purpose='academy-webhook' and revoked_at is null")
                .await?,
            "0"
        );

        subscribe(&admin, &company, "licence-sync").await?;
        db.sql(&format!(
            "
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
        values(gen_random_uuid(),{},now()+interval '1 day',now()+interval '25 hours');",
            q(&course)
        ))
        .await?;
        let queued = lease("licence-sync", &company, true).await?;
        assert!(!queued.is_null());
        assert_eq!(
            prepare(&queued, true).await?["event"]["type"],
            "course.schedule_changed"
        );
        let err = db
            .sql(&format!(
                "begin; set local role service_role; {}commit;",
                request("prepare_company_course_webhook", "POST", "private")
            ))
            .await
            .expect_err("private profile rejected");
        assert!(err.matches("42501"), "{err}");
        let err = db
            .sql(&format!(
                "begin; set local role service_role; {}commit;",
                request("integration_course_index", "GET", "public")
            ))
            .await
            .expect_err("disallowed gate rejected");
        assert!(err.matches("42501"), "{err}");

        db.sql(&format!(
            "delete from public.user_roles where role='admin' and user_id={}",
            q(&admin)
        ))
        .await?;
        assert!(prepare(&queued, true).await?.is_null());
        let err = subscribe(&admin, &company, "denied")
            .await
            .expect_err("former admin cannot subscribe");
        assert!(err.matches("42501"), "{err}");
        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values ({},'admin')",
            q(&admin)
        ))
        .await?;

        let dormant = AcademyTerms {
            issued_at: date(-2.0)?,
            starts_at: date(-1.5)?,
            expires_at: date(-0.5)?,
            ..terms.clone()
        };
        db.sql(&format!(
            "select private.apply_verified_installation_licence({}::jsonb);",
            q(&serde_json::to_string(&dormant)?)
        ))
        .await?;
        let err = prepare(&queued, true)
            .await
            .expect_err("dormant licence blocks gated prepare");
        assert!(err.matches("42501"), "{err}");
        assert!(prepare(&queued, false).await?.is_null());
        let err = subscribe(&admin, &company, "grace-denied")
            .await
            .expect_err("grace licence blocks subscribe");
        assert!(err.matches("42501"), "{err}");

        let upgrade = AcademyTerms {
            issued_at: date(-1.0)?,
            starts_at: date(-0.75)?,
            release_commit: "bd".repeat(20),
            ..terms.clone()
        };
        db.sql(&format!(
            "select private.apply_verified_installation_licence({}::jsonb);",
            q(&serde_json::to_string(&upgrade)?)
        ))
        .await?;
        db.sql(&format!(
            "select private.configure_academy_course_access({},{},true)",
            q(&upgrade.installation_id),
            q(&upgrade.release_commit),
        ))
        .await?;
        assert!(prepare(&queued, true).await?.is_null());
        db.sql(&format!(
            "update private.company_course_webhook_deliveries set available_at=now()-interval '1 second' where id={}",
            q(queued["id"].as_str().unwrap_or_default())
        ))
        .await?;
        assert!(lease("licence-sync", &company, true).await?.is_null());
        db.sql(&format!(
            "
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
        values(gen_random_uuid(),{},now()+interval '2 days',now()+interval '49 hours');",
            q(&course)
        ))
        .await?;
        let new_lease = lease("licence-sync", &company, true).await?;
        assert_ne!(new_lease["id"], queued["id"]);
        assert_eq!(prepare(&new_lease, true).await?["event"]["course_id"], course);
        assert_eq!(
            db.sql(&format!(
                "select academy_release_commit from private.company_course_webhook_deliveries where id={}",
                q(new_lease["id"].as_str().unwrap_or_default())
            ))
            .await?,
            upgrade.release_commit
        );
        db.sql(&format!(
            "begin; set local role service_role; {}
      select public.finish_company_course_webhook({},{},'delivered'); commit;",
            request("finish_company_course_webhook", "POST", "public"),
            q(new_lease["id"].as_str().unwrap_or_default()),
            q(new_lease["token"].as_str().unwrap_or_default()),
        ))
        .await?;

        let material = random_uuid();
        let version = random_uuid();
        db.sql(&format!(
            "
      insert into public.documents(id,owner_id,uploaded_by,client_id,scope,kind,original_name,mime_type,size_bytes,status)
        values ({material},{admin},{admin},gen_random_uuid(),'personal','material','Fictional lesson.pdf','application/pdf',10,'clean');
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
        values ({version},{material},{admin},gen_random_uuid(),1,'fixture/lesson','Fictional lesson.pdf','application/pdf',10,'clean',repeat('a',64));
      insert into private.course_resources(run_id,version_id,audience,category,created_by)
        values ({course},{version},'staff','material',{admin});",
            material = q(&material),
            admin = q(&admin),
            version = q(&version),
            course = q(&course),
        ))
        .await?;
        assert!(lease("licence-sync", &company, true).await?.is_null());
        db.sql(&format!(
            "insert into private.course_resources(run_id,version_id,audience,category,created_by)
      values ({},{},'participants','material',{});",
            q(&course),
            q(&version),
            q(&admin)
        ))
        .await?;
        let shared = lease("licence-sync", &company, true).await?;
        assert_eq!(
            prepare(&shared, true).await?["event"]["type"],
            "course.material_published"
        );

        let text_exam = |action: &str, expected_rev: i64, payload: Value| {
            let fut = rpc(
                admin.clone(),
                "course_text_exam_action",
                [
                    q(&course),
                    q(action),
                    "null".to_owned(),
                    expected_rev.to_string(),
                    q(&payload.to_string()),
                ]
                .join(","),
                "POST",
            );
            async move {
                let raw = fut.await?;
                raw.trim()
                    .parse::<i64>()
                    .map_err(|e| QaError::new(format!("parse exam revision {raw:?}: {e}")))
            }
        };
        let exam_revision = text_exam(
            "save_exam",
            0,
            json!({
                "title": "Fictional Academy exam",
                "opens_at": date(1.0)?,
                "closes_at": date(1.05)?,
                "pass_percent": 60,
                "questions": [{ "prompt": "Describe the fictional lesson.", "max_points": 10 }],
            }),
        )
        .await?;
        assert_eq!(exam_revision, 1);
        assert!(lease("licence-sync", &company, true).await?.is_null());
        text_exam("publish", exam_revision, json!({})).await?;
        let exam_pending = lease("licence-sync", &company, true).await?;
        assert_eq!(
            prepare(&exam_pending, true).await?["event"]["type"],
            "course.exam_published"
        );

        let standard = AcademyTerms {
            issued_at: date(-0.5)?,
            starts_at: date(-0.25)?,
            expires_at: date(14.0)?,
            grace_until: date(16.0)?,
            modules: ["lms-standard".to_owned()],
            ..upgrade.clone()
        };
        let envelope_for = |licence: &AcademyTerms| sign_academy_licence(licence, &keys.signing_key);
        let upgrade_expected = AcademyExpected::from(&upgrade);
        let upgrade_env = envelope_for(&upgrade)?;
        let standard_env = envelope_for(&standard)?;
        renew_academy_installation_licence(
            &db,
            &upgrade_env,
            &standard_env,
            &keys.verifying_key,
            &upgrade_expected,
            Some(now),
        )
        .await?;
        assert!(prepare(&exam_pending, true).await?.is_null());
        assert_eq!(
            prepare(&shared, true).await?["event"]["type"],
            "course.material_published"
        );
        let downgraded_list = list(&admin, &company).await?;
        let downgraded_history = downgraded_list
            .as_array()
            .and_then(|arr| arr.iter().find(|s| s["destination"] == "licence-sync"))
            .ok_or_else(|| QaError::new("licence-sync subscription missing"))?;
        let exam_delivery = downgraded_history["deliveries"]
            .as_array()
            .and_then(|ds| ds.iter().find(|d| d["id"] == exam_pending["id"]))
            .ok_or_else(|| QaError::new("examPending delivery missing"))?;
        assert_eq!(exam_delivery["state"], "cancelled");

        let restored = AcademyTerms {
            issued_at: date(-0.125)?,
            starts_at: date(-0.0625)?,
            modules: ["lms".to_owned()],
            ..standard.clone()
        };
        let restored_env = envelope_for(&restored)?;
        renew_academy_installation_licence(
            &db,
            &standard_env,
            &restored_env,
            &keys.verifying_key,
            &upgrade_expected,
            Some(now),
        )
        .await?;
        assert!(prepare(&exam_pending, true).await?.is_null());
        assert!(lease("licence-sync", &company, true).await?.is_null());
        println!(
            "PASS {edition} signed HTTP receipt, attempt history, deduplication, rotation, organisation scope, revocation, and exact release binding"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_course_webhooks() {
    if !qa::require_portal_test_mode("db_academy_course_webhooks") {
        return;
    }
    for edition in ["customer-managed", "customer-self-hosted"] {
        run_academy_course_webhooks(edition)
            .await
            .unwrap_or_else(|e| panic!("db_academy_course_webhooks ({edition}) failed: {e}"));
    }
}
