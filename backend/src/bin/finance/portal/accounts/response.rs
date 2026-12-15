use axum::{
    body::to_bytes,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

const BODY_LIMIT: usize = 16 * 1024;

pub(super) async fn translate(operation: &str, response: Response) -> Response {
    let status = response.status();
    if status == StatusCode::NO_CONTENT {
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            "null",
        )
            .into_response();
    }
    let json_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"));
    if !json_type {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
    }
    // The directory may contain 100 accounts. Stream a successful internal
    // JSON body without the small diagnostic limit or a second serialization.
    if status.is_success() {
        return (
            [(header::CONTENT_TYPE, "application/json")],
            response.into_body(),
        )
            .into_response();
    }
    if status == StatusCode::UNAUTHORIZED {
        return failure(StatusCode::UNAUTHORIZED, "authentication_required");
    }
    let bytes = match to_bytes(response.into_body(), BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(_) => return failure(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"),
    };
    let code = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|v| v.get("code")?.as_str().map(str::to_owned));
    if operation == "set_account_roles_checked"
        && matches!(code.as_deref(), Some("PT409" | "revision_conflict"))
    {
        return failure(StatusCode::CONFLICT, "account_access_conflict");
    }
    match code.as_deref() {
        Some("PT412" | "PT428") => failure(StatusCode::UNAUTHORIZED, "authentication_required"),
        Some("42501") => failure(StatusCode::FORBIDDEN, "permission_required"),
        Some("22023" | "23514" | "23505" | "invalid_arguments") => {
            failure(StatusCode::BAD_REQUEST, "invalid_request")
        }
        _ => failure(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"),
    }
}

fn failure(status: StatusCode, error: &str) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        axum::Json(json!({"error": error})),
    )
        .into_response()
}
