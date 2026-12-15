//! Direct account aliases. Academy provisioning, deletion and invitation
//! delivery have separate authority and remain outside this router.
mod command;
mod input;
mod response;

use super::{Failure, forward};
use axum::{
    extract::Request,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};

pub(super) const PREFIX: &str = "/functions/v1/accounts/v1/";

pub(super) async fn dispatch(
    request: Request,
    next: Next,
    headers: &mut HeaderMap,
) -> Result<Response, Failure> {
    if headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN) {
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, PATCH, PUT, POST, DELETE, OPTIONS"),
        );
    }
    let method = request.method().clone();
    if method == Method::OPTIONS {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let auth = super::super::bearer(request.headers())
        .filter(|value| !value.as_bytes()[7..].starts_with(b"lvp_"))
        .ok_or((StatusCode::UNAUTHORIZED, "authentication_required"))?;
    let uri = request.uri().clone();
    let payload = input::payload(request).await?;
    let (operation, args) = command::project(uri.path(), method.as_str(), uri.query(), payload)?;
    let body =
        serde_json::to_vec(&args).map_err(|_| (StatusCode::BAD_REQUEST, "invalid_request"))?;
    let result = forward(next, operation, auth, body, method == Method::GET).await?;
    Ok(response::translate(operation, result).await)
}
