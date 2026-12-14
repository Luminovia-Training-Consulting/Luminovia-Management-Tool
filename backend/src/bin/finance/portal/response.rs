use axum::{
    body::{Body, to_bytes},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;

const ERROR_LIMIT: usize = 16 * 1024;

/// Translate the existing session-scoped finance response to the portal alias
/// contract, dropping upstream headers and all provider diagnostic text.
pub(super) async fn translate(response: Response) -> Response {
    let status = response.status();
    if status == StatusCode::NO_CONTENT {
        return (
            status,
            [(header::CONTENT_TYPE, "application/json")],
            Body::empty(),
        )
            .into_response();
    }
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
    if !content_type {
        return failure(StatusCode::BAD_GATEWAY, None);
    }
    if status.is_success() {
        return (
            status,
            [(header::CONTENT_TYPE, "application/json")],
            response.into_body(),
        )
            .into_response();
    }
    if status == StatusCode::UNAUTHORIZED {
        return failure(status, Some("authentication_required"));
    }
    let bytes = match to_bytes(response.into_body(), ERROR_LIMIT).await {
        Ok(bytes) => bytes,
        Err(_) => return failure(StatusCode::BAD_GATEWAY, None),
    };
    let code = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|value| value.get("code")?.as_str().map(str::to_owned))
        .filter(|code| valid_code(code));
    let status = if status == StatusCode::INTERNAL_SERVER_ERROR && code.as_deref() == Some("40001")
    {
        StatusCode::CONFLICT
    } else {
        status
    };
    let body = match code {
        Some(code) => json!({"code":code}),
        None => json!({"error":"request_rejected"}),
    };
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        axum::Json(body),
    )
        .into_response()
}

fn failure(status: StatusCode, code: Option<&str>) -> Response {
    let body = code.map_or_else(
        || json!({"error":"upstream_unavailable"}),
        |code| json!({"error":code}),
    );
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        axum::Json(body),
    )
        .into_response()
}

pub(super) fn valid_code(code: &str) -> bool {
    (code.len() == 5
        && code
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit()))
        || (code.len() == 8
            && code.starts_with("PGRST")
            && code[5..].bytes().all(|byte| byte.is_ascii_digit()))
}
