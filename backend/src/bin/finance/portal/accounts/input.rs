use axum::{body::to_bytes, extract::Request, http::StatusCode};
use serde_json::Value;
use std::time::Duration;

const MAX_BODY: usize = 16 * 1024;

pub(super) async fn payload(request: Request) -> Result<Value, super::Failure> {
    let method = request.method().clone();
    if !(method == axum::http::Method::PATCH
        || (method == axum::http::Method::PUT && request.uri().path().ends_with("/roles")))
    {
        return Ok(Value::Null);
    }
    let content_type = request
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(str::trim);
    if !content_type.is_some_and(|s| s.eq_ignore_ascii_case("application/json")) {
        return Err((StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required"));
    }
    let body = tokio::time::timeout(
        Duration::from_secs(8),
        to_bytes(request.into_body(), MAX_BODY + 1),
    )
    .await
    .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?
    .map_err(|_| (StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"))?;
    if body.len() > MAX_BODY {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"));
    }
    let value: Value =
        serde_json::from_slice(&body).map_err(|_| (StatusCode::BAD_REQUEST, "invalid_request"))?;
    if !value.is_object() {
        return Err((StatusCode::BAD_REQUEST, "invalid_request"));
    }
    Ok(value)
}
