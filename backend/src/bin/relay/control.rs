//! Private HTTP control plane for bounded mail connection checks.
use super::Config;
use axum::{
    Router,
    body::Bytes,
    extract::Request,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use hmac::{Hmac, Mac};
use luminovia_backend::hex::is_lower_hex;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use std::sync::Arc;
use tokio::{
    sync::Semaphore,
    time::{Duration, timeout},
};

type HmacSha256 = Hmac<Sha256>;
const MAX_BODY: usize = 1024;

#[derive(Clone)]
struct Guard(Arc<Semaphore>);

pub(super) fn router(config: Arc<Config>) -> Router {
    Router::new()
        .route("/connection-test", post(connection_test))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn_with_state(
            Guard(Arc::new(Semaphore::new(16))),
            guard,
        ))
        .route("/health", get(health))
        .with_state(config)
}

async fn guard(State(guard): State<Guard>, request: Request, next: Next) -> Response {
    let Ok(_permit) = guard.0.try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match timeout(Duration::from_secs(85), next.run(request)).await {
        Ok(response) => response,
        Err(_) => StatusCode::REQUEST_TIMEOUT.into_response(),
    }
}

async fn health(
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
) -> Response {
    if !peer.ip().is_loopback() {
        return StatusCode::NOT_FOUND.into_response();
    }
    match super::ipc::call("mail_worker_health", json!({})).await {
        Ok(Value::Bool(true)) => response(StatusCode::OK, json!({"status":"ok"}), None, None),
        _ => response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"status":"unavailable"}),
            None,
            None,
        ),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestBody {
    test_id: String,
    recipient: Option<String>,
}

async fn connection_test(
    State(config): State<Arc<Config>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if body.is_empty() || body.len() > MAX_BODY {
        return response(
            StatusCode::BAD_REQUEST,
            json!({"error":"invalid_request"}),
            None,
            None,
        );
    }
    if headers.get_all(header::CONTENT_TYPE).iter().count() != 1
        || headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_none_or(|v| v.split(';').next() != Some("application/json"))
    {
        return response(
            StatusCode::BAD_REQUEST,
            json!({"error":"invalid_request"}),
            None,
            None,
        );
    }
    let direct = std::env::var("PORTAL_RUST_MAIL_ADMIN_INGRESS").as_deref() == Ok("1");
    if headers
        .get_all(if direct {
            "x-mail-check"
        } else {
            "authorization"
        })
        .iter()
        .count()
        != 1
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let request_tag = if direct {
        let Some(tag) = headers
            .get("x-mail-check")
            .and_then(|v| v.to_str().ok())
            .filter(|v| is_lower_hex(v, 64))
        else {
            return response(
                StatusCode::UNAUTHORIZED,
                json!({"error":"unauthorized"}),
                None,
                None,
            );
        };
        let expected = sign(
            config.control_token.as_bytes(),
            &[b"mail-check-v1\0", &body],
        );
        if !super::equal(tag.as_bytes(), expected.as_bytes()) {
            return response(
                StatusCode::UNAUTHORIZED,
                json!({"error":"unauthorized"}),
                None,
                None,
            );
        }
        Some(tag.to_owned())
    } else {
        let expected = format!("Bearer {}", config.control_token);
        let supplied = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !super::equal(supplied.as_bytes(), expected.as_bytes()) {
            return response(
                StatusCode::UNAUTHORIZED,
                json!({"error":"unauthorized"}),
                None,
                None,
            );
        }
        None
    };
    let parsed: RequestBody = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return response(
                StatusCode::BAD_REQUEST,
                json!({"error":"invalid_request"}),
                None,
                None,
            );
        }
    };
    if !super::uuid(&parsed.test_id.to_ascii_lowercase())
        || parsed
            .recipient
            .as_deref()
            .is_some_and(|r| r.len() > 254 || !super::mailbox(r))
    {
        return response(
            StatusCode::BAD_REQUEST,
            json!({"error":"invalid_request"}),
            None,
            None,
        );
    }
    let result = super::connection_test(&parsed.test_id, parsed.recipient.as_deref()).await;
    response(
        StatusCode::OK,
        result,
        request_tag
            .as_deref()
            .map(str::as_bytes)
            .map(<[u8]>::to_vec),
        Some(config.control_token.as_bytes()),
    )
}

fn response(
    status: StatusCode,
    value: Value,
    request_tag: Option<Vec<u8>>,
    key: Option<&[u8]>,
) -> Response {
    let bytes =
        serde_json::to_vec(&value).unwrap_or_else(|_| b"{\"error\":\"unavailable\"}".to_vec());
    let mut result = (status, bytes.clone()).into_response();
    let headers = result.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Some(tag) = request_tag {
        let signature = sign(
            key.unwrap_or_default(),
            &[b"mail-result-v1\0", &tag, &bytes],
        );
        if let Ok(value) = HeaderValue::from_str(&signature) {
            headers.insert("x-mail-result", value);
        }
    }
    result
}
fn sign(key: &[u8], parts: &[&[u8]]) -> String {
    let Ok(mut mac) = HmacSha256::new_from_slice(key) else {
        return String::new();
    };
    for part in parts {
        mac.update(part);
    }
    let bytes = mac.finalize().into_bytes();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
