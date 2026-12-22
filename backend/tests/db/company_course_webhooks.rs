//! Ported from `scripts/company-course-webhooks-db-tests.mjs`
//! and `scripts/testing/company-course-webhook-http.mjs`.
//! Exercises transactional course events and live delivery authorization in a disposable DB.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, post};
use hmac::{Hmac, KeyInit, Mac};
use luminovia_backend::hex::is_lower_hex;
use luminovia_backend::identifiers::is_uuid_lower;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

const WEBHOOK_BODY_LIMIT: usize = 65_536;
const MAX_BATCH: usize = 10;

type HmacSha256 = Hmac<Sha256>;

fn decode_hex_32(hex: &str) -> Option<[u8; 32]> {
    if !is_lower_hex(hex, 64) {
        return None;
    }
    let mut out = [0_u8; 32];
    let bytes = hex.as_bytes();
    for (i, slot) in out.iter_mut().enumerate() {
        let hi = hex_nibble(bytes[i * 2])?;
        let lo = hex_nibble(bytes[i * 2 + 1])?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

fn is_accounting_type(event_type: &str) -> bool {
    matches!(
        event_type,
        "invoice.registered"
            | "payment.recorded"
            | "payment.reversed"
            | "credit_note.applied"
            | "credit_note.reversed"
            | "refund.recorded"
            | "refund.reversed"
    )
}

fn verify_company_course_webhook(
    body: &[u8],
    headers: &HeaderMap,
    secret: &str,
    now: i64,
) -> Option<Value> {
    let timestamp = headers
        .get("x-luminovia-timestamp")
        .and_then(|v| v.to_str().ok())?;
    let signature = headers
        .get("x-luminovia-signature")
        .and_then(|v| v.to_str().ok())?;
    let event_id = headers
        .get("x-luminovia-event-id")
        .and_then(|v| v.to_str().ok())?;

    if body.is_empty() || body.len() > WEBHOOK_BODY_LIMIT {
        return None;
    }
    let secret_bytes = decode_hex_32(secret)?;
    if timestamp.is_empty()
        || timestamp.len() > 12
        || timestamp.starts_with('0')
        || !timestamp.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let ts_secs: i64 = timestamp.parse().ok()?;
    if (now - ts_secs * 1000).abs() > 300_000 {
        return None;
    }
    if !is_uuid_lower(event_id) {
        return None;
    }
    let sig_hex = signature.strip_prefix("v1=")?;
    let sig_bytes = decode_hex_32(sig_hex)?;

    let mut mac = HmacSha256::new_from_slice(&secret_bytes).ok()?;
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(body);
    let expected = mac.finalize().into_bytes();
    if expected.as_slice().ct_eq(&sig_bytes).unwrap_u8() != 1 {
        return None;
    }

    let text = std::str::from_utf8(body).ok()?;
    let event: Value = serde_json::from_str(text).ok()?;
    let obj = event.as_object()?;
    if obj.len() != 5 {
        return None;
    }
    if obj.get("id").and_then(Value::as_str) != Some(event_id) {
        return None;
    }
    if obj.get("version").and_then(Value::as_i64) != Some(1) {
        return None;
    }
    let event_type = obj.get("type").and_then(Value::as_str)?;
    let occurred_at = obj.get("occurred_at").and_then(Value::as_str)?;
    OffsetDateTime::parse(occurred_at, &Rfc3339).ok()?;
    let resource = if event_type.starts_with("course.") {
        obj.get("course_id").and_then(Value::as_str)
    } else if is_accounting_type(event_type) {
        obj.get("invoice_id").and_then(Value::as_str)
    } else {
        None
    }?;
    is_uuid_lower(resource).then_some(event)
}

#[derive(Clone, Serialize, Deserialize)]
struct PersistedInboxRow {
    id: String,
    event_json: String,
    received_at: String,
}

#[derive(Default, Serialize, Deserialize)]
struct InboxFile {
    rows: Vec<PersistedInboxRow>,
}

struct DurableInbox {
    path: PathBuf,
    rows: Vec<PersistedInboxRow>,
}

impl DurableInbox {
    fn open(path: &Path) -> Result<Self, QaError> {
        let rows = if path.exists() {
            let raw = fs::read_to_string(path)?;
            serde_json::from_str::<InboxFile>(&raw)?.rows
        } else {
            Vec::new()
        };
        Ok(Self {
            path: path.to_owned(),
            rows,
        })
    }

    fn accept(&mut self, event: &Value, received_at: &str) -> Result<bool, QaError> {
        let id = event["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing event id"))?;
        let event_type = event["type"]
            .as_str()
            .ok_or_else(|| QaError::new("missing event type"))?;
        let version = event["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing event version"))?;
        let occurred_at = event["occurred_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing occurred_at"))?;
        let mut envelope_map = serde_json::Map::new();
        envelope_map.insert("id".to_owned(), json!(id));
        envelope_map.insert("type".to_owned(), json!(event_type));
        envelope_map.insert("version".to_owned(), json!(version));
        envelope_map.insert("occurred_at".to_owned(), json!(occurred_at));
        if event_type.starts_with("course.") {
            envelope_map.insert("course_id".to_owned(), event["course_id"].clone());
        } else {
            envelope_map.insert("invoice_id".to_owned(), event["invoice_id"].clone());
        }
        let envelope_val = Value::Object(envelope_map);
        let envelope_str = serde_json::to_string(&envelope_val)?;

        if let Some(existing) = self.rows.iter().find(|r| r.id == id) {
            if existing.event_json == envelope_str {
                return Ok(true);
            }
            let mut retained: Value = serde_json::from_str(&existing.event_json)?;
            if retained["occurred_at"].as_str() != Some(occurred_at) {
                let t1 = retained["occurred_at"]
                    .as_str()
                    .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
                    .map(OffsetDateTime::unix_timestamp_nanos);
                let t2 = OffsetDateTime::parse(occurred_at, &Rfc3339)
                    .ok()
                    .map(OffsetDateTime::unix_timestamp_nanos);
                if t1.is_none() || t1 != t2 {
                    return Ok(false);
                }
            }
            retained["occurred_at"] = json!(occurred_at);
            return Ok(retained == envelope_val);
        }

        self.rows.push(PersistedInboxRow {
            id: id.to_owned(),
            event_json: envelope_str,
            received_at: received_at.to_owned(),
        });
        let raw = serde_json::to_string(&InboxFile {
            rows: self.rows.clone(),
        })?;
        fs::write(&self.path, raw)?;
        Ok(true)
    }
}

struct BridgeState {
    db: Arc<TestDatabase>,
    key: String,
    destination: String,
    calls: Mutex<Vec<String>>,
}

struct ReceiverState {
    secret: String,
    inbox: Mutex<DurableInbox>,
}

struct LoopbackServer {
    url: String,
    shutdown_tx: Option<oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl LoopbackServer {
    async fn close(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

async fn run_service_sql(db: &TestDatabase, statement: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "begin; set local role service_role; {statement}; commit;"
    ))
    .await
}

async fn handle_bridge_rpc(
    State(state): State<Arc<BridgeState>>,
    AxumPath(name): AxumPath<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    let apikey = headers.get("apikey").and_then(|v| v.to_str().ok());
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    if apikey != Some(state.key.as_str()) || auth != Some(&format!("Bearer {}", state.key)) {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let Ok(body) = serde_json::from_slice::<Value>(&bytes) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let route = format!("/rest/v1/rpc/{name}");
    {
        let mut calls = state.calls.lock().expect("calls mutex");
        calls.push(route.clone());
    }

    let result = match name.as_str() {
        "lease_company_course_webhook" => {
            if body != json!({ "p_destinations": [state.destination] }) {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
            let stmt = format!(
                "select coalesce(public.lease_company_course_webhook(array[{}]),'null')",
                q(&state.destination)
            );
            run_service_sql(&state.db, &stmt).await
        }
        "prepare_company_course_webhook" => {
            let Some(p_id) = body.get("p_id").and_then(Value::as_str) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            let Some(p_token) = body.get("p_token").and_then(Value::as_str) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            let stmt = format!(
                "select coalesce(public.prepare_company_course_webhook({},{}),'null')",
                q(p_id),
                q(p_token)
            );
            match run_service_sql(&state.db, &stmt).await {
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
                                decode_hex_32(secret),
                                serde_json::to_string(event),
                            ) else {
                                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                            };
                            let timestamp = (jiff::Timestamp::now().as_second()).to_string();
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
                    return (
                        StatusCode::OK,
                        [(header::CONTENT_TYPE, "application/json")],
                        out,
                    )
                        .into_response();
                }
                Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            }
        }
        "finish_company_course_webhook" => {
            let Some(p_id) = body.get("p_id").and_then(Value::as_str) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            let Some(p_token) = body.get("p_token").and_then(Value::as_str) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            let Some(p_result) = body.get("p_result").and_then(Value::as_str) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            let stmt = format!(
                "select public.finish_company_course_webhook({},{},{})",
                q(p_id),
                q(p_token),
                q(p_result)
            );
            return match run_service_sql(&state.db, &stmt).await {
                Ok(_) => StatusCode::NO_CONTENT.into_response(),
                Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            };
        }
        _ => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };

    match result {
        Ok(value) => (
            StatusCode::OK,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            )],
            value,
        )
            .into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn reply_with_status(status: StatusCode, extra: &[(&str, &str)]) -> Response {
    let mut map = HeaderMap::new();
    map.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    for &(k, v) in extra {
        if let (Ok(name), Ok(val)) = (
            header::HeaderName::from_bytes(k.as_bytes()),
            HeaderValue::from_str(v),
        ) {
            map.insert(name, val);
        }
    }
    (status, map).into_response()
}

async fn handle_receiver_event(
    State(state): State<Arc<ReceiverState>>,
    method: Method,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    if method != Method::POST {
        return reply_with_status(
            StatusCode::METHOD_NOT_ALLOWED,
            &[("allow", "POST"), ("connection", "close")],
        );
    }
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .map(|s| s.trim().to_ascii_lowercase());
    let encoding = headers
        .get(header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok());
    if content_type.as_deref() != Some("application/json")
        || encoding.is_some_and(|e| e != "identity")
    {
        return reply_with_status(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            &[("connection", "close")],
        );
    }
    if bytes.len() > WEBHOOK_BODY_LIMIT {
        return reply_with_status(StatusCode::PAYLOAD_TOO_LARGE, &[("connection", "close")]);
    }
    let now = now_ms();
    let Some(event) = verify_company_course_webhook(&bytes, &headers, &state.secret, now) else {
        return reply_with_status(StatusCode::UNAUTHORIZED, &[]);
    };
    let Ok(received_at) = format_utc_millis(now) else {
        return reply_with_status(StatusCode::SERVICE_UNAVAILABLE, &[]);
    };
    let accepted = {
        let mut inbox = state.inbox.lock().expect("inbox mutex");
        inbox.accept(&event, &received_at)
    };
    match accepted {
        Ok(true) => reply_with_status(StatusCode::NO_CONTENT, &[]),
        Ok(false) => reply_with_status(StatusCode::CONFLICT, &[]),
        Err(_) => reply_with_status(StatusCode::SERVICE_UNAVAILABLE, &[]),
    }
}

async fn handle_receiver_not_found() -> Response {
    reply_with_status(StatusCode::NOT_FOUND, &[("connection", "close")])
}

async fn start_bridge_server(state: Arc<BridgeState>) -> Result<LoopbackServer, QaError> {
    let app = Router::new()
        .route("/rest/v1/rpc/{name}", post(handle_bridge_rpc))
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr: SocketAddr = listener.local_addr()?;
    let (tx, rx) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = rx.await;
            })
            .await;
    });
    Ok(LoopbackServer {
        url: format!("http://127.0.0.1:{}", addr.port()),
        shutdown_tx: Some(tx),
        task: Some(task),
    })
}

async fn start_receiver_server(inbox_path: &Path, secret: &str) -> Result<LoopbackServer, QaError> {
    let inbox = DurableInbox::open(inbox_path)?;
    let state = Arc::new(ReceiverState {
        secret: secret.to_owned(),
        inbox: Mutex::new(inbox),
    });
    let app = Router::new()
        .route("/course-events", any(handle_receiver_event))
        .fallback(handle_receiver_not_found)
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr: SocketAddr = listener.local_addr()?;
    let (tx, rx) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = rx.await;
            })
            .await;
    });
    Ok(LoopbackServer {
        url: format!("http://127.0.0.1:{}", addr.port()),
        shutdown_tx: Some(tx),
        task: Some(task),
    })
}

async fn call_webhook_rpc(
    http: &reqwest::Client,
    api_url: &str,
    service_key: &str,
    name: &str,
    args: Value,
) -> Result<Value, QaError> {
    let resp = http
        .post(format!("{api_url}/rest/v1/rpc/{name}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header("apikey", service_key)
        .header(header::AUTHORIZATION, format!("Bearer {service_key}"))
        .json(&args)
        .send()
        .await?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(QaError::new(format!(
            "Webhook RPC {name} failed with HTTP {status}"
        )));
    }
    if status == 204 {
        return Ok(Value::Null);
    }
    Ok(resp.json().await?)
}

struct HttpDispatchEnv<'a> {
    http: &'a reqwest::Client,
    api_url: &'a str,
    key: &'a str,
    destination: &'a str,
    resource_key: &'a str,
    resource_id: &'a str,
    expected_types: &'a BTreeSet<&'static str>,
}

async fn dispatch_http_round<FRevoke, FutRevoke>(
    env: &HttpDispatchEnv<'_>,
    mut resolve_hook: Option<FRevoke>,
    receiver_url: &str,
    receiver_events: &mut Vec<Value>,
    first_body: &mut Option<String>,
) -> Result<usize, QaError>
where
    FRevoke: FnOnce() -> FutRevoke,
    FutRevoke: std::future::Future<Output = Result<String, QaError>>,
{
    let mut processed: usize = 0;
    while processed < MAX_BATCH {
        let lease = call_webhook_rpc(
            env.http,
            env.api_url,
            env.key,
            "lease_company_course_webhook",
            json!({ "p_destinations": [env.destination] }),
        )
        .await?;
        if lease.is_null() {
            break;
        }
        let lease_id = lease["id"]
            .as_str()
            .ok_or_else(|| QaError::new("lease missing id"))?;
        let lease_token = lease["token"]
            .as_str()
            .ok_or_else(|| QaError::new("lease missing token"))?;
        let lease_dest = lease["destination"]
            .as_str()
            .ok_or_else(|| QaError::new("lease missing destination"))?;

        let mut outcome = "cancelled";
        if lease_dest == env.destination {
            if let Some(revoke_fn) = resolve_hook.take() {
                revoke_fn().await?;
            }
            let prepared = call_webhook_rpc(
                env.http,
                env.api_url,
                env.key,
                "prepare_company_course_webhook",
                json!({ "p_id": lease_id, "p_token": lease_token }),
            )
            .await?;
            if !prepared.is_null() && prepared["destination"].as_str() == Some(lease_dest) {
                let body_str = prepared["body"]
                    .as_str()
                    .ok_or_else(|| QaError::new("prepared missing body"))?
                    .to_owned();
                let event_id = prepared["event_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("prepared missing event_id"))?;
                let timestamp = prepared["timestamp"]
                    .as_str()
                    .ok_or_else(|| QaError::new("prepared missing timestamp"))?;
                let signature = prepared["signature"]
                    .as_str()
                    .ok_or_else(|| QaError::new("prepared missing signature"))?;

                let event: Value = serde_json::from_str(&body_str)?;
                assert_eq!(event[env.resource_key], env.resource_id);
                assert_eq!(event["id"].as_str(), Some(event_id));
                let ev_type = event["type"]
                    .as_str()
                    .ok_or_else(|| QaError::new("event missing type"))?;
                assert!(
                    env.expected_types.contains(ev_type),
                    "Expected signed event type"
                );
                let mut keys: Vec<&str> = event
                    .as_object()
                    .expect("event object")
                    .keys()
                    .map(String::as_str)
                    .collect();
                keys.sort();
                let mut expected_keys =
                    vec![env.resource_key, "id", "occurred_at", "type", "version"];
                expected_keys.sort();
                assert_eq!(keys, expected_keys);

                if first_body.is_none() {
                    *first_body = Some(body_str.clone());
                }
                if receiver_events.len() == 1 {
                    assert_eq!(Some(body_str.as_str()), first_body.as_deref());
                }

                let post_resp = env
                    .http
                    .post(format!("{receiver_url}/course-events"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header("X-Luminovia-Event-Id", event_id)
                    .header("X-Luminovia-Timestamp", timestamp)
                    .header("X-Luminovia-Signature", signature)
                    .body(body_str)
                    .send()
                    .await?;
                assert_eq!(post_resp.status().as_u16(), 204);
                receiver_events.push(event);
                outcome = if receiver_events.len() == 1 {
                    "retry"
                } else {
                    "delivered"
                };
            }
        }
        call_webhook_rpc(
            env.http,
            env.api_url,
            env.key,
            "finish_company_course_webhook",
            json!({
                "p_id": lease_id,
                "p_token": lease_token,
                "p_result": outcome,
            }),
        )
        .await?;
        processed += 1;
    }
    Ok(processed)
}

async fn verify_webhook_delivery_http<FRevoke, FutRevoke, FPub, FutPub>(
    db: &Arc<TestDatabase>,
    destination: &str,
    subscription: &Value,
    course: &str,
    publish_next: FPub,
    revoke: FRevoke,
) -> Result<(), QaError>
where
    FPub: FnOnce() -> FutPub,
    FutPub: std::future::Future<Output = Result<String, QaError>>,
    FRevoke: FnOnce() -> FutRevoke,
    FutRevoke: std::future::Future<Output = Result<String, QaError>>,
{
    let resource_key = "course_id";
    let resource_id = course;
    let key = format!(
        "{}{}",
        random_uuid().replace('-', ""),
        &random_uuid().replace('-', "")[..16]
    );
    let bridge_state = Arc::new(BridgeState {
        db: Arc::clone(db),
        key: key.clone(),
        destination: destination.to_owned(),
        calls: Mutex::new(Vec::new()),
    });
    let mut backend = start_bridge_server(Arc::clone(&bridge_state)).await?;
    let temp_dir = tempfile::tempdir()?;
    let inbox_path = temp_dir.path().join("events.json");
    let secret = subscription["signing_secret"]
        .as_str()
        .ok_or_else(|| QaError::new("missing signing_secret"))?
        .to_owned();
    let sub_id = subscription["id"]
        .as_str()
        .ok_or_else(|| QaError::new("missing subscription id"))?
        .to_owned();

    let mut receiver = start_receiver_server(&inbox_path, &secret).await?;

    let http = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()?;

    let mut receiver_events: Vec<Value> = Vec::new();
    let mut first_body: Option<String> = None;
    let expected_types: BTreeSet<&'static str> = ["course.published"].into_iter().collect();
    let env = HttpDispatchEnv {
        http: &http,
        api_url: &backend.url,
        key: &key,
        destination,
        resource_key,
        resource_id,
        expected_types: &expected_types,
    };

    let current_delivery = || async {
        db.sql_json(&format!(
            "select to_jsonb(d) from private.company_course_webhook_deliveries d\n         where subscription_id={} and {resource_key}={} and event_type='course.published'",
            q(&sub_id),
            q(resource_id),
        ))
        .await
    };

    let res = async {
        assert_eq!(
            dispatch_http_round(
                &env,
                None::<FRevoke>,
                &receiver.url,
                &mut receiver_events,
                &mut first_body,
            )
            .await?,
            1
        );
        assert_eq!(receiver_events.len(), 1);
        let mut row = current_delivery().await?;
        assert_eq!(row["state"], "pending");
        assert_eq!(row["attempts"], 1);
        assert_eq!(row["lease_token"], Value::Null);
        assert_eq!(
            row["event_id"], receiver_events[0]["id"],
            "The queue and receiver share an event ID"
        );
        assert_eq!(
            dispatch_http_round(
                &env,
                None::<FRevoke>,
                &receiver.url,
                &mut receiver_events,
                &mut first_body,
            )
            .await?,
            0,
            "Database backoff blocks premature HTTP delivery"
        );
        let row_id = row["id"]
            .as_str()
            .ok_or_else(|| QaError::new("row missing id"))?;
        db.sql(&format!(
            "update private.company_course_webhook_deliveries set available_at=now() where id={}",
            q(row_id)
        ))
        .await?;
        receiver.close().await;
        receiver = start_receiver_server(&inbox_path, &secret).await?;
        assert_eq!(
            dispatch_http_round(
                &env,
                None::<FRevoke>,
                &receiver.url,
                &mut receiver_events,
                &mut first_body,
            )
            .await?,
            1
        );
        assert_eq!(receiver_events.len(), 2);
        assert_eq!(receiver_events[0], receiver_events[1]);
        row = current_delivery().await?;
        assert_eq!(row["state"], "delivered");
        assert_eq!(row["attempts"], 2);
        assert_eq!(row["lease_token"], Value::Null);
        assert_eq!(
            row["event_id"], receiver_events[0]["id"],
            "The queue and receiver share an event ID"
        );
        let recorded_calls = {
            let calls = bridge_state.calls.lock().expect("calls mutex");
            calls[..4].to_vec()
        };
        assert_eq!(
            recorded_calls,
            vec![
                "/rest/v1/rpc/lease_company_course_webhook",
                "/rest/v1/rpc/prepare_company_course_webhook",
                "/rest/v1/rpc/finish_company_course_webhook",
                "/rest/v1/rpc/lease_company_course_webhook",
            ]
        );

        let accepted = receiver_events.len();
        let mut receipts: BTreeMap<String, Value> = BTreeMap::new();
        for ev in &receiver_events {
            let id = ev["id"].as_str().unwrap_or_default().to_owned();
            receipts.insert(id, ev.clone());
        }
        assert_eq!(
            receipts.len(),
            accepted - 1,
            "Only the first acknowledgement is lost"
        );

        let inbox = DurableInbox::open(&inbox_path)?;
        let persisted: Vec<Value> = inbox
            .rows
            .iter()
            .map(|r| serde_json::from_str(&r.event_json))
            .collect::<Result<Vec<_>, _>>()?;
        let expected_receipts: Vec<Value> = receipts.values().cloned().collect();
        assert_eq!(persisted, expected_receipts);

        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.company_course_webhook_deliveries\n          where subscription_id={} and state='delivered'",
                q(&sub_id)
            ))
            .await?,
            receipts.len().to_string()
        );

        publish_next().await?;
        assert_eq!(
            dispatch_http_round(
                &env,
                Some(revoke),
                &receiver.url,
                &mut receiver_events,
                &mut first_body,
            )
            .await?,
            1
        );
        assert_eq!(
            receiver_events.len(),
            accepted,
            "Revocation after leasing must stop network delivery"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.company_course_webhook_deliveries\n          where subscription_id={} and state='cancelled'",
                q(&sub_id)
            ))
            .await?,
            "1"
        );
        Ok::<(), QaError>(())
    }
    .await;

    receiver.close().await;
    backend.close().await;
    res
}

#[tokio::test]
async fn db_company_course_webhooks() {
    if !qa::require_portal_test_mode("db_company_course_webhooks") {
        return;
    }

    with_default_test_database("company_course_webhooks", |db| async move {
        let admin = random_uuid();
        let staff = random_uuid();
        let company = random_uuid();
        let other = random_uuid();
        let course = random_uuid();
        let foreign_course = random_uuid();
        let template = random_uuid();
        let session = random_uuid();

        db.sql(&format!(
            "\n    insert into auth.users(id,email,email_confirmed_at) values\n      ({},'webhooks-admin@example.invalid',now()),({},'webhooks-staff@example.invalid',now());\n    insert into public.user_roles(user_id,role) values ({},'admin'),({},'management');\n    insert into public.organisations(id,name) values ({},'Fictional company'),({},'Other fictional company');\n    insert into public.course_templates(id,title) values ({},'Private title');\n    insert into public.course_runs(id,template_id,organisation_id) values\n      ({},{},{}),({},{},{});\n  ",
            q(&admin),
            q(&staff),
            q(&admin),
            q(&staff),
            q(&company),
            q(&other),
            q(&template),
            q(&course),
            q(&template),
            q(&company),
            q(&foreign_course),
            q(&template),
            q(&other),
        ))
        .await?;

        let issue = |organisation: &str, existing: Option<&Value>| {
            let db = db.clone();
            let who = admin.clone();
            let key_args = match existing {
                Some(k) => format!(
                    "{},{}",
                    q(k["id"].as_str().unwrap_or_default()),
                    k["version"].as_i64().unwrap_or(0)
                ),
                None => "null,null".to_owned(),
            };
            let stmt = format!(
                "select public.issue_company_integration_key({},'Schedule sync',now()+interval '7 days',\n      {key_args})",
                q(organisation)
            );
            async move { db.actor(&who, &stmt).await }
        };

        let key: Value = serde_json::from_str(&issue(&company, None).await?)?;
        let key_id = key["id"]
            .as_str()
            .ok_or_else(|| QaError::new("key missing id"))?
            .to_owned();

        let subscribe = |organisation: &str, who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "select public.company_course_webhook_subscribe({},{},'schedule-sync')",
                q(organisation),
                q(&key_id)
            );
            async move { db.actor(&who, &stmt).await }
        };

        let subscription_list = || async {
            db.actor_json(
                &admin,
                &format!("select public.company_course_webhook_list({})", q(&company)),
            )
            .await
        };

        let service = |statement: &str| {
            let db = db.clone();
            let stmt = statement.to_owned();
            async move { run_service_sql(&db, &stmt).await }
        };

        let lease = |organisation: &str, alias: &str| {
            let db = db.clone();
            let dest = format!("{organisation}/{alias}");
            async move {
                let raw = run_service_sql(
                    &db,
                    &format!(
                        "select coalesce(public.lease_company_course_webhook(array[{}]), 'null')",
                        q(&dest)
                    ),
                )
                .await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        let prepare = |row: &Value, zone: &str| {
            let db = db.clone();
            let id = row["id"].as_str().unwrap_or_default().to_owned();
            let token = row["token"].as_str().unwrap_or_default().to_owned();
            let zone = zone.to_owned();
            async move {
                let raw = run_service_sql(
                    &db,
                    &format!(
                        "set local timezone to {};\n        select coalesce(public.prepare_company_course_webhook({},{}),'null')",
                        q(&zone),
                        q(&id),
                        q(&token)
                    ),
                )
                .await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        let finish = |row: &Value, status: &str| {
            let db = db.clone();
            let id = row["id"].as_str().unwrap_or_default().to_owned();
            let token = row["token"].as_str().unwrap_or_default().to_owned();
            let status = status.to_owned();
            async move {
                run_service_sql(
                    &db,
                    &format!(
                        "select public.finish_company_course_webhook({},{},{})",
                        q(&id),
                        q(&token),
                        q(&status)
                    ),
                )
                .await
            }
        };

        let err = subscribe(&company, &staff)
            .await
            .expect_err("staff subscribe should fail");
        assert!(err.matches("42501"), "{err}");
        let err = subscribe(&other, &admin)
            .await
            .expect_err("foreign org subscribe should fail");
        assert!(err.matches("42501"), "{err}");
        let err = db
            .actor(&admin, "select public.lease_company_course_webhook(array['x'])")
            .await
            .expect_err("admin lease should fail");
        assert!(err.matches("42501"), "{err}");
        let err = service("select signing_secret from private.company_course_webhooks")
            .await
            .expect_err("service direct signing_secret select should fail");
        assert!(err.matches("42501"), "{err}");

        let subscription: Value = serde_json::from_str(&subscribe(&company, &admin).await?)?;
        let signing_secret = subscription["signing_secret"]
            .as_str()
            .expect("signing_secret string");
        assert!(
            is_lower_hex(signing_secret, 64),
            "expected 64 lower-hex signing_secret"
        );
        assert!(!subscription_list().await?.to_string().contains("signing_secret"));
        let err = subscribe(&company, &admin)
            .await
            .expect_err("duplicate subscribe should fail 23505");
        assert!(err.matches("23505"), "{err}");

        db.sql(&format!(
            "begin; update public.course_runs set published=true where id={}; rollback",
            q(&course)
        ))
        .await?;
        db.sql(&format!(
            "update public.course_runs set published=true where id={}",
            q(&foreign_course)
        ))
        .await?;
        assert_eq!(lease(&company, "schedule-sync").await?, Value::Null);
        db.sql(&format!(
            "update public.course_runs set published=true where id={}",
            q(&course)
        ))
        .await?;
        assert_eq!(lease(&other, "schedule-sync").await?, Value::Null);

        let first = lease(&company, "schedule-sync").await?;
        assert_eq!(first["destination"], format!("{company}/schedule-sync"));
        assert_eq!(lease(&company, "schedule-sync").await?, Value::Null);

        let prepared = prepare(&first, "UTC").await?;
        assert_eq!(prepared["signing_secret"], subscription["signing_secret"]);
        assert_eq!(prepared["event"]["course_id"], course);
        assert_eq!(prepared["event"]["type"], "course.published");
        let mut keys: Vec<&str> = prepared["event"]
            .as_object()
            .expect("prepared event object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort();
        assert_eq!(keys, vec!["course_id", "id", "occurred_at", "type", "version"]);
        assert_eq!(
            prepare(&first, "Europe/Berlin").await?["event"],
            prepared["event"]
        );

        finish(&first, "retry").await?;
        assert_eq!(lease(&company, "schedule-sync").await?, Value::Null);
        db.sql(&format!(
            "update private.company_course_webhook_deliveries set available_at=now() where id={}",
            q(first["id"].as_str().unwrap_or_default())
        ))
        .await?;
        let retry = lease(&company, "schedule-sync").await?;
        assert_ne!(retry["token"], first["token"]);
        assert_eq!(prepare(&retry, "UTC").await?["event"], prepared["event"]);
        finish(&first, "failed").await?;
        assert!(!prepare(&retry, "UTC").await?.is_null());
        finish(&retry, "delivered").await?;
        assert_eq!(
            subscription_list().await?[0]["deliveries"][0]["state"],
            "delivered"
        );

        db.sql(&format!(
            "insert into public.course_sessions(id,course_run_id,starts_at,ends_at)\n    values({},{},now()+interval '1 day',now()+interval '25 hours')",
            q(&session),
            q(&course)
        ))
        .await?;
        let schedule = lease(&company, "schedule-sync").await?;
        assert_eq!(
            prepare(&schedule, "UTC").await?["event"]["type"],
            "course.schedule_changed"
        );
        db.sql(&format!(
            "update public.course_runs set published=false where id={}",
            q(&course)
        ))
        .await?;
        assert_eq!(prepare(&schedule, "UTC").await?, Value::Null);

        db.sql(&format!(
            "update public.course_runs set published=true where id={}",
            q(&course)
        ))
        .await?;
        let before_rotation = lease(&company, "schedule-sync").await?;
        issue(&company, Some(&key)).await?;
        assert_eq!(prepare(&before_rotation, "UTC").await?, Value::Null);
        assert_eq!(subscription_list().await?[0]["active"], false);

        let replacement_key: Value = serde_json::from_str(&issue(&company, None).await?)?;
        let replacement: Value = serde_json::from_str(
            &db.actor(
                &admin,
                &format!(
                    "select public.company_course_webhook_subscribe({},{},'schedule-sync')",
                    q(&company),
                    q(replacement_key["id"].as_str().unwrap_or_default())
                ),
            )
            .await?,
        )?;
        assert_ne!(replacement["signing_secret"], subscription["signing_secret"]);
        db.sql(&format!(
            "update public.course_sessions set ends_at=ends_at+interval '1 hour' where id={}",
            q(&session)
        ))
        .await?;
        let before_revoke = lease(&company, "schedule-sync").await?;
        db.actor(
            &admin,
            &format!(
                "select public.company_course_webhook_revoke({},{})",
                q(&company),
                q(replacement["id"].as_str().unwrap_or_default())
            ),
        )
        .await?;
        assert_eq!(prepare(&before_revoke, "UTC").await?, Value::Null);
        assert_eq!(lease(&company, "schedule-sync").await?, Value::Null);
        assert_eq!(
            db.sql("select count(*) from public.audit_events where action like 'integration.webhook_%'")
                .await?,
            "3"
        );

        let learner = random_uuid();
        let document = random_uuid();
        let clean_version = random_uuid();
        let second_document = random_uuid();
        let second_version = random_uuid();
        let premium_key: Value = serde_json::from_str(&issue(&company, None).await?)?;
        let premium_key_id = premium_key["id"].as_str().unwrap_or_default().to_owned();

        let subscribe_premium = || async {
            db.actor(
                &admin,
                &format!(
                    "select public.company_course_webhook_subscribe({},{},'premium-sync',true)",
                    q(&company),
                    q(&premium_key_id)
                ),
            )
            .await
        };
        let lease_premium = || lease(&company, "premium-sync");

        let err = subscribe_premium()
            .await
            .expect_err("premium webhook subscribe before entitlement must fail");
        assert!(err.matches("42501"), "{err}");

        db.sql(&format!(
            "insert into private.company_premium_settings(organisation_id,enabled,version)\n    values({},true,1) on conflict(organisation_id) do update set enabled=true,version=1",
            q(&company)
        ))
        .await?;
        subscribe_premium().await?;
        db.actor(
            &admin,
            &format!(
                "select public.company_course_webhook_subscribe({},{},'ordinary-sync')",
                q(&company),
                q(&premium_key_id)
            ),
        )
        .await?;
        db.sql(&format!(
            "\n    insert into auth.users(id,email,email_confirmed_at) values ({},'learner@example.invalid',now());\n    insert into public.course_enrolments(course_run_id,user_id,enrolled_by) values\n      ({},{},{});\n  ",
            q(&learner),
            q(&course),
            q(&learner),
            q(&admin)
        ))
        .await?;

        assert_eq!(lease(&company, "ordinary-sync").await?, Value::Null);
        let enrolment = lease_premium().await?;
        assert_eq!(
            prepare(&enrolment, "UTC").await?["event"]["type"],
            "course.enrolment_changed"
        );

        let configure_premium = |field: &str, enabled: bool, version: i64| {
            let db = db.clone();
            let stmt = format!(
                "select public.set_company_lms_activation({},{},{enabled},{version})",
                q(&company),
                q(field)
            );
            let who = admin.clone();
            async move { db.actor_json(&who, &stmt).await }
        };
        let delegated = configure_premium("delegation", true, 1).await?;
        assert_eq!(delegated["delegated"], true);
        assert_eq!(delegated["active"], true);
        assert_eq!(
            prepare(&enrolment, "UTC").await?["event"]["type"],
            "course.enrolment_changed"
        );

        let set_platform_lms = |enabled: bool, version: i64| {
            let db = db.clone();
            let who = admin.clone();
            let stmt = format!("select public.set_platform_lms_enabled({enabled},{version})");
            async move { db.actor_json(&who, &stmt).await }
        };
        let platform_off = set_platform_lms(false, 0).await?;
        assert_eq!(platform_off["enabled"], false);
        assert_eq!(prepare(&enrolment, "UTC").await?, Value::Null);
        let platform_on =
            set_platform_lms(true, platform_off["version"].as_i64().unwrap_or(0)).await?;
        assert_eq!(platform_on["enabled"], true);
        assert_eq!(
            prepare(&enrolment, "UTC").await?["event"]["type"],
            "course.enrolment_changed"
        );

        let paused =
            configure_premium("activation", false, delegated["version"].as_i64().unwrap_or(0))
                .await?;
        assert_eq!(paused["active"], false);
        assert_eq!(prepare(&enrolment, "UTC").await?, Value::Null);

        let enrolment_events_count = || async {
            db.sql(&format!(
                "select count(*) from private.company_course_webhook_deliveries\n      where course_id={} and event_type='course.enrolment_changed'",
                q(&course)
            ))
            .await
        };
        assert_eq!(enrolment_events_count().await?, "1");
        db.sql(&format!(
            "update public.course_enrolments set status='removed'\n    where course_run_id={} and user_id={}",
            q(&course),
            q(&learner)
        ))
        .await?;
        assert_eq!(enrolment_events_count().await?, "1");

        let enabled =
            configure_premium("activation", true, paused["version"].as_i64().unwrap_or(0)).await?;
        assert_eq!(prepare(&enrolment, "UTC").await?, Value::Null);
        db.sql(&format!(
            "update public.course_enrolments set status='enrolled'\n    where course_run_id={} and user_id={}",
            q(&course),
            q(&learner)
        ))
        .await?;
        let after_reactivation = lease_premium().await?;
        assert_eq!(
            prepare(&after_reactivation, "UTC").await?["event"]["type"],
            "course.enrolment_changed"
        );

        let enabled_ver = enabled["version"].as_i64().unwrap_or(0);
        db.actor(
            &admin,
            &format!(
                "select public.set_company_premium({},false,{enabled_ver},{})",
                q(&company),
                q(&random_uuid())
            ),
        )
        .await?;
        db.actor(
            &admin,
            &format!(
                "select public.set_company_premium({},true,{},{})",
                q(&company),
                enabled_ver + 1,
                q(&random_uuid())
            ),
        )
        .await?;
        assert_eq!(prepare(&after_reactivation, "UTC").await?, Value::Null);

        db.sql(&format!(
            "\n    insert into public.documents(id,owner_id,uploaded_by,client_id,scope,kind,original_name,mime_type,size_bytes,status)\n      values ({doc},{adm},{adm},gen_random_uuid(),'personal','material','Fictional.pdf','application/pdf',10,'clean'),\n        ({doc2},{adm},{adm},gen_random_uuid(),'personal','material','Fictional 2.pdf','application/pdf',10,'quarantined');\n    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)\n      values ({v1},{doc},{adm},gen_random_uuid(),1,'fixture/published','Fictional.pdf','application/pdf',10,'clean',repeat('a',64)),\n        ({v2},{doc2},{adm},gen_random_uuid(),1,'fixture/pending','Fictional 2.pdf','application/pdf',10,'quarantined',null);\n    insert into private.course_exam_documents(run_id,version_id,audience,created_by)\n      values ({c},{v1},'students',{adm});\n  ",
            doc = q(&document),
            doc2 = q(&second_document),
            adm = q(&admin),
            v1 = q(&clean_version),
            v2 = q(&second_version),
            c = q(&course),
        ))
        .await?;
        assert_eq!(lease_premium().await?, Value::Null);
        db.sql(&format!(
            "insert into private.course_exam_settings(run_id,required) values({},true)",
            q(&course)
        ))
        .await?;
        let exam = lease_premium().await?;
        assert_eq!(
            prepare(&exam, "UTC").await?["event"]["type"],
            "course.exam_published"
        );
        finish(&exam, "delivered").await?;

        db.sql(&format!(
            "insert into private.course_resources(run_id,version_id,audience,category,created_by)\n    values ({c},{v1},'staff','material',{adm}),\n      ({c},{v2},'all','material',{adm})",
            c = q(&course),
            v1 = q(&clean_version),
            v2 = q(&second_version),
            adm = q(&admin),
        ))
        .await?;
        assert_eq!(lease_premium().await?, Value::Null);
        db.sql(&format!(
            "insert into private.course_resources(run_id,version_id,audience,category,created_by)\n    values ({},{},'all','material',{})",
            q(&course),
            q(&clean_version),
            q(&admin)
        ))
        .await?;
        let material = lease_premium().await?;
        assert_eq!(
            prepare(&material, "UTC").await?["event"]["type"],
            "course.material_published"
        );
        finish(&material, "delivered").await?;

        db.sql(&format!(
            "begin;\n    insert into private.course_attendance(session_id,user_id,state) values({s},{l},'attended');\n    update private.course_attendance set minutes=45 where session_id={s} and user_id={l};\n    commit",
            s = q(&session),
            l = q(&learner),
        ))
        .await?;
        let attendance = lease_premium().await?;
        assert_eq!(
            prepare(&attendance, "UTC").await?["event"]["type"],
            "course.attendance_changed"
        );
        assert_eq!(lease_premium().await?, Value::Null);
        finish(&attendance, "delivered").await?;
        println!(
            "PASS Premium opt-in, entitlement epochs, scanned-only publication and bulk change coalescing"
        );

        let text_exam = |action: &str, expected: i64, payload: Value| {
            let db = db.clone();
            let who = admin.clone();
            let stmt = format!(
                "select public.course_text_exam_action({},{},null,{expected},{})",
                q(&course),
                q(action),
                q(&payload.to_string())
            );
            async move {
                let raw = db.actor(&who, &stmt).await?;
                raw.trim()
                    .parse::<i64>()
                    .map_err(|_| QaError::new(format!("Expected integer exam revision, got {raw}")))
            }
        };
        let opens = now_ms() + 2 * 86_400_000;
        let text_revision = text_exam(
            "save_exam",
            0,
            json!({
                "title": "Fictional written exam",
                "opens_at": format_utc_millis(opens)?,
                "closes_at": format_utc_millis(opens + 60 * 60_000)?,
                "pass_percent": 60,
                "questions": [{ "prompt": "Describe the fictional lesson.", "max_points": 10 }],
            }),
        )
        .await?;
        assert_eq!(text_revision, 1);
        assert_eq!(lease_premium().await?, Value::Null);
        assert_eq!(text_exam("publish", text_revision, json!({})).await?, text_revision);
        assert_eq!(text_exam("publish", text_revision, json!({})).await?, text_revision);
        let text_publication = lease_premium().await?;
        let text_prepared = prepare(&text_publication, "UTC").await?;
        assert_eq!(text_prepared["event"]["type"], "course.exam_published");
        assert_eq!(text_prepared["event"]["course_id"], course);
        assert_eq!(lease_premium().await?, Value::Null);
        assert_eq!(lease(&company, "ordinary-sync").await?, Value::Null);
        finish(&text_publication, "delivered").await?;

        let external_key: Value = serde_json::from_str(&issue(&other, None).await?)?;
        db.actor(
            &admin,
            &format!(
                "select public.company_course_webhook_subscribe({},{},'other-sync')",
                q(&other),
                q(external_key["id"].as_str().unwrap_or_default())
            ),
        )
        .await?;
        let rename = |title: &str| {
            format!(
                "select public.save_course_template({},{})",
                q(&template),
                q(&json!({ "title": title }).to_string())
            )
        };
        db.actor(
            &admin,
            &format!(
                "{}; {};",
                rename("Intermediate title"),
                rename("Final fictional title")
            ),
        )
        .await?;
        db.actor(&admin, &rename("Final fictional title")).await?;
        let (own_title, other_title) = tokio::join!(
            lease(&company, "ordinary-sync"),
            lease(&other, "other-sync"),
        );
        let own_title = own_title?;
        let other_title = other_title?;
        let own_prepared = prepare(&own_title, "UTC").await?;
        assert_eq!(own_prepared["event"]["type"], "course.updated");
        assert_eq!(own_prepared["event"]["course_id"], course);
        assert_eq!(
            prepare(&other_title, "UTC").await?["event"]["course_id"],
            foreign_course
        );
        assert_eq!(lease(&company, "ordinary-sync").await?, Value::Null);
        assert_eq!(lease(&other, "other-sync").await?, Value::Null);
        finish(&own_title, "delivered").await?;
        finish(&other_title, "delivered").await?;
        assert_eq!(
            db.sql(&format!(
                "select title from public.course_templates where id={}",
                q(&template)
            ))
            .await?,
            "Final fictional title"
        );

        let stale: Value = serde_json::from_str(
            &db.actor(
                &admin,
                &format!(
                    "select public.company_course_webhook_subscribe({},{},'stale-sync')",
                    q(&company),
                    q(&premium_key_id)
                ),
            )
            .await?,
        )?;
        db.sql(&format!(
            "update public.course_runs set time_zone='UTC' where id={}",
            q(&course)
        ))
        .await?;
        let old_delivery = lease(&company, "stale-sync").await?;
        finish(&old_delivery, "delivered").await?;
        let old_delivery_id = old_delivery["id"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        db.sql(&format!(
            "update private.company_course_webhook_deliveries\n    set occurred_at=statement_timestamp()-interval '31 days' where id={}",
            q(&old_delivery_id)
        ))
        .await?;

        let list_after_age = subscription_list().await?;
        let stale_entry = list_after_age
            .as_array()
            .expect("subscription list array")
            .iter()
            .find(|item| item["id"] == stale["id"])
            .expect("stale subscription present");
        assert_eq!(stale_entry["deliveries"], json!([]));

        let err = db
            .actor(
                &admin,
                "select private.prune_company_course_webhook_deliveries()",
            )
            .await
            .expect_err("admin prune should fail");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(
            db.sql("select private.prune_company_course_webhook_deliveries()")
                .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.company_course_webhook_deliveries where id={}",
                q(&old_delivery_id)
            ))
            .await?,
            "0"
        );
        let text_pub_id = text_publication["id"].clone();
        assert!(
            subscription_list()
                .await?
                .as_array()
                .expect("subscription list")
                .iter()
                .any(|sub| {
                    sub["deliveries"]
                        .as_array()
                        .is_some_and(|ds| ds.iter().any(|d| d["id"] == text_pub_id))
                })
        );
        println!(
            "PASS text exams and current catalogues enqueue scoped events, and retained history expires without the worker"
        );

        let http_course = random_uuid();
        let revoked_course = random_uuid();
        let http_key: Value = serde_json::from_str(&issue(&company, None).await?)?;
        let http_subscription: Value = serde_json::from_str(
            &db.actor(
                &admin,
                &format!(
                    "select public.company_course_webhook_subscribe({},{},'signed-http')",
                    q(&company),
                    q(http_key["id"].as_str().unwrap_or_default())
                ),
            )
            .await?,
        )?;
        let publish = |id: &str| {
            let db = db.clone();
            let stmt = format!(
                "\n    insert into public.course_runs(id,template_id,organisation_id,published)\n    values ({},{},{},true)\n  ",
                q(id),
                q(&template),
                q(&company)
            );
            async move { db.sql(&stmt).await }
        };
        publish(&http_course).await?;
        let http_sub_id = http_subscription["id"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        verify_webhook_delivery_http(
            &db,
            &format!("{company}/signed-http"),
            &http_subscription,
            &http_course,
            || publish(&revoked_course),
            || {
                let db = db.clone();
                let admin = admin.clone();
                let company = company.clone();
                let http_sub_id = http_sub_id.clone();
                async move {
                    db.actor(
                        &admin,
                        &format!(
                            "select public.company_course_webhook_revoke({},{})",
                            q(&company),
                            q(&http_sub_id)
                        ),
                    )
                    .await
                }
            },
        )
        .await?;
        println!(
            "PASS signed loopback HTTP delivery, database-backed retry, duplicate receipt and leased-event revocation"
        );
        println!(
            "PASS transactional course events, tenant filtering, signed delivery material, retry fencing and revocation"
        );
        Ok(())
    })
    .await
    .expect("db_company_course_webhooks failed");
}
