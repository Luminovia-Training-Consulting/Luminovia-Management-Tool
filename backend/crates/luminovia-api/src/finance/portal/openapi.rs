use super::{Failure, Gateway};
use axum::{
    extract::Request,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use luminovia_db::accounts_openapi;
use luminovia_domain::problem::ApiError;

pub(super) async fn dispatch(
    request: Request,
    gateway: std::sync::Arc<Gateway>,
    next: axum::middleware::Next,
    headers: &mut HeaderMap,
    request_id: u64,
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
            return Ok(
                ApiError::from_slug(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")
                    .with_request_id(request_id)
                    .into_response(),
            );
        }
    }
    let bearer = super::super::bearer(request.headers())
        .filter(|value| !value.as_bytes()[7..].starts_with(b"lvp_"))
        .ok_or((StatusCode::UNAUTHORIZED, "authentication_required"))?;

    // Validate the session through the same authenticated router as GET /me.
    let session = super::forward(next, "account_me", bearer, "{}", true, request_id, false).await?;
    match session.status() {
        StatusCode::OK => (),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            return Err((session.status(), "authentication_required"));
        }
        _ => return Err((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable")),
    }
    drop(session);
    if !gateway
        .repository
        .is_internal_installation()
        .await
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?
    {
        return Ok(ApiError::from_slug(StatusCode::NOT_FOUND, "not_found")
            .with_request_id(request_id)
            .into_response());
    }
    Ok((
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        accounts_openapi::document_json(),
    )
        .into_response())
}
