use axum::http::{HeaderMap, StatusCode, header};
use luminovia_backend::portal_route::{self, Dispatch, ErrorCode, Outcome};

pub(super) fn resolve<'a>(
    path: &'a str,
    method: &str,
    origin: bool,
    headers: &mut HeaderMap,
) -> Result<Option<Dispatch<'a>>, (StatusCode, &'static str)> {
    let outcome = portal_route::registered(path, method, origin);
    let allowed = match &outcome {
        Outcome::Dispatch(d) if d.token_kind.is_none() => &d.allowed,
        Outcome::Preflight { allow, .. } | Outcome::Denied { allow, .. } => allow,
        _ => return Err((StatusCode::NOT_FOUND, "not_found")),
    };
    if !allowed.is_empty() {
        let allow = allowed
            .iter()
            .copied()
            .map(portal_route::method_name)
            .collect::<Vec<_>>()
            .join(", ");
        let value = axum::http::HeaderValue::from_str(&allow)
            .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
        if origin {
            headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, value.clone());
        }
        headers.insert(header::ALLOW, value);
    }
    match outcome {
        Outcome::Dispatch(d) => Ok(Some(d)),
        Outcome::Preflight { .. } => Ok(None),
        Outcome::Denied { error, .. } => Err((
            match error {
                ErrorCode::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
                ErrorCode::BrowserOriginDenied => StatusCode::FORBIDDEN,
                _ => StatusCode::NOT_FOUND,
            },
            error.as_str(),
        )),
    }
}
