//! Browser and session API aliases use exactly the same authenticated router,
//! limits and scoped database connections as the native POST endpoints.
mod accounts;
mod decision;
mod input;
mod openapi;
mod response;
mod token;
use luminovia_backend::invoice_repository::InvoiceRepository;
use std::sync::Arc;
struct Gateway {
    allowed: HeaderValue,
    repository: InvoiceRepository,
    tenant: String,
    capacity: Arc<tokio::sync::Semaphore>,
}

const ACCOUNTS_OPENAPI: &str = "/functions/v1/accounts/openapi.json";

use axum::{
    Json, Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use luminovia_backend::portal_route::validate_arguments;
use std::time::Duration;

pub(crate) fn configured(
    app: Router,
    repository: Option<InvoiceRepository>,
) -> Result<Router, &'static str> {
    let Some(value) = std::env::var_os("LUMINOVIA_PORTAL_ORIGIN") else {
        if std::env::var_os("LUMINOVIA_PORTAL_INSTALLATION_ID").is_some() {
            return Err("Missing portal origin");
        }
        return Ok(app);
    };
    let invalid = "Invalid portal origin";
    let origin = value.to_str().ok_or(invalid)?;
    let url = crate::account_auth::endpoint(origin).ok_or(invalid)?;
    if url.origin().ascii_serialization() != origin {
        return Err(invalid);
    }
    let allowed = HeaderValue::from_str(origin).map_err(|_| invalid)?;
    let invalid = "Invalid portal installation";
    let tenant = std::env::var("LUMINOVIA_PORTAL_INSTALLATION_ID").map_err(|_| invalid)?;
    if !luminovia_backend::identifiers::is_uuid_lower(&tenant) {
        return Err(invalid);
    }
    let gateway = Arc::new(Gateway {
        allowed,
        repository: repository.ok_or(invalid)?,
        tenant,
        capacity: Arc::new(tokio::sync::Semaphore::new(super::IN_FLIGHT)),
    });
    // The inner router must match the rewritten URI after the alias gate.
    Ok(Router::new()
        .fallback_service(app)
        .layer(middleware::from_fn_with_state(gateway, ingress)))
}

type Failure = (StatusCode, &'static str);

async fn ingress(State(gateway): State<Arc<Gateway>>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    if !path.starts_with("/functions/v1/portal-api/")
        && !path.starts_with(accounts::PREFIX)
        && path != ACCOUNTS_OPENAPI
    {
        return next.run(request).await;
    }
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, private"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    let mut result = match dispatch(request, next, gateway, &mut headers).await {
        Ok(response) => response,
        Err((status, error)) => (status, Json(serde_json::json!({"error":error}))).into_response(),
    };
    headers.insert(
        "x-request-id",
        HeaderValue::from(crate::NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)),
    );
    result.headers_mut().extend(headers);
    result
}

async fn dispatch(
    request: Request,
    next: Next,
    gateway: Arc<Gateway>,
    headers: &mut HeaderMap,
) -> Result<Response, Failure> {
    let mut origins = request.headers().get_all(header::ORIGIN).iter();
    let origin = origins.next();
    if let Some(value) = origin {
        if value != gateway.allowed || origins.next().is_some() {
            return Err((StatusCode::FORBIDDEN, "origin_not_allowed"));
        }
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, gateway.allowed.clone());
        headers.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static("Allow, X-Request-Id"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("authorization,apikey,content-type,x-client-info"),
        );
    }
    let uri = request.uri().clone();
    if uri.path() == ACCOUNTS_OPENAPI {
        return openapi::dispatch(request, gateway, next, headers).await;
    }
    if uri.path().starts_with(accounts::PREFIX) {
        return accounts::dispatch(request, next, headers).await;
    }
    let Some(route) = decision::resolve(
        uri.path(),
        request.method().as_str(),
        origin.is_some(),
        headers,
    )?
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let auth = super::bearer(request.headers())
        .ok_or((StatusCode::UNAUTHORIZED, "authentication_required"))?;
    let unauthorized = (StatusCode::UNAUTHORIZED, "authentication_required");
    let credential = if route.token_kind.is_some() {
        Some(token::credential(&auth).ok_or(unauthorized)?)
    } else {
        if auth.as_bytes()[7..].starts_with(b"lvp_") {
            return Err(unauthorized);
        }
        None
    };
    let read = request.method() == axum::http::Method::GET;
    let (body, fields) = tokio::time::timeout(Duration::from_secs(8), input::arguments(request))
        .await
        .map_err(|_| (StatusCode::REQUEST_TIMEOUT, "request_timeout"))??;
    let operation = route.operation;
    validate_arguments(
        route,
        fields
            .as_object()
            .ok_or((StatusCode::BAD_REQUEST, "invalid_request"))?,
    )
    .map_err(|error| (StatusCode::BAD_REQUEST, error.as_str()))?;
    if let Some(credential) = credential {
        drop(body);
        let permit = gateway
            .capacity
            .clone()
            .try_acquire_owned()
            .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
        let operation = operation.to_owned();
        return tokio::spawn(async move {
            let _permit = permit;
            tokio::time::timeout(
                Duration::from_secs(8),
                token::execute(
                    gateway.repository.clone(),
                    gateway.tenant.clone(),
                    credential,
                    operation,
                    fields,
                ),
            )
            .await
        })
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"));
    }
    drop(fields);
    let response = forward(next, operation, auth, body, read).await?;
    Ok(response::translate(response).await)
}

// Both alias families use the same bearer authentication and scoped RPC router.
async fn forward(
    next: Next,
    operation: &str,
    auth: HeaderValue,
    body: impl Into<Body>,
    read: bool,
) -> Result<Response, Failure> {
    let rpc = axum::http::Request::post(format!("/rest/v1/rpc/{operation}"))
        .header(header::AUTHORIZATION, auth)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.into())
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    // A disconnected client must not cancel an admitted write mid-receipt.
    let response = if read {
        next.run(rpc).await
    } else {
        tokio::spawn(next.run(rpc))
            .await
            .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?
    };
    Ok(response)
}
