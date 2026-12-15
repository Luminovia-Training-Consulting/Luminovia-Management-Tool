use super::{Failure, Gateway};
use axum::{
    Json,
    extract::Request,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

const DOCUMENT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/src/contracts/accounts.json"
));

pub(super) async fn dispatch(
    request: Request,
    gateway: std::sync::Arc<Gateway>,
    next: axum::middleware::Next,
    headers: &mut HeaderMap,
) -> Result<Response, Failure> {
    match request.method().as_str() {
        "OPTIONS" => {
            if headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN) {
                headers.insert(
                    header::ACCESS_CONTROL_ALLOW_METHODS,
                    HeaderValue::from_static("GET, OPTIONS"),
                );
            }
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        "GET" => {}
        _ => {
            headers.insert(header::ALLOW, HeaderValue::from_static("GET, OPTIONS"));
            return Ok((
                StatusCode::METHOD_NOT_ALLOWED,
                Json(json!({"error":"method_not_allowed"})),
            )
                .into_response());
        }
    }
    let bearer = super::super::bearer(request.headers())
        .filter(|value| !value.as_bytes()[7..].starts_with(b"lvp_"))
        .ok_or((StatusCode::UNAUTHORIZED, "authentication_required"))?;

    // Validate the session through the same authenticated router as GET /me.
    let session = super::forward(next, "account_me", bearer, b"{}".to_vec(), true).await?;
    match session.status() {
        StatusCode::OK => (),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            return Err((session.status(), "authentication_required"));
        }
        _ => return Err((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable")),
    }
    drop(session);
    let bytes = gateway
        .repository
        .public_installation_capabilities()
        .await
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    let capabilities: Value = serde_json::from_slice(&bytes)
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    let edition = capabilities
        .get("edition")
        .and_then(Value::as_str)
        .ok_or((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    if edition != "internal" {
        return Ok((StatusCode::NOT_FOUND, Json(json!({"error":"not_found"}))).into_response());
    }
    Ok((
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        DOCUMENT,
    )
        .into_response())
}
