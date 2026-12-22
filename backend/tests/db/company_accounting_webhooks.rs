//! Ported from `scripts/company-accounting-webhooks-db-tests.mjs`
//! (and `scripts/testing/company-course-webhook-http.mjs` / receiver verification).
//! Company-only customer journal feeds and the existing signed HTTP transport.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use hmac::{Hmac, KeyInit, Mac};
use luminovia_backend::hex::is_lower_hex;
use luminovia_backend::identifiers::is_uuid_lower;
use serde_json::{Value, json};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::qa;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{QaError, random_uuid, sha256_hex};

const WEBHOOK_BODY_LIMIT: usize = 65_536;
const MAX_BATCH: usize = 10;

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[&str]) -> Result<String, QaError> {
    let formatted = args.iter().map(|a| q(a)).collect::<Vec<_>>().join(",");
    db.actor(who, &format!("select public.{name}({formatted})"))
        .await
}

async fn rpc_json(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[&str],
) -> Result<Value, QaError> {
    let raw = rpc(db, who, name, args).await?;
    Ok(serde_json::from_str(&raw)?)
}

fn assert_rejects_code(res: Result<impl std::fmt::Debug, QaError>, code: &str) {
    let err = res.expect_err("expected query/RPC rejection");
    assert!(
        err.matches(code),
        "expected error matching '{code}', got: {err}"
    );
}

async fn pdf(db: &TestDatabase, admin: &str) -> Result<String, QaError> {
    let document = random_uuid();
    let version = random_uuid();
    let client_id = random_uuid();
    let digest = sha256_hex(document.as_bytes());
    let obj_path = format!("{admin}/{version}");
    db.sql(&format!(
        "
      insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
        values({doc},{own},{own},'personal','material','Private fictional evidence.pdf','application/pdf',100,'clean',{cid});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
        values({ver},{doc},{own},{cid},1,{obj},'Private fictional evidence.pdf','application/pdf',100,{dig},'clean');
      update public.documents set current_version_id={ver} where id={doc};
    ",
        doc = q(&document),
        own = q(admin),
        cid = q(&client_id),
        ver = q(&version),
        obj = q(&obj_path),
        dig = q(&digest),
    ))
    .await?;
    Ok(version)
}

async fn prepare_invoice(
    db: &TestDatabase,
    admin: &str,
    lecturer: &str,
    organisation: &str,
) -> Result<(Value, String), QaError> {
    let job = random_uuid();
    let claim = random_uuid();
    let version = pdf(db, admin).await?;
    db.sql(&format!(
        "
      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
        values({job},'Fictional contract','Fictional customer','online','filled',50,50,'AUD','fixed_total','Private lecturer terms');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
        values({claim},{job},{lec},{idem},50,50,'AUD','fixed_total','Private lecturer terms',1);
      insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,
        platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)
        values({claim},{job},{org},{lec},100,100,50,50,50,50,'AUD');
    ",
        job = q(&job),
        claim = q(&claim),
        lec = q(lecturer),
        idem = q(&random_uuid()),
        org = q(organisation),
    ))
    .await?;
    let payload = json!({
        "claim_ids": [claim],
        "number": format!("Fictional {claim}"),
        "issued_on": "2020-02-01",
        "due_on": "2020-03-01",
        "currency": "AUD",
        "total_amount": "100.00",
        "document_version_id": version,
        "difference_reason": "",
    });
    let request_id = random_uuid();
    Ok((payload, request_id))
}

async fn register_invoice(
    db: &TestDatabase,
    admin: &str,
    payload: &Value,
    request_id: &str,
) -> Result<Value, QaError> {
    let payload_str = serde_json::to_string(payload)?;
    rpc_json(
        db,
        admin,
        "register_customer_invoice",
        &[&payload_str, request_id],
    )
    .await
}

async fn repeat_ledger_call(
    db: &TestDatabase,
    admin: &str,
    invoice_id: &str,
    name: &'static str,
    inputs: Vec<String>,
) -> Result<Value, QaError> {
    let mut args: Vec<String> = Vec::with_capacity(inputs.len() + 2);
    args.push(invoice_id.to_owned());
    args.extend(inputs);
    args.push(random_uuid());
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = rpc_json(db, admin, name, &arg_refs).await?;
    let retry = rpc_json(db, admin, name, &arg_refs).await?;
    assert_eq!(retry, result);
    Ok(result)
}

async fn settle_and_reverse(
    db: &TestDatabase,
    admin: &str,
    invoice_id: &str,
    payment_date: &str,
) -> Result<(), QaError> {
    repeat_ledger_call(
        db,
        admin,
        invoice_id,
        "record_customer_invoice_payment",
        vec![
            "100.00".to_owned(),
            payment_date.to_owned(),
            "Private bank reference".to_owned(),
        ],
    )
    .await?;

    let note_payload = serde_json::to_string(&json!({
        "reference": format!("Private credit reference {invoice_id}"),
        "issued_on": "2020-02-05",
        "currency": "AUD",
        "amount": "10.00",
        "document_version_id": pdf(db, admin).await?,
        "issued_and_reviewed": true,
        "reason": "Private credit note reason",
    }))?;
    let note = repeat_ledger_call(
        db,
        admin,
        invoice_id,
        "register_customer_credit_note",
        vec![note_payload],
    )
    .await?;
    let note_id = note["id"]
        .as_str()
        .ok_or_else(|| QaError::new("credit note missing id"))?
        .to_owned();

    let application = repeat_ledger_call(
        db,
        admin,
        invoice_id,
        "apply_customer_invoice_credit_note",
        vec![note_id, "Private credit application".to_owned()],
    )
    .await?;
    let application_id = application["id"]
        .as_str()
        .ok_or_else(|| QaError::new("credit application missing id"))?
        .to_owned();

    let refund = repeat_ledger_call(
        db,
        admin,
        invoice_id,
        "record_customer_invoice_refund",
        vec![
            "10.00".to_owned(),
            payment_date.to_owned(),
            "Private refund reference".to_owned(),
        ],
    )
    .await?;
    let refund_id = refund["id"]
        .as_str()
        .ok_or_else(|| QaError::new("refund missing id"))?
        .to_owned();

    let reverse_credit_key = random_uuid();
    assert_rejects_code(
        rpc_json(
            db,
            admin,
            "reverse_customer_invoice_credit_note",
            &[
                invoice_id,
                &application_id,
                "Private credit correction",
                &reverse_credit_key,
            ],
        )
        .await,
        "PT409",
    );

    repeat_ledger_call(
        db,
        admin,
        invoice_id,
        "reverse_customer_invoice_refund",
        vec![refund_id, "Private refund reversal".to_owned()],
    )
    .await?;

    let correction = rpc_json(
        db,
        admin,
        "reverse_customer_invoice_credit_note",
        &[
            invoice_id,
            &application_id,
            "Private credit correction",
            &reverse_credit_key,
        ],
    )
    .await?;
    let correction_retry = rpc_json(
        db,
        admin,
        "reverse_customer_invoice_credit_note",
        &[
            invoice_id,
            &application_id,
            "Private credit correction",
            &reverse_credit_key,
        ],
    )
    .await?;
    assert_eq!(correction_retry, correction);
    Ok(())
}

// ---------------------------------------------------------------------------
// Private Rust port of `scripts/testing/company-course-webhook-http.mjs` +
// `scripts/examples/{company-course-webhook-receiver,verify-company-course-webhook}.mjs`
// ---------------------------------------------------------------------------

#[derive(Default)]
struct InboxState {
    order: Vec<String>,
    by_id: HashMap<String, String>,
}

impl InboxState {
    fn accept(&mut self, event: &Value) -> Result<bool, QaError> {
        let obj = event
            .as_object()
            .ok_or_else(|| QaError::new("event must be object"))?;
        let id = obj["id"]
            .as_str()
            .ok_or_else(|| QaError::new("event missing id"))?;
        let event_type = obj["type"]
            .as_str()
            .ok_or_else(|| QaError::new("event missing type"))?;
        let version = obj["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("event missing version"))?;
        let occurred_at = obj["occurred_at"]
            .as_str()
            .ok_or_else(|| QaError::new("event missing occurred_at"))?;

        let resource_key = if event_type.starts_with("course.") {
            "course_id"
        } else {
            "invoice_id"
        };
        let resource_id = obj[resource_key]
            .as_str()
            .ok_or_else(|| QaError::new("event missing resource id"))?;

        // Match JS key insertion order for canonical stored envelope.
        let envelope = format!(
            "{{\"id\":{},\"type\":{},\"version\":{version},\"occurred_at\":{},\"{resource_key}\":{}}}",
            serde_json::to_string(id)?,
            serde_json::to_string(event_type)?,
            serde_json::to_string(occurred_at)?,
            serde_json::to_string(resource_id)?,
        );

        if !self.by_id.contains_key(id) {
            self.order.push(id.to_owned());
            self.by_id.insert(id.to_owned(), envelope);
            return Ok(true);
        }
        let Some(previous) = self.by_id.get(id) else {
            return Ok(false);
        };
        if previous == &envelope {
            return Ok(true);
        }
        let retained: Value = serde_json::from_str(previous)?;
        let retained_occ = retained["occurred_at"].as_str().unwrap_or_default();
        if retained_occ != occurred_at {
            let t1 = OffsetDateTime::parse(occurred_at, &Rfc3339).ok();
            let t2 = OffsetDateTime::parse(retained_occ, &Rfc3339).ok();
            match (t1, t2) {
                (Some(a), Some(b)) if a.unix_timestamp_nanos() == b.unix_timestamp_nanos() => {}
                _ => return Ok(false),
            }
        }
        let mut updated = retained.as_object().cloned().unwrap_or_default();
        updated.insert(
            "occurred_at".to_owned(),
            Value::String(occurred_at.to_owned()),
        );
        Ok(Value::Object(updated) == serde_json::from_str::<Value>(&envelope)?)
    }

    fn rows(&self) -> Result<Vec<Value>, QaError> {
        self.order
            .iter()
            .map(|id| Ok(serde_json::from_str::<Value>(&self.by_id[id])?))
            .collect()
    }
}

fn verify_company_course_webhook(
    body: &[u8],
    headers: &HeaderMap,
    secret_hex: &str,
    now_ms: i64,
) -> Option<Value> {
    if body.is_empty() || body.len() > WEBHOOK_BODY_LIMIT || !is_lower_hex(secret_hex, 64) {
        return None;
    }
    let timestamp = headers
        .get("x-luminovia-timestamp")
        .and_then(|v| v.to_str().ok())?;
    let signature = headers
        .get("x-luminovia-signature")
        .and_then(|v| v.to_str().ok())?;
    let event_id = headers
        .get("x-luminovia-event-id")
        .and_then(|v| v.to_str().ok())?;

    if timestamp.is_empty()
        || timestamp.len() > 12
        || !timestamp.bytes().all(|b| b.is_ascii_digit())
        || timestamp.starts_with('0')
        || !is_uuid_lower(event_id)
    {
        return None;
    }
    let ts_secs: i64 = timestamp.parse().ok()?;
    if (now_ms - ts_secs * 1000).abs() > 300_000 {
        return None;
    }
    let sig_hex = signature.strip_prefix("v1=")?;
    if !is_lower_hex(sig_hex, 64) {
        return None;
    }
    let secret_bytes = decode_hex_32(secret_hex)?;
    let sig_bytes = decode_hex_32(sig_hex)?;
    let mut mac = Hmac::<Sha256>::new_from_slice(&secret_bytes).ok()?;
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
    if obj.get("id").and_then(Value::as_str) != Some(event_id)
        || obj.len() != 5
        || obj.get("version").and_then(Value::as_i64) != Some(1)
    {
        return None;
    }
    let event_type = obj.get("type").and_then(Value::as_str)?;
    let occurred_at = obj.get("occurred_at").and_then(Value::as_str)?;
    if OffsetDateTime::parse(occurred_at, &Rfc3339).is_err() {
        return None;
    }
    let is_accounting = matches!(
        event_type,
        "invoice.registered"
            | "payment.recorded"
            | "payment.reversed"
            | "credit_note.applied"
            | "credit_note.reversed"
            | "refund.recorded"
            | "refund.reversed"
    );
    let resource = if event_type.starts_with("course.") {
        obj.get("course_id").and_then(Value::as_str)
    } else if is_accounting {
        obj.get("invoice_id").and_then(Value::as_str)
    } else {
        None
    };
    if resource.is_some_and(is_uuid_lower) {
        Some(event)
    } else {
        None
    }
}

fn decode_hex_32(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0_u8; 32];
    for (i, chunk) in hex.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let s = std::str::from_utf8(chunk).ok()?;
        out[i] = u8::from_str_radix(s, 16).ok()?;
    }
    Some(out)
}

#[derive(Clone)]
struct BackendServerState {
    db: Arc<TestDatabase>,
    api_key: String,
    destination: String,
    enforce_portal_gate: bool,
    calls: Arc<Mutex<Vec<String>>>,
}

#[derive(Clone)]
struct ReceiverServerState {
    inbox: Arc<Mutex<InboxState>>,
    secret: String,
}

struct OwnedServer {
    url: String,
    shutdown: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
}

impl OwnedServer {
    async fn close(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        let _ = self.task.await;
    }
}

async fn start_backend_server(state: BackendServerState) -> Result<OwnedServer, QaError> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let app = Router::new().fallback(handle_backend_rpc).with_state(state);
    let (tx, rx) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = rx.await;
            })
            .await;
    });
    Ok(OwnedServer {
        url: format!("http://{addr}"),
        shutdown: Some(tx),
        task,
    })
}

async fn handle_backend_rpc(
    State(state): State<BackendServerState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body_bytes: Bytes,
) -> Response {
    if method != Method::POST {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let apikey = headers.get("apikey").and_then(|v| v.to_str().ok());
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    if apikey != Some(state.api_key.as_str())
        || auth != Some(format!("Bearer {}", state.api_key).as_str())
    {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    if body_bytes.len() > WEBHOOK_BODY_LIMIT {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let Ok(body) = serde_json::from_slice::<Value>(&body_bytes) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let route = uri.path().to_owned();
    {
        let mut guard = state.calls.lock().expect("calls mutex");
        guard.push(route.clone());
    }
    let gate = if state.enforce_portal_gate {
        let rpc_path = route.strip_prefix("/rest/v1").unwrap_or(&route);
        format!(
            "set local request.method='POST'; set local request.path={}; select public.require_portal_access(); ",
            q(rpc_path)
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
                "begin; set local role service_role; {gate}select coalesce(public.lease_company_course_webhook(array[{}]),'null'); commit;",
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
            let Some(p_id) = body["p_id"].as_str() else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            let Some(p_token) = body["p_token"].as_str() else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            let stmt = format!(
                "begin; set local role service_role; {gate}select coalesce(public.prepare_company_course_webhook({},{}),'null'); commit;",
                q(p_id),
                q(p_token)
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
                                decode_hex_32(secret),
                                serde_json::to_string(event),
                            ) else {
                                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                            };
                            let timestamp = (jiff::Timestamp::now().as_second()).to_string();
                            let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(&secret_bytes) else {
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
            let Some(p_id) = body["p_id"].as_str() else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            let Some(p_token) = body["p_token"].as_str() else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            let Some(p_result) = body["p_result"].as_str() else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            let stmt = format!(
                "begin; set local role service_role; {gate}select public.finish_company_course_webhook({},{},{}); commit;",
                q(p_id),
                q(p_token),
                q(p_result)
            );
            match state.db.sql(&stmt).await {
                Ok(_) => StatusCode::NO_CONTENT.into_response(),
                Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            }
        }
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn start_receiver_server(
    inbox: Arc<Mutex<InboxState>>,
    secret: &str,
) -> Result<OwnedServer, QaError> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let state = ReceiverServerState {
        inbox,
        secret: secret.to_owned(),
    };
    let app = Router::new()
        .fallback(handle_receiver_request)
        .with_state(state);
    let (tx, rx) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = rx.await;
            })
            .await;
    });
    Ok(OwnedServer {
        url: format!("http://{addr}"),
        shutdown: Some(tx),
        task,
    })
}

async fn handle_receiver_request(
    State(state): State<ReceiverServerState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let reply = |status: StatusCode, extra: Option<(&str, &str)>| {
        let mut resp_headers = HeaderMap::new();
        resp_headers.insert(
            header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-store"),
        );
        if let Some((k, v)) = extra
            && let (Ok(name), Ok(val)) = (
                header::HeaderName::from_bytes(k.as_bytes()),
                axum::http::HeaderValue::from_str(v),
            )
        {
            resp_headers.insert(name, val);
        }
        (status, resp_headers).into_response()
    };

    if uri.path() != "/course-events" {
        return reply(StatusCode::NOT_FOUND, Some(("connection", "close")));
    }
    if method != Method::POST {
        return reply(StatusCode::METHOD_NOT_ALLOWED, Some(("allow", "POST")));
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
        return reply(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Some(("connection", "close")),
        );
    }
    if headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<usize>().ok())
        .is_some_and(|n| n > WEBHOOK_BODY_LIMIT)
    {
        return reply(StatusCode::PAYLOAD_TOO_LARGE, Some(("connection", "close")));
    }
    if body.len() > WEBHOOK_BODY_LIMIT {
        return reply(StatusCode::PAYLOAD_TOO_LARGE, Some(("connection", "close")));
    }
    let now_ms = (jiff::Timestamp::now().as_nanosecond() / 1_000_000) as i64;
    let Some(event) = verify_company_course_webhook(&body, &headers, &state.secret, now_ms) else {
        return reply(StatusCode::UNAUTHORIZED, None);
    };
    let accepted = {
        let mut guard = state.inbox.lock().expect("inbox mutex");
        guard.accept(&event)
    };
    match accepted {
        Ok(true) => reply(StatusCode::NO_CONTENT, None),
        Ok(false) => reply(StatusCode::CONFLICT, None),
        Err(_) => reply(StatusCode::SERVICE_UNAVAILABLE, None),
    }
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
        .header("Content-Type", "application/json")
        .header("apikey", service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .json(&args)
        .timeout(Duration::from_secs(10))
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

async fn post_receiver(
    http: &reqwest::Client,
    receiver_url: &str,
    body: &str,
    headers: &BTreeMap<String, String>,
) -> Result<u16, QaError> {
    let mut req = http
        .post(format!("{receiver_url}/course-events"))
        .timeout(Duration::from_secs(10))
        .body(body.to_owned());
    for (k, v) in headers {
        req = req.header(k, v);
    }
    let resp = req.send().await?;
    Ok(resp.status().as_u16())
}

struct SignedMessage {
    body: String,
}

struct DispatchContext<'a> {
    http: &'a reqwest::Client,
    api_url: &'a str,
    service_key: &'a str,
    destination: &'a str,
    expected_resource: &'a str,
    expected_types: &'a HashSet<String>,
    receiver_url: &'a str,
    receiver_events: &'a mut Vec<Value>,
    first_message: &'a mut Option<SignedMessage>,
}

async fn dispatch_company_webhooks<F, Fut>(
    ctx: &mut DispatchContext<'_>,
    resolve: F,
) -> Result<usize, QaError>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<(&'static str, u8), QaError>>,
{
    let mut processed = 0_usize;
    let target_href = "https://example.invalid/course-events";
    let pinned = ("8.8.8.8", 4_u8);
    while processed < MAX_BATCH {
        let lease = call_webhook_rpc(
            ctx.http,
            ctx.api_url,
            ctx.service_key,
            "lease_company_course_webhook",
            json!({ "p_destinations": [ctx.destination] }),
        )
        .await?;
        if lease.is_null() {
            break;
        }
        let mut outcome = "cancelled";
        let lease_dest = lease["destination"].as_str().unwrap_or_default();
        if lease_dest == ctx.destination {
            let address = resolve().await?;
            let prepared = call_webhook_rpc(
                ctx.http,
                ctx.api_url,
                ctx.service_key,
                "prepare_company_course_webhook",
                json!({
                    "p_id": lease["id"],
                    "p_token": lease["token"],
                }),
            )
            .await?;
            if !prepared.is_null() && prepared["destination"].as_str() == Some(lease_dest) {
                assert_eq!(target_href, "https://example.invalid/course-events");
                assert_eq!(address, pinned);
                let body = prepared["body"]
                    .as_str()
                    .ok_or_else(|| QaError::new("prepared missing body"))?
                    .to_owned();
                let mut hdrs = BTreeMap::new();
                hdrs.insert("Content-Type".to_owned(), "application/json".to_owned());
                hdrs.insert(
                    "X-Luminovia-Event-Id".to_owned(),
                    prepared["event_id"].as_str().unwrap_or_default().to_owned(),
                );
                hdrs.insert(
                    "X-Luminovia-Timestamp".to_owned(),
                    prepared["timestamp"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                );
                hdrs.insert(
                    "X-Luminovia-Signature".to_owned(),
                    prepared["signature"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                );
                assert!(!hdrs.contains_key("apikey"));
                assert!(!hdrs.contains_key("authorization"));

                let event: Value = serde_json::from_str(&body)?;
                assert_eq!(event["invoice_id"].as_str(), Some(ctx.expected_resource));
                assert_eq!(
                    hdrs.get("X-Luminovia-Event-Id").map(String::as_str),
                    event["id"].as_str()
                );
                let event_type = event["type"].as_str().unwrap_or_default();
                assert!(
                    ctx.expected_types.contains(event_type),
                    "Expected signed event type, got {event_type}"
                );
                let mut keys: Vec<&str> = event
                    .as_object()
                    .expect("event object")
                    .keys()
                    .map(String::as_str)
                    .collect();
                keys.sort_unstable();
                assert_eq!(
                    keys,
                    vec!["id", "invoice_id", "occurred_at", "type", "version"]
                );

                if ctx.first_message.is_none() {
                    *ctx.first_message = Some(SignedMessage { body: body.clone() });
                }
                if ctx.receiver_events.len() == 1
                    && let Some(first) = ctx.first_message.as_ref()
                {
                    assert_eq!(body, first.body);
                }
                let status = post_receiver(ctx.http, ctx.receiver_url, &body, &hdrs).await?;
                assert_eq!(status, 204);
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
            ctx.service_key,
            "finish_company_course_webhook",
            json!({
                "p_id": lease["id"],
                "p_token": lease["token"],
                "p_result": outcome,
            }),
        )
        .await?;
        processed += 1;
    }
    Ok(processed)
}

type FollowupFn = Box<
    dyn FnOnce() -> Pin<Box<dyn Future<Output = Result<Vec<&'static str>, QaError>> + Send>> + Send,
>;
type NextFn = Box<dyn FnOnce() -> Pin<Box<dyn Future<Output = Result<(), QaError>> + Send>> + Send>;
type RevokeFn =
    Box<dyn FnOnce() -> Pin<Box<dyn Future<Output = Result<(), QaError>> + Send>> + Send>;

/// Deferred actions [`verify_webhook_delivery_http`] triggers mid-verification.
struct WebhookDeliverySteps {
    publish_followups: FollowupFn,
    publish_next: NextFn,
    revoke: RevokeFn,
}

async fn verify_webhook_delivery_http(
    db: Arc<TestDatabase>,
    destination: &str,
    subscription: &Value,
    invoice: &str,
    event_type: &str,
    steps: WebhookDeliverySteps,
) -> Result<(), QaError> {
    let WebhookDeliverySteps {
        publish_followups,
        publish_next,
        revoke,
    } = steps;
    let sub_id = subscription["id"]
        .as_str()
        .ok_or_else(|| QaError::new("subscription missing id"))?
        .to_owned();
    let secret = subscription["signing_secret"]
        .as_str()
        .ok_or_else(|| QaError::new("subscription missing signing_secret"))?
        .to_owned();

    // Random 24-byte hex key matching `randomBytes(24).toString("hex")`.
    let api_key = format!(
        "{}{}",
        random_uuid().replace('-', ""),
        &random_uuid().replace('-', "")[..16]
    );
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let backend = start_backend_server(BackendServerState {
        db: db.clone(),
        api_key: api_key.clone(),
        destination: destination.to_owned(),
        enforce_portal_gate: true,
        calls: calls.clone(),
    })
    .await?;

    let inbox = Arc::new(Mutex::new(InboxState::default()));
    let mut receiver = Some(start_receiver_server(inbox.clone(), &secret).await?);

    let result: Result<(), QaError> = async {
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let mut expected_types = HashSet::from([event_type.to_owned()]);
        let mut receiver_events = Vec::<Value>::new();
        let mut first_message: Option<SignedMessage> = None;

        let current_delivery = || {
            let db = db.clone();
            let sub_id = sub_id.clone();
            let invoice = invoice.to_owned();
            let event_type = event_type.to_owned();
            async move {
                db.sql_json(&format!(
                    "select to_jsonb(d) from private.company_course_webhook_deliveries d
         where subscription_id={} and invoice_id={} and event_type={}",
                    q(&sub_id),
                    q(&invoice),
                    q(&event_type),
                ))
                .await
            }
        };

        let receiver_url = receiver.as_ref().expect("receiver").url.clone();
        {
            let mut ctx = DispatchContext {
                http: &http,
                api_url: &backend.url,
                service_key: &api_key,
                destination,
                expected_resource: invoice,
                expected_types: &expected_types,
                receiver_url: &receiver_url,
                receiver_events: &mut receiver_events,
                first_message: &mut first_message,
            };
            assert_eq!(
                dispatch_company_webhooks(&mut ctx, || async { Ok(("8.8.8.8", 4)) }).await?,
                1
            );
        }
        assert_eq!(receiver_events.len(), 1);
        let row = current_delivery().await?;
        assert_eq!(row["state"], "pending");
        assert_eq!(row["attempts"], 1);
        assert_eq!(row["lease_token"], Value::Null);
        assert_eq!(
            row["event_id"], receiver_events[0]["id"],
            "The queue and receiver share an event ID"
        );

        {
            let mut ctx = DispatchContext {
                http: &http,
                api_url: &backend.url,
                service_key: &api_key,
                destination,
                expected_resource: invoice,
                expected_types: &expected_types,
                receiver_url: &receiver_url,
                receiver_events: &mut receiver_events,
                first_message: &mut first_message,
            };
            assert_eq!(
                dispatch_company_webhooks(&mut ctx, || async { Ok(("8.8.8.8", 4)) }).await?,
                0,
                "Database backoff blocks premature HTTP delivery"
            );
        }

        let row_id = row["id"].as_str().expect("row id");
        db.sql(&format!(
            "update private.company_course_webhook_deliveries set available_at=now() where id={}",
            q(row_id)
        ))
        .await?;

        if let Some(prev) = receiver.take() {
            prev.close().await;
        }
        receiver = Some(start_receiver_server(inbox.clone(), &secret).await?);
        let receiver_url = receiver.as_ref().expect("receiver").url.clone();

        {
            let mut ctx = DispatchContext {
                http: &http,
                api_url: &backend.url,
                service_key: &api_key,
                destination,
                expected_resource: invoice,
                expected_types: &expected_types,
                receiver_url: &receiver_url,
                receiver_events: &mut receiver_events,
                first_message: &mut first_message,
            };
            assert_eq!(
                dispatch_company_webhooks(&mut ctx, || async { Ok(("8.8.8.8", 4)) }).await?,
                1
            );
        }
        assert_eq!(receiver_events.len(), 2);
        assert_eq!(receiver_events[0], receiver_events[1]);
        let row = current_delivery().await?;
        assert_eq!(row["state"], "delivered");
        assert_eq!(row["attempts"], 2);
        assert_eq!(row["lease_token"], Value::Null);
        assert_eq!(
            row["event_id"], receiver_events[0]["id"],
            "The queue and receiver share an event ID"
        );
        {
            let recorded_calls = calls.lock().expect("calls mutex");
            assert_eq!(
                &recorded_calls[0..4],
                &[
                    "/rest/v1/rpc/lease_company_course_webhook".to_owned(),
                    "/rest/v1/rpc/prepare_company_course_webhook".to_owned(),
                    "/rest/v1/rpc/finish_company_course_webhook".to_owned(),
                    "/rest/v1/rpc/lease_company_course_webhook".to_owned(),
                ]
            );
        }

        let followup_types = publish_followups().await?;
        for t in &followup_types {
            expected_types.insert((*t).to_owned());
        }
        {
            let mut ctx = DispatchContext {
                http: &http,
                api_url: &backend.url,
                service_key: &api_key,
                destination,
                expected_resource: invoice,
                expected_types: &expected_types,
                receiver_url: &receiver_url,
                receiver_events: &mut receiver_events,
                first_message: &mut first_message,
            };
            assert_eq!(
                dispatch_company_webhooks(&mut ctx, || async { Ok(("8.8.8.8", 4)) }).await?,
                followup_types.len()
            );
        }
        let mut received_followup_types: Vec<&str> = receiver_events[2..]
            .iter()
            .map(|e| e["type"].as_str().unwrap_or_default())
            .collect();
        received_followup_types.sort_unstable();
        let mut expected_sorted = followup_types;
        expected_sorted.sort_unstable();
        assert_eq!(
            received_followup_types, expected_sorted,
            "Only committed follow-up events reach the receiver"
        );

        let accepted = receiver_events.len();
        let mut receipts: Vec<Value> = Vec::new();
        let mut seen_ids = HashSet::new();
        for ev in &receiver_events {
            let id = ev["id"].as_str().unwrap_or_default().to_owned();
            if seen_ids.insert(id) {
                receipts.push(ev.clone());
            }
        }
        assert_eq!(
            receipts.len(),
            accepted - 1,
            "Only the first acknowledgement is lost"
        );
        let persisted = {
            let guard = inbox.lock().expect("inbox mutex");
            guard.rows()?
        };
        assert_eq!(persisted, receipts);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.company_course_webhook_deliveries
          where subscription_id={} and state='delivered'",
                q(&sub_id)
            ))
            .await?,
            receipts.len().to_string()
        );

        publish_next().await?;
        let mut revoke_opt = Some(revoke);
        {
            let ctx = DispatchContext {
                http: &http,
                api_url: &backend.url,
                service_key: &api_key,
                destination,
                expected_resource: invoice,
                expected_types: &expected_types,
                receiver_url: &receiver_url,
                receiver_events: &mut receiver_events,
                first_message: &mut first_message,
            };
            let mut processed = 0_usize;
            while processed < MAX_BATCH {
                let lease = call_webhook_rpc(
                    ctx.http,
                    ctx.api_url,
                    ctx.service_key,
                    "lease_company_course_webhook",
                    json!({ "p_destinations": [ctx.destination] }),
                )
                .await?;
                if lease.is_null() {
                    break;
                }
                let mut outcome = "cancelled";
                let lease_dest = lease["destination"].as_str().unwrap_or_default();
                if lease_dest == ctx.destination {
                    if let Some(rev) = revoke_opt.take() {
                        rev().await?;
                    }
                    let prepared = call_webhook_rpc(
                        ctx.http,
                        ctx.api_url,
                        ctx.service_key,
                        "prepare_company_course_webhook",
                        json!({
                            "p_id": lease["id"],
                            "p_token": lease["token"],
                        }),
                    )
                    .await?;
                    if !prepared.is_null() && prepared["destination"].as_str() == Some(lease_dest) {
                        outcome = "delivered";
                        ctx.receiver_events.push(Value::Null);
                    }
                }
                call_webhook_rpc(
                    ctx.http,
                    ctx.api_url,
                    ctx.service_key,
                    "finish_company_course_webhook",
                    json!({
                        "p_id": lease["id"],
                        "p_token": lease["token"],
                        "p_result": outcome,
                    }),
                )
                .await?;
                processed += 1;
            }
            assert_eq!(processed, 1);
        }
        assert_eq!(
            receiver_events.len(),
            accepted,
            "Revocation after leasing must stop network delivery"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.company_course_webhook_deliveries
          where subscription_id={} and state='cancelled'",
                q(&sub_id)
            ))
            .await?,
            "1"
        );

        Ok(())
    }
    .await;

    if let Some(srv) = receiver.take() {
        srv.close().await;
    }
    backend.close().await;
    result
}

#[tokio::test]
async fn db_company_accounting_webhooks() {
    if !qa::require_portal_test_mode("db_company_accounting_webhooks") {
        return;
    }

    with_default_test_database("company_acct_webhooks", |db| async move {
        let admin = random_uuid();
        let author = random_uuid();
        let staff = random_uuid();
        let lecturer = random_uuid();
        let customer = random_uuid();
        let company = random_uuid();
        let other = random_uuid();
        let template = random_uuid();

        let accounts = [
            (&admin, "admin"),
            (&author, "admin"),
            (&staff, "management"),
            (&lecturer, "lecturer"),
            (&customer, "client"),
        ];
        let users_sql = accounts
            .iter()
            .map(|(id, _)| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_sql = accounts
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email) values {users_sql};
    insert into public.user_roles(user_id,role) values {roles_sql};
    insert into public.organisations(id,name) values ({comp},'Fictional customer'),({oth},'Other fictional customer');
    insert into public.client_organisation_memberships(user_id,organisation_id) values ({cust},{comp});
    insert into public.course_templates(id,title) values ({tmpl},'Fictional course');
  ",
            comp = q(&company),
            oth = q(&other),
            cust = q(&customer),
            tmpl = q(&template),
        ))
        .await?;

        let issue_key = |organisation: &str| {
            let db = db.clone();
            let admin = admin.clone();
            let organisation = organisation.to_owned();
            async move {
                db.actor_json(
                    &admin,
                    &format!(
                        "select public.issue_company_integration_key({},'Fictional key',now()+interval '7 days',null,null)",
                        q(&organisation)
                    ),
                )
                .await
            }
        };

        let key = issue_key(&company).await?;
        let foreign_key = issue_key(&other).await?;
        let key_id = key["id"].as_str().expect("key id").to_owned();
        let key_version = key["version"].as_i64().expect("key version");
        let foreign_key_id = foreign_key["id"]
            .as_str()
            .expect("foreign key id")
            .to_owned();

        let subscribe = |who: &str, organisation: &str, integration: &str, alias: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let organisation = organisation.to_owned();
            let integration = integration.to_owned();
            let alias = alias.to_owned();
            async move {
                rpc(
                    &db,
                    &who,
                    "company_accounting_webhook_subscribe",
                    &[&organisation, &integration, &alias],
                )
                .await
            }
        };
        let listing = || {
            let db = db.clone();
            let admin = admin.clone();
            let company = company.clone();
            async move {
                rpc_json(&db, &admin, "company_course_webhook_list", &[&company]).await
            }
        };

        let accounting: Value =
            serde_json::from_str(&subscribe(&author, &company, &key_id, "accounts").await?)?;
        let accounting_id = accounting["id"].as_str().expect("accounting id").to_owned();
        let accounting_secret = accounting["signing_secret"]
            .as_str()
            .expect("accounting signing_secret")
            .to_owned();

        let course: Value = serde_json::from_str(
            &rpc(
                &db,
                &admin,
                "company_course_webhook_subscribe",
                &[&company, &key_id, "courses"],
            )
            .await?,
        )?;
        let course_id = course["id"].as_str().expect("course id").to_owned();

        let foreign: Value = serde_json::from_str(
            &subscribe(&admin, &other, &foreign_key_id, "accounts").await?,
        )?;
        let foreign_id = foreign["id"].as_str().expect("foreign id").to_owned();

        for who in [&staff, &lecturer, &customer] {
            assert_rejects_code(subscribe(who, &company, &key_id, "denied").await, "42501");
        }
        assert_rejects_code(
            subscribe(&admin, &other, &key_id, "denied").await,
            "42501",
        );
        assert_rejects_code(
            subscribe(&admin, &company, &key_id, "accounts").await,
            "23505",
        );
        assert_rejects_code(
            subscribe(&admin, &company, &key_id, "https://bad.example").await,
            "22023",
        );
        assert_rejects_code(
            db.sql(&format!(
                "set role anon; select public.company_accounting_webhook_subscribe({},{},'denied')",
                q(&company),
                q(&key_id)
            ))
            .await,
            "42501",
        );
        assert_rejects_code(
            db.sql("set role service_role; select invoice_id from private.company_course_webhook_deliveries")
                .await,
            "42501",
        );

        db.sql(
            "delete from public.role_permissions where role='admin' and permission='finance.gross.read'",
        )
        .await?;
        assert_rejects_code(
            subscribe(&admin, &company, &key_id, "denied").await,
            "42501",
        );
        assert_rejects_code(
            rpc(
                &db,
                &admin,
                "company_course_webhook_revoke",
                &[&company, &accounting_id],
            )
            .await,
            "42501",
        );
        let list_val = listing().await?;
        let list_ids: Vec<&str> = list_val
            .as_array()
            .expect("listing array")
            .iter()
            .map(|item| item["id"].as_str().expect("id"))
            .collect();
        assert_eq!(list_ids, vec![course_id.as_str()]);
        db.sql(
            "insert into public.role_permissions(role,permission) values ('admin','finance.gross.read')",
        )
        .await?;

        let (inv_payload, inv_req) = prepare_invoice(&db, &admin, &lecturer, &company).await?;
        let invoice = register_invoice(&db, &admin, &inv_payload, &inv_req).await?["id"]
            .as_str()
            .expect("invoice id")
            .to_owned();
        assert_eq!(
            register_invoice(&db, &admin, &inv_payload, &inv_req).await?["id"],
            invoice
        );

        let (foreign_payload, foreign_req) =
            prepare_invoice(&db, &admin, &lecturer, &other).await?;
        let foreign_invoice = register_invoice(&db, &admin, &foreign_payload, &foreign_req).await?
            ["id"]
        .as_str()
        .expect("foreign invoice id")
        .to_owned();

        db.sql(&format!(
            "
    insert into public.course_runs(template_id,organisation_id,published)
    values ({},{},true)
  ",
            q(&template),
            q(&company)
        ))
        .await?;

        let list = listing().await?;
        let list_arr = list.as_array().expect("list array");
        let accounting_listing = list_arr
            .iter()
            .find(|item| item["id"] == accounting_id)
            .expect("accounting listing");
        assert_eq!(accounting_listing["accounting_events"], true);
        let acct_deliveries = accounting_listing["deliveries"]
            .as_array()
            .expect("accounting deliveries");
        assert_eq!(acct_deliveries.len(), 1);
        assert_eq!(acct_deliveries[0]["event_type"], "invoice.registered");

        let course_listing = list_arr
            .iter()
            .find(|item| item["id"] == course_id)
            .expect("course listing");
        assert!(
            !course_listing
                .as_object()
                .expect("course object")
                .contains_key("accounting_events")
        );
        let course_events: Vec<&str> = course_listing["deliveries"]
            .as_array()
            .expect("course deliveries")
            .iter()
            .map(|d| d["event_type"].as_str().expect("event_type"))
            .collect();
        assert_eq!(course_events, vec!["course.published"]);

        let list_str = serde_json::to_string(&list)?;
        assert!(
            !list_str.contains("signing_secret") && !list_str.contains("invoice_id"),
            "listing leaked secret or invoice_id: {list_str}"
        );
        assert_eq!(
            db.sql(&format!(
                "select invoice_id from private.company_course_webhook_deliveries where subscription_id={}",
                q(&foreign_id)
            ))
            .await?,
            foreign_invoice
        );

        let payment_date = "2020-02-08T11:00:00Z";
        let payment_key = random_uuid();
        let payment = rpc_json(
            &db,
            &admin,
            "record_customer_invoice_payment",
            &[
                &invoice,
                "80.00",
                payment_date,
                "Private bank reference",
                &payment_key,
            ],
        )
        .await?;
        assert_eq!(
            rpc_json(
                &db,
                &admin,
                "record_customer_invoice_payment",
                &[
                    &invoice,
                    "80.00",
                    payment_date,
                    "Private bank reference",
                    &payment_key,
                ],
            )
            .await?,
            payment
        );
        let payment_id = payment["id"].as_str().expect("payment id");
        rpc_json(
            &db,
            &admin,
            "reverse_customer_invoice_payment",
            &[
                &invoice,
                payment_id,
                "Private reversal reason",
                &random_uuid(),
            ],
        )
        .await?;
        settle_and_reverse(&db, &admin, &invoice, payment_date).await?;
        assert_rejects_code(
            rpc_json(
                &db,
                &admin,
                "record_customer_invoice_payment",
                &[
                    &invoice,
                    "1.00",
                    payment_date,
                    "Private overpayment",
                    &random_uuid(),
                ],
            )
            .await,
            "22023",
        );

        let (extra_payload, extra_req) =
            prepare_invoice(&db, &admin, &lecturer, &company).await?;
        let extra_invoice = register_invoice(&db, &admin, &extra_payload, &extra_req).await?["id"]
            .as_str()
            .expect("extra invoice id")
            .to_owned();
        db.actor(
            &admin,
            &format!(
                "
    select public.record_customer_invoice_payment({},'10.00',{},'Private first payment',{});
    select public.record_customer_invoice_payment({},'15.00',{},'Private second payment',{});
  ",
                q(&extra_invoice),
                q(payment_date),
                q(&random_uuid()),
                q(&extra_invoice),
                q(payment_date),
                q(&random_uuid()),
            ),
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "
    select count(distinct event_id) = 2 and count(distinct source_transaction) = 1
    from private.company_course_webhook_deliveries
    where subscription_id = {} and invoice_id = {} and event_type = 'payment.recorded'
  ",
                q(&accounting_id),
                q(&extra_invoice),
            ))
            .await?,
            "t"
        );

        let service = |statement: String| {
            let db = db.clone();
            async move {
                db.sql(&format!(
                    "begin; set local role service_role; {statement}; commit;"
                ))
                .await
            }
        };
        let lease = || {
            let dest = format!("{company}/accounts");
            service(format!(
                "select coalesce(public.lease_company_course_webhook(array[{}]),'null')",
                q(&dest)
            ))
        };
        let prepare = |id: String, token: String| {
            service(format!(
                "select coalesce(public.prepare_company_course_webhook({},{}),'null')",
                q(&id),
                q(&token)
            ))
        };

        let mut events: Vec<Value> = Vec::new();
        loop {
            let delivery: Value = serde_json::from_str(&lease().await?)?;
            if delivery.is_null() {
                break;
            }
            let d_id = delivery["id"].as_str().expect("delivery id").to_owned();
            let d_token = delivery["token"]
                .as_str()
                .expect("delivery token")
                .to_owned();
            let prepared: Value =
                serde_json::from_str(&prepare(d_id.clone(), d_token.clone()).await?)?;
            assert_eq!(prepared["signing_secret"], accounting_secret);
            let event = prepared["event"].clone();
            let mut event_keys: Vec<&str> = event
                .as_object()
                .expect("event object")
                .keys()
                .map(String::as_str)
                .collect();
            event_keys.sort_unstable();
            assert_eq!(
                event_keys,
                vec!["id", "invoice_id", "occurred_at", "type", "version"]
            );
            let ev_inv = event["invoice_id"].as_str().expect("event invoice_id");
            assert!(ev_inv == invoice || ev_inv == extra_invoice);
            assert_eq!(event["version"], 1);
            events.push(event);
            service(format!(
                "select public.finish_company_course_webhook({},{},'delivered')",
                q(&d_id),
                q(&d_token)
            ))
            .await?;
        }
        let unique_ids: BTreeSet<&str> = events
            .iter()
            .map(|e| e["id"].as_str().expect("event id"))
            .collect();
        assert_eq!(unique_ids.len(), events.len());
        let mut invoice_event_types: Vec<&str> = events
            .iter()
            .filter(|e| e["invoice_id"] == invoice)
            .map(|e| e["type"].as_str().expect("event type"))
            .collect();
        invoice_event_types.sort_unstable();
        assert_eq!(
            invoice_event_types,
            vec![
                "credit_note.applied",
                "credit_note.reversed",
                "invoice.registered",
                "payment.recorded",
                "payment.recorded",
                "payment.reversed",
                "refund.recorded",
                "refund.reversed",
            ]
        );

        let (next_payload, next_req) = prepare_invoice(&db, &admin, &lecturer, &company).await?;
        register_invoice(&db, &admin, &next_payload, &next_req).await?;
        let suspended: Value = serde_json::from_str(&lease().await?)?;
        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&author)
        ))
        .await?;
        let prep_suspended: Value = serde_json::from_str(
            &prepare(
                suspended["id"].as_str().expect("suspended id").to_owned(),
                suspended["token"]
                    .as_str()
                    .expect("suspended token")
                    .to_owned(),
            )
            .await?,
        )?;
        assert_eq!(prep_suspended, Value::Null);
        assert_eq!(
            listing()
                .await?
                .as_array()
                .expect("listing")
                .iter()
                .find(|item| item["id"] == accounting_id)
                .expect("accounting entry")["active"],
            false
        );
        rpc(
            &db,
            &admin,
            "company_course_webhook_revoke",
            &[&company, &accounting_id],
        )
        .await?;

        let receiver: Value = serde_json::from_str(
            &subscribe(&admin, &company, &key_id, "signed-accounting").await?,
        )?;
        let receiver_id = receiver["id"].as_str().expect("receiver id").to_owned();
        let (http_payload, http_req) = prepare_invoice(&db, &admin, &lecturer, &company).await?;
        let (next_http_payload, next_http_req) =
            prepare_invoice(&db, &admin, &lecturer, &company).await?;
        let http_invoice = register_invoice(&db, &admin, &http_payload, &http_req).await?["id"]
            .as_str()
            .expect("http invoice id")
            .to_owned();

        let dest_alias = format!("{company}/signed-accounting");
        let db_for_followups = db.clone();
        let admin_for_followups = admin.clone();
        let http_inv_for_followups = http_invoice.clone();
        let db_for_next = db.clone();
        let admin_for_next = admin.clone();
        let db_for_revoke = db.clone();
        let admin_for_revoke = admin.clone();
        let company_for_revoke = company.clone();
        let receiver_id_for_revoke = receiver_id.clone();

        verify_webhook_delivery_http(db.clone(), &dest_alias, &receiver, &http_invoice, "invoice.registered", WebhookDeliverySteps { publish_followups: Box::new(move || {
                Box::pin(async move {
                    settle_and_reverse(
                        &db_for_followups,
                        &admin_for_followups,
                        &http_inv_for_followups,
                        payment_date,
                    )
                    .await?;
                    Ok(vec![
                        "payment.recorded",
                        "credit_note.applied",
                        "refund.recorded",
                        "refund.reversed",
                        "credit_note.reversed",
                    ])
                })
            }), publish_next: Box::new(move || {
                Box::pin(async move {
                    register_invoice(
                        &db_for_next,
                        &admin_for_next,
                        &next_http_payload,
                        &next_http_req,
                    )
                    .await?;
                    Ok(())
                })
            }), revoke: Box::new(move || {
                Box::pin(async move {
                    rpc(
                        &db_for_revoke,
                        &admin_for_revoke,
                        "company_course_webhook_revoke",
                        &[&company_for_revoke, &receiver_id_for_revoke],
                    )
                    .await?;
                    Ok(())
                })
            }) })
        .await?;

        let rotated: Value =
            serde_json::from_str(&subscribe(&admin, &company, &key_id, "key-rotation").await?)?;
        let rotated_id = rotated["id"].as_str().expect("rotated id").to_owned();
        let (rot_payload, rot_req) = prepare_invoice(&db, &admin, &lecturer, &company).await?;
        register_invoice(&db, &admin, &rot_payload, &rot_req).await?;
        let rot_dest = format!("{company}/key-rotation");
        let pending: Value = serde_json::from_str(
            &service(format!(
                "select public.lease_company_course_webhook(array[{}])",
                q(&rot_dest)
            ))
            .await?,
        )?;
        db.actor(
            &admin,
            &format!(
                "
    select public.issue_company_integration_key({},'Fictional rotation',now()+interval '7 days',{},{key_version})
  ",
                q(&company),
                q(&key_id),
            ),
        )
        .await?;
        let prep_pending: Value = serde_json::from_str(
            &prepare(
                pending["id"].as_str().expect("pending id").to_owned(),
                pending["token"].as_str().expect("pending token").to_owned(),
            )
            .await?,
        )?;
        assert_eq!(prep_pending, Value::Null);
        assert_eq!(
            listing()
                .await?
                .as_array()
                .expect("listing")
                .iter()
                .find(|item| item["id"] == rotated_id)
                .expect("rotated entry")["active"],
            false
        );

        println!(
            "PASS customer accounting webhook scope, exact ledger retries, signed credit application, refund, both reversals and live revocation"
        );
        Ok(())
    })
    .await
    .expect("db_company_accounting_webhooks failed");
}
