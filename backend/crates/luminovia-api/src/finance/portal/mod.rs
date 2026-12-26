//! Browser and session API aliases use exactly the same authenticated router,
//! limits and scoped database connections as the native POST endpoints.
mod accounts;
pub(crate) mod events;
pub(crate) use events::{EVENTS_PATH, PORTAL_EVENTS_CHANNEL, SseHub};
mod finance_docs;
pub(crate) use finance_docs::CERTIFICATE_VERIFY_PATH;
mod platform_compliance;
mod decision {
    use axum::http::{HeaderMap, StatusCode, header};
    use luminovia_db::portal_route::{self, Dispatch, ErrorCode, Outcome};

    pub(super) fn resolve<'a>(
        path: &'a str,
        method: &str,
        origin: bool,
        headers: &mut HeaderMap,
    ) -> Result<Option<Dispatch<'a>>, (StatusCode, &'static str)> {
        let outcome = portal_route::registered(path, method, origin);
        let allowed = match &outcome {
            Outcome::Dispatch(d) => &d.allowed,
            Outcome::Preflight { allow, .. } | Outcome::Denied { allow, .. } => allow,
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
}
mod input {
    use axum::{
        body::{Bytes, HttpBody},
        extract::Request,
        http::{HeaderMap, StatusCode},
    };
    use http_body_util::{BodyExt, Limited};
    use serde_json::Value;

    const INPUT_LIMIT: usize = 1024 * 1024;
    const QUERY_LIMIT: usize = 16 * 1024;

    pub(super) async fn arguments(
        request: Request,
    ) -> Result<(Bytes, Value), (StatusCode, &'static str)> {
        const INVALID: (StatusCode, &str) = (StatusCode::BAD_REQUEST, "invalid_request");
        let query = request.uri().query().unwrap_or_default();
        let body = if request.method() == axum::http::Method::GET {
            if query.encode_utf16().take(QUERY_LIMIT).count() >= QUERY_LIMIT {
                return Err((StatusCode::URI_TOO_LONG, "request_uri_too_large"));
            }
            let mut pairs = form_urlencoded::parse(query.as_bytes());
            match pairs.next() {
                None => Bytes::from_static(b"{}"),
                Some((key, value)) if key == "input" && pairs.next().is_none() => {
                    Bytes::from(value.into_owned())
                }
                _ => return Err(INVALID),
            }
        } else if !query.is_empty() {
            return Err(INVALID);
        } else if request.body().is_end_stream() {
            Bytes::from_static(b"{}")
        } else {
            let json = single_header(request.headers(), "content-type")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.split(';').next())
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
            if !json {
                return Err((StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type"));
            }
            let bytes = Limited::new(request.into_body(), INPUT_LIMIT)
                .collect()
                .await
                .map_err(|_| (StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"))?
                .to_bytes();
            // Match TextDecoder's handling of a single leading UTF-8 BOM.
            if bytes.starts_with(b"\xef\xbb\xbf") {
                bytes.slice(3..)
            } else {
                bytes
            }
        };
        // Forward the same validated bytes, including exact decimal digits.
        let parsed: Value = serde_json::from_slice(&body).map_err(|_| INVALID)?;
        if !parsed.is_object() {
            return Err(INVALID);
        }
        Ok((body, parsed))
    }

    fn single_header<'a>(
        headers: &'a HeaderMap,
        name: &'static str,
    ) -> Option<&'a axum::http::HeaderValue> {
        let mut values = headers.get_all(name).iter();
        let value = values.next()?;
        values.next().is_none().then_some(value)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use axum::{body::Body, http::Request};

        #[tokio::test]
        async fn get_accepts_one_encoded_object_only() {
            for (uri, expected) in [
                ("/", "{}"),
                (
                    "/?input=%7B%22label%22%3A%22K%C3%B6ln%22%7D",
                    r#"{"label":"Köln"}"#,
                ),
            ] {
                let (raw, fields) = arguments(Request::get(uri).body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                assert_eq!(raw, expected);
                assert_eq!(fields, serde_json::from_str::<Value>(expected).unwrap());
            }
            for uri in [
                "/?input=",
                "/?key=%7B%7D",
                "/?input=%7B%7D&input=%7B%7D",
                "/?input=null",
                "/?input=[]",
            ] {
                let err = arguments(Request::get(uri).body(Body::empty()).unwrap())
                    .await
                    .unwrap_err();
                assert_eq!(err.0, StatusCode::BAD_REQUEST);
            }
            let uri = format!("/?input=%7B%7D{}", "+".repeat(QUERY_LIMIT - 13));
            for (url, ok) in [(&uri, true), (&format!("{uri}+"), false)] {
                let result =
                    arguments(Request::get(url.as_str()).body(Body::empty()).unwrap()).await;
                if ok {
                    assert!(result.is_ok());
                } else {
                    assert_eq!(result.unwrap_err().0, StatusCode::URI_TOO_LONG);
                }
            }
        }

        #[tokio::test]
        async fn writes_preserve_raw_numbers_and_enforce_transport_limits() {
            let raw = r#"{"amount":123456789123456789.123}"#;
            for method in ["POST", "PUT", "DELETE", "PATCH"] {
                let request = Request::builder()
                    .method(method)
                    .header("content-type", "Application/Json; charset=utf-8")
                    .body(Body::from(format!("\u{feff}{raw}")))
                    .unwrap();
                assert_eq!(arguments(request).await.unwrap().0, raw);
            }
            for len in [INPUT_LIMIT, INPUT_LIMIT + 1] {
                let request = Request::post("/")
                    .header("content-type", "application/json")
                    .body(Body::from(format!("{{}}{}", " ".repeat(len - 2))))
                    .unwrap();
                let result = arguments(request).await;
                if len == INPUT_LIMIT {
                    assert_eq!(result.unwrap().0.len(), len);
                } else {
                    assert_eq!(result.unwrap_err().0, StatusCode::PAYLOAD_TOO_LARGE);
                }
            }
            for (uri, headers, body, status) in [
                ("/", 0, b"{}".as_slice(), 415),
                ("/", 2, b"{}", 415),
                ("/?input=%7B%7D", 1, b"{}", 400),
                ("/", 1, b"{", 400),
                ("/", 1, b"{\"key\":\"\xff\"}", 400),
                ("/", 1, b"[]", 400),
            ] {
                let mut request = Request::post(uri);
                for _ in 0..headers {
                    request = request.header("content-type", "application/json");
                }
                assert_eq!(
                    arguments(request.body(Body::from(body)).unwrap())
                        .await
                        .unwrap_err()
                        .0
                        .as_u16(),
                    status
                );
            }
            assert_eq!(
                arguments(Request::delete("/").body(Body::empty()).unwrap())
                    .await
                    .unwrap()
                    .0,
                "{}"
            );
        }
    }
}
mod openapi;
mod response {
    use axum::{
        body::{Body, to_bytes},
        http::{StatusCode, header},
        response::{IntoResponse, Response},
    };
    use luminovia_domain::problem::{ApiError, PROBLEM_JSON};

    const ERROR_LIMIT: usize = 16 * 1024;

    /// Translate the existing session-scoped finance response to the portal alias
    /// contract, dropping upstream headers and all provider diagnostic text.
    pub(super) async fn translate(response: Response, request_id: u64) -> Response {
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
            .map(str::trim)
            .is_some_and(|value| {
                value.eq_ignore_ascii_case("application/json")
                    || value.eq_ignore_ascii_case(PROBLEM_JSON)
            });
        if !content_type {
            return failure(StatusCode::BAD_GATEWAY, None, request_id);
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
            return failure(status, Some("authentication_required"), request_id);
        }
        // A large or malformed diagnostic must not turn a denial into a retryable 502.
        let code = to_bytes(response.into_body(), ERROR_LIMIT)
            .await
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|value| value.get("code")?.as_str().map(str::to_owned))
            .filter(|code| valid_code(code));
        let status =
            if status == StatusCode::INTERNAL_SERVER_ERROR && code.as_deref() == Some("40001") {
                StatusCode::CONFLICT
            } else {
                status
            };
        let slug = code.as_deref().unwrap_or("request_rejected");
        ApiError::from_slug(status, slug)
            .with_request_id(request_id)
            .into_response()
    }

    fn failure(status: StatusCode, code: Option<&str>, request_id: u64) -> Response {
        ApiError::from_slug(status, code.unwrap_or("upstream_unavailable"))
            .with_request_id(request_id)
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

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::json;

        #[tokio::test]
        async fn errors_keep_status_without_provider_details_or_headers() {
            let oversized = json!({"code":"42501", "details":"x".repeat(ERROR_LIMIT)}).to_string();
            for (content_type, status, data, expected, expected_slug, expected_type) in [
                (
                    "application/json; charset=utf-8",
                    403,
                    oversized.as_str(),
                    403,
                    "request_rejected",
                    "urn:luminovia:problem:request-rejected",
                ),
                (
                    PROBLEM_JSON,
                    403,
                    "invalid",
                    403,
                    "request_rejected",
                    "urn:luminovia:problem:request-rejected",
                ),
                (
                    "application/json; charset=utf-8",
                    400,
                    r#"{"code":"private"}"#,
                    400,
                    "request_rejected",
                    "urn:luminovia:problem:request-rejected",
                ),
                (
                    PROBLEM_JSON,
                    500,
                    r#"{"code":"40001","hint":"private"}"#,
                    409,
                    "40001",
                    "urn:luminovia:problem:40001",
                ),
                (
                    "application/problem+json; charset=utf-8",
                    400,
                    r#"{"code":"PGRST100","details":"private"}"#,
                    400,
                    "PGRST100",
                    "urn:luminovia:problem:pgrst100",
                ),
                (
                    "application/json; charset=utf-8",
                    401,
                    r#"{"code":"42501"}"#,
                    401,
                    "authentication_required",
                    "urn:luminovia:problem:authentication-required",
                ),
            ] {
                let upstream = Response::builder()
                    .status(status)
                    .header(header::CONTENT_TYPE, content_type)
                    .header(header::SET_COOKIE, "private")
                    .body(Body::from(data.to_owned()))
                    .unwrap();
                let result = translate(upstream, 77).await;
                assert_eq!(result.status().as_u16(), expected);
                assert_eq!(result.headers()[header::CONTENT_TYPE], PROBLEM_JSON);
                assert_eq!(result.headers()["x-request-id"], "77");
                assert!(!result.headers().contains_key(header::SET_COOKIE));
                let bytes = to_bytes(result.into_body(), 1024).await.unwrap();
                let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(body["status"], expected);
                assert_eq!(body["type"], expected_type);
                assert_eq!(body["detail"], expected_slug);
                assert_eq!(body["error"], expected_slug);
                assert_eq!(body["code"], expected_slug);
                assert_eq!(body["message"], expected_slug);
                assert_eq!(body["request_id"], 77);
                assert_eq!(body["instance"], "urn:luminovia:request:77");
                assert!(body.get("details").is_none());
                assert!(body.get("hint").is_none());
            }
        }
    }
}
mod token {
    use axum::{
        body::Body,
        http::{HeaderValue, StatusCode, header},
        response::{IntoResponse, Response},
    };
    use luminovia_db::invoice_repository::InvoiceRepository;
    use luminovia_domain::problem::ApiError;
    use serde_json::Value;
    use sha2::{Digest, Sha256};

    pub(super) fn credential(value: &HeaderValue) -> Option<(String, String)> {
        let value = value.to_str().ok()?;
        let token = value.strip_prefix("Bearer lvp_")?;
        let (id, secret) = token.split_once('_')?;
        if !luminovia_domain::identifiers::is_uuid_lower(id)
            || secret.len() != 64
            || !secret
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return None;
        }
        let digest = luminovia_domain::hex::encode_lower(&Sha256::digest(secret.as_bytes()));
        Some((id.to_owned(), digest))
    }

    pub(super) async fn execute(
        repository: InvoiceRepository,
        tenant: String,
        credential: (String, String),
        operation: String,
        fields: Value,
        request_id: u64,
    ) -> Response {
        if !matches!(
            operation.as_str(),
            "token_planning_targets" | "token_planning_plan"
        ) {
            return error(StatusCode::BAD_REQUEST, "invalid_request", request_id);
        }
        let Ok(payload) = repository
            .execute_portal_token(&tenant, credential, operation, fields)
            .await
        else {
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "service_unavailable",
                request_id,
            );
        };
        let Some(object) = payload.as_object() else {
            return error(StatusCode::BAD_GATEWAY, "upstream_unavailable", request_id);
        };
        if let Some(code) = object.get("error") {
            let Some(code) = code
                .as_str()
                .filter(|code| super::response::valid_code(code))
            else {
                return error(StatusCode::BAD_GATEWAY, "upstream_unavailable", request_id);
            };
            let status = error_status(code);
            let mut err = ApiError::from_slug(status, code).with_request_id(request_id);
            if status == StatusCode::TOO_MANY_REQUESTS {
                err = err.with_header(header::RETRY_AFTER, HeaderValue::from_static("60"));
            }
            return err.into_response();
        }
        json_response(StatusCode::OK, payload)
    }

    fn error_status(code: &str) -> StatusCode {
        if code.len() == 5
            && code.starts_with("PT")
            && code[2..].bytes().all(|byte| byte.is_ascii_digit())
            && let Ok(status) = code[2..].parse::<u16>()
            && (400..=599).contains(&status)
        {
            return StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        }
        match code {
            "42501" => StatusCode::FORBIDDEN,
            "P0002" => StatusCode::NOT_FOUND,
            "40001" | "23505" => StatusCode::CONFLICT,
            _ if code.starts_with("22") || code.starts_with("23") => StatusCode::BAD_REQUEST,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn error(status: StatusCode, code: &'static str, request_id: u64) -> Response {
        ApiError::from_slug(status, code)
            .with_request_id(request_id)
            .into_response()
    }

    fn json_response(status: StatusCode, value: Value) -> Response {
        let mut response = Response::new(Body::from(value.to_string()));
        *response.status_mut() = status;
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
        response
    }
}
use super::repository::DashboardRepository;
use luminovia_db::invoice_repository::InvoiceRepository;
use luminovia_domain::problem::ApiError;
use std::sync::Arc;
struct Gateway {
    allowed: HeaderValue,
    repository: InvoiceRepository,
    dashboard: DashboardRepository,
    tenant: String,
    capacity: Arc<tokio::sync::Semaphore>,
    sse_hub: Arc<SseHub>,
}

const ACCOUNTS_OPENAPI: &str = "/functions/v1/accounts/openapi.json";

use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use luminovia_db::portal_route::validate_arguments;

pub(crate) fn configured(
    app: Router,
    repository: Option<InvoiceRepository>,
    dashboard: Option<DashboardRepository>,
    sse_hub: Arc<SseHub>,
) -> Result<Router, &'static str> {
    let Some(value) = std::env::var_os("LUMINOVIA_PORTAL_ORIGIN") else {
        if std::env::var_os("LUMINOVIA_PORTAL_INSTALLATION_ID").is_some() {
            return Err("Missing portal origin");
        }
        return Ok(app);
    };
    let invalid = "Invalid portal origin";
    let origin = value.to_str().ok_or(invalid)?;
    let url = luminovia_auth::account_auth::endpoint(origin).ok_or(invalid)?;
    if url.origin().ascii_serialization() != origin {
        return Err(invalid);
    }
    let allowed = HeaderValue::from_str(origin).map_err(|_| invalid)?;
    let invalid = "Invalid portal installation";
    let tenant = std::env::var("LUMINOVIA_PORTAL_INSTALLATION_ID").map_err(|_| invalid)?;
    if !luminovia_domain::identifiers::is_uuid_lower(&tenant) {
        return Err(invalid);
    }
    let gateway = Arc::new(Gateway {
        allowed,
        repository: repository.ok_or(invalid)?,
        dashboard: dashboard.ok_or(invalid)?,
        tenant,
        capacity: Arc::new(tokio::sync::Semaphore::new(super::IN_FLIGHT)),
        sse_hub,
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
    let request_id = crate::server::request_id_or_next(request.extensions());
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
    let mut result = match dispatch(request, next, gateway, &mut headers, request_id).await {
        Ok(response) => response,
        Err((status, error)) => ApiError::from_slug(status, error)
            .with_request_id(request_id)
            .into_response(),
    };
    headers.insert("x-request-id", HeaderValue::from(request_id));
    result.headers_mut().extend(headers);
    result
}

fn apply_cors(
    request_headers: &HeaderMap,
    allowed: &HeaderValue,
    headers: &mut HeaderMap,
) -> Result<(), Failure> {
    let mut origins = request_headers.get_all(header::ORIGIN).iter();
    if let Some(value) = origins.next() {
        if value != allowed || origins.next().is_some() {
            return Err((StatusCode::FORBIDDEN, "origin_not_allowed"));
        }
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, allowed.clone());
        headers.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static(
                "Allow, X-Request-Id, X-Certificate-Verify-Token, Content-Disposition, X-RateLimit-Limit, X-RateLimit-Remaining, X-RateLimit-Reset",
            ),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("authorization,apikey,content-type,x-client-info"),
        );
    }
    Ok(())
}

async fn dispatch(
    request: Request,
    next: Next,
    gateway: Arc<Gateway>,
    headers: &mut HeaderMap,
    request_id: u64,
) -> Result<Response, Failure> {
    let origin = request.headers().contains_key(header::ORIGIN);
    apply_cors(request.headers(), &gateway.allowed, headers)?;
    let uri = request.uri().clone();
    if uri.path() == ACCOUNTS_OPENAPI {
        return openapi::dispatch(request, gateway, next, headers, request_id).await;
    }
    if uri.path().starts_with(accounts::PREFIX) {
        return accounts::dispatch(request, next, headers, request_id).await;
    }
    if uri.path() == EVENTS_PATH {
        return events::dispatch(
            request,
            &gateway.dashboard,
            Arc::clone(&gateway.sse_hub),
            headers,
        )
        .await;
    }
    if finance_docs::handles(uri.path()) {
        return finance_docs::dispatch(
            request,
            next,
            &gateway.dashboard,
            &gateway.allowed,
            headers,
            request_id,
        )
        .await;
    }
    if platform_compliance::handles(uri.path()) {
        return platform_compliance::dispatch(
            request,
            next,
            platform_compliance::ComplianceContext {
                repository: &gateway.repository,
                dashboard: &gateway.dashboard,
                allowed_origin: &gateway.allowed,
                sse_hub: Arc::clone(&gateway.sse_hub),
                read_cache: super::read_cache::active_read_cache(),
            },
            headers,
            request_id,
        )
        .await;
    }
    let Some(route) = decision::resolve(uri.path(), request.method().as_str(), origin, headers)?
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
    let portal_timeout = crate::server::PORTAL_API_TIMEOUT;
    let (body, fields) = tokio::time::timeout(portal_timeout, input::arguments(request))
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
        let span = tracing::Span::current();
        return tokio::spawn(tracing::Instrument::instrument(
            async move {
                let _permit = permit;
                tokio::time::timeout(
                    portal_timeout,
                    token::execute(
                        gateway.repository.clone(),
                        gateway.tenant.clone(),
                        credential,
                        operation,
                        fields,
                        request_id,
                    ),
                )
                .await
            },
            span,
        ))
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"));
    }
    drop(fields);
    let response = forward(next, operation, auth, body, read, request_id, true).await?;
    Ok(response::translate(response, request_id).await)
}

// Both alias families use the same bearer authentication and scoped RPC router.
async fn forward(
    next: Next,
    operation: &str,
    auth: HeaderValue,
    body: impl Into<Body>,
    read: bool,
    request_id: u64,
    portal_api: bool,
) -> Result<Response, Failure> {
    let mut rpc = axum::http::Request::post(format!("/rest/v1/rpc/{operation}"))
        .header(header::AUTHORIZATION, auth)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.into())
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    rpc.extensions_mut()
        .insert(crate::server::RequestId(request_id));
    if portal_api {
        rpc.extensions_mut().insert(crate::server::PortalApiRequest);
    }
    // A disconnected client must not cancel an admitted write mid-receipt.
    let response = if read {
        next.run(rpc).await
    } else {
        let span = tracing::Span::current();
        tokio::spawn(tracing::Instrument::instrument(next.run(rpc), span))
            .await
            .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?
    };
    Ok(response)
}
