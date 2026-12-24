use super::http_common::{self, is_json_content_type, single_header};
use super::{dispatch::Worker, login_auth::Auth};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::Response,
};
use http_body_util::{BodyExt, Limited};
use hyper::{Request, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use luminovia_backend::invoice_repository::entry_worker::LoginAttempt;
use serde_json::{Value, json};
use std::{io, sync::Arc};
use tokio::net::UnixStream;

const MAX_BODY: usize = 1024;
const FAILURE: &str = "invalid_credentials";

pub(super) async fn serve(stream: UnixStream, worker: Arc<Worker>, auth: Arc<Auth>) {
    let service = service_fn(move |request| {
        let worker = worker.clone();
        let auth = auth.clone();
        async move { Ok::<_, io::Error>(handle(request, worker, auth).await) }
    });
    let mut connection = http1::Builder::new();
    connection.keep_alive(false);
    let _ = connection
        .serve_connection(TokioIo::new(stream), service)
        .await;
}

async fn handle(
    request: Request<hyper::body::Incoming>,
    worker: Arc<Worker>,
    auth: Arc<Auth>,
) -> Response<Body> {
    respond(
        request.map(Body::new),
        auth.origin(),
        async |attempt| worker.reserve_login(attempt).await,
        async |email, password| auth.sign_in(email, password).await,
        async |id| worker.profile_active(id).await,
    )
    .await
}

async fn respond(
    request: Request<Body>,
    portal_origin: &str,
    reserve: impl AsyncFnOnce(LoginAttempt) -> super::dispatch::Reply,
    sign_in: impl AsyncFnOnce(&str, &str) -> Result<super::login_auth::Session, u16>,
    active: impl AsyncFnOnce(String) -> super::dispatch::Reply,
) -> Response<Body> {
    if request.uri().path() != "/functions/v1/human-login" {
        return http_common::body_response(StatusCode::NOT_FOUND, Body::empty(), HeaderMap::new());
    }
    let headers = request.headers();
    let origin_present = headers.contains_key("origin");
    let origin = single_header(headers, "origin");
    let allowed_origin = origin.filter(|value| *value == portal_origin);
    let mut response_headers = allowed_origin
        .map(|origin| http_common::cors_headers(origin, "POST, OPTIONS", None))
        .unwrap_or_default();
    http_common::secure_headers(&mut response_headers, None);
    response_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let method = request.method().clone();
    if origin_present && allowed_origin.is_none() {
        return http_common::secure_error(StatusCode::FORBIDDEN, FAILURE, Some(response_headers));
    }
    if method == Method::OPTIONS {
        return http_common::body_response(StatusCode::NO_CONTENT, Body::empty(), response_headers);
    }
    if method != Method::POST {
        return http_common::secure_error(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            Some(response_headers),
        );
    }
    if !is_json_content_type(headers) {
        return http_common::secure_error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "json_required",
            Some(response_headers),
        );
    }
    let bytes = match Limited::new(request.into_body(), MAX_BODY).collect().await {
        Ok(body) => body.to_bytes(),
        Err(_) => {
            return http_common::secure_error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                Some(response_headers),
            );
        }
    };
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Credentials {
        identifier: String,
        password: String,
    }
    let Ok(Credentials {
        identifier,
        password,
    }) = serde_json::from_slice::<Credentials>(&bytes)
    else {
        return http_common::secure_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            Some(response_headers),
        );
    };
    let password = zeroize::Zeroizing::new(password);
    drop(bytes);
    let password_length = password.encode_utf16().count();
    if !(1..=128).contains(&password_length)
        || password
            .chars()
            .any(|character| matches!(character as u32, 0..=0x1f | 0x7f))
    {
        return http_common::secure_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            Some(response_headers),
        );
    }
    let Some(attempt) = LoginAttempt::prepare(&identifier) else {
        return http_common::secure_error(
            StatusCode::UNAUTHORIZED,
            FAILURE,
            Some(response_headers),
        );
    };
    let reserved = match reserve(attempt).await {
        Ok(value) => value,
        Err(_) => {
            return http_common::secure_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "login_unavailable",
                Some(response_headers),
            );
        }
    };
    match reserved.get("status").and_then(Value::as_str) {
        Some("rate_limited") => {
            return http_common::secure_error(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                Some(response_headers),
            );
        }
        Some("ok") => {}
        _ => {
            return http_common::secure_error(
                StatusCode::UNAUTHORIZED,
                FAILURE,
                Some(response_headers),
            );
        }
    }
    let Some(email) = reserved.get("identifier").and_then(Value::as_str) else {
        return http_common::secure_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "login_unavailable",
            Some(response_headers),
        );
    };
    let session = match sign_in(email, &password).await {
        Ok(session) => session,
        Err(429) => {
            return http_common::secure_error(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                Some(response_headers),
            );
        }
        Err(401) => {
            return http_common::secure_error(
                StatusCode::UNAUTHORIZED,
                FAILURE,
                Some(response_headers),
            );
        }
        Err(_) => {
            return http_common::secure_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "login_unavailable",
                Some(response_headers),
            );
        }
    };
    drop(password);
    if session
        .user_id
        .parse::<luminovia_backend::identifiers::UserId>()
        .is_err()
    {
        return http_common::secure_error(
            StatusCode::UNAUTHORIZED,
            FAILURE,
            Some(response_headers),
        );
    }
    let is_active = match active(session.user_id).await {
        Ok(Value::Bool(active)) => active,
        Err(_) => {
            return http_common::secure_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "login_unavailable",
                Some(response_headers),
            );
        }
        _ => false,
    };
    if !is_active {
        return http_common::secure_error(
            StatusCode::UNAUTHORIZED,
            FAILURE,
            Some(response_headers),
        );
    }
    json_response(
        StatusCode::OK,
        json!({
            "access_token":session.access_token,
            "refresh_token":session.refresh_token,
            "expires_in":session.expires_in,
            "token_type":"bearer"
        }),
        response_headers,
    )
}

fn json_response(status: StatusCode, value: Value, headers: HeaderMap) -> Response<Body> {
    http_common::body_response(status, Body::from(value.to_string()), headers)
}

#[cfg(test)]
mod tests {
    use super::super::login_auth::Session;
    use super::*;
    use luminovia_backend::problem::PROBLEM_JSON;
    const PORTAL: &str = "https://portal.example.invalid";
    const USER: &str = "e9c513d0-482c-45cb-aadf-a1185dd42fea";

    fn post(body: impl Into<Body>) -> Request<Body> {
        Request::post("/functions/v1/human-login")
            .header("content-type", "application/json; charset=utf-8")
            .header("origin", PORTAL)
            .body(body.into())
            .unwrap()
    }
    fn expected_problem(status: u16, slug: &str) -> Value {
        json!({
            "type": format!("urn:luminovia:problem:{}", slug.replace('_', "-")),
            "title": StatusCode::from_u16(status).unwrap().canonical_reason().unwrap(),
            "status": status,
            "detail": slug,
            "error": slug,
            "code": slug,
            "message": slug,
        })
    }
    async fn result(response: Response<Body>, status: u16) -> Value {
        assert_eq!(response.status(), status);
        assert_eq!(response.headers()["cache-control"], "no-store, private");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            if status >= 400 {
                PROBLEM_JSON
            } else {
                "application/json"
            }
        );
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
    }
    #[tokio::test]
    async fn invalid_requests_never_reserve_or_authenticate() {
        let mut foreign = post("{}");
        foreign
            .headers_mut()
            .insert("origin", HeaderValue::from_static("https://other.invalid"));
        let mut duplicate = post("{}");
        duplicate
            .headers_mut()
            .append("origin", HeaderValue::from_static(PORTAL));
        for (request, status) in [
            (
                post(r#"{"identifier":"missing.alias","password":"Valid42!"}"#),
                401,
            ),
            (foreign, 403),
            (duplicate, 403),
            (post("{"), 400),
            (post("x".repeat(MAX_BODY + 1)), 400),
            (
                post(r#"{"identifier":"a","password":"x","extra":true}"#),
                400,
            ),
            (post(r#"{"identifier":"a","password":"x\n"}"#), 400),
        ] {
            let response = respond(
                request,
                PORTAL,
                async |_| panic!("reservation"),
                async |_, _| panic!("auth"),
                async |_| panic!("profile"),
            )
            .await;
            if status == 403 {
                assert!(
                    !response
                        .headers()
                        .contains_key("access-control-allow-origin")
                );
            }
            let expected = if status == 403 || status == 401 {
                FAILURE
            } else {
                "invalid_request"
            };
            assert_eq!(
                result(response, status).await,
                expected_problem(status, expected)
            );
        }
    }

    #[tokio::test]
    async fn legacy_method_and_json_content_type_contract() {
        let response = respond(
            Request::get("/functions/v1/human-login")
                .body(Body::empty())
                .unwrap(),
            PORTAL,
            async |_| panic!("reservation"),
            async |_, _| panic!("auth"),
            async |_| panic!("profile"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            result(response, 405).await,
            expected_problem(405, "method_not_allowed")
        );

        let mut request = post(r#"{"identifier":"x","password":"x"}"#);
        request
            .headers_mut()
            .insert("content-type", HeaderValue::from_static("text/plain"));
        let response = respond(
            request,
            PORTAL,
            async |_| panic!("reservation"),
            async |_, _| panic!("auth"),
            async |_| panic!("profile"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(
            result(response, 415).await,
            expected_problem(415, "json_required")
        );

        let mut options = Request::options("/functions/v1/human-login")
            .body(Body::empty())
            .unwrap();
        options
            .headers_mut()
            .insert("origin", HeaderValue::from_static(PORTAL));
        let response = respond(
            options,
            PORTAL,
            async |_| panic!("reservation"),
            async |_, _| panic!("auth"),
            async |_| panic!("profile"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert!(
            response
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn login_limits_and_profile_failures_are_private() {
        for (reservation, auth_error, profile, status, error) in [
            ("invalid_credentials", 0, Ok(false), 401, FAILURE),
            ("rate_limited", 0, Ok(false), 429, "rate_limited"),
            ("ok", 401, Ok(false), 401, FAILURE),
            ("ok", 429, Ok(false), 429, "rate_limited"),
            ("ok", 503, Ok(false), 503, "login_unavailable"),
            (
                "ok",
                0,
                Err("private database detail"),
                503,
                "login_unavailable",
            ),
            ("ok", 0, Ok(false), 401, FAILURE),
            ("ok", 0, Ok(true), 200, ""),
        ] {
            let request = post(r#"{"identifier":" LEAD@EXAMPLE.INVALID ","password":"Valid42!"}"#);
            let response = respond(
                request,
                PORTAL,
                async |_| Ok(json!({"status":reservation,"identifier":"lead@example.invalid"})),
                async |email, password| {
                    assert_eq!(reservation, "ok");
                    assert_eq!((email, password), ("lead@example.invalid", "Valid42!"));
                    if auth_error != 0 {
                        return Err(auth_error);
                    }
                    Ok(Session {
                        user_id: USER.into(),
                        access_token: "access".into(),
                        refresh_token: "refresh".into(),
                        expires_in: 3600,
                    })
                },
                async |id| {
                    assert_eq!(auth_error, 0);
                    assert_eq!(id, USER);
                    profile.map(Value::Bool)
                },
            )
            .await;
            assert_eq!(response.headers()["access-control-allow-origin"], PORTAL);
            assert_eq!(
                response.headers()["access-control-allow-headers"],
                "authorization,apikey,content-type,x-client-info"
            );
            let body = result(response, status).await;
            if status == 200 {
                assert_eq!(
                    body,
                    json!({"access_token":"access","refresh_token":"refresh","expires_in":3600,"token_type":"bearer"})
                );
            } else {
                assert_eq!(body, expected_problem(status, error));
            }
        }
    }
}
