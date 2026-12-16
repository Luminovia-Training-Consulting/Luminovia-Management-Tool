use super::single_header;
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
        return empty_response(StatusCode::NOT_FOUND, HeaderMap::new());
    }
    let headers = request.headers();
    let origin_present = headers.contains_key("origin");
    let origin = single_header(headers, "origin");
    let allowed_origin = origin.filter(|value| *value == portal_origin);
    let mut response_headers = HeaderMap::new();
    response_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response_headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, private"),
    );
    response_headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    response_headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response_headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response_headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    if let Some(origin) = allowed_origin {
        if let Ok(value) = HeaderValue::from_str(origin) {
            response_headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
        }
        response_headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("authorization,apikey,content-type,x-client-info"),
        );
        response_headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("POST, OPTIONS"),
        );
    }
    let method = request.method().clone();
    if origin_present && allowed_origin.is_none() {
        return json_response(
            StatusCode::FORBIDDEN,
            json!({"error":FAILURE}),
            response_headers,
        );
    }
    if method == Method::OPTIONS {
        return empty_response(StatusCode::NO_CONTENT, response_headers);
    }
    if method != Method::POST {
        return json_response(
            StatusCode::METHOD_NOT_ALLOWED,
            json!({"error":"method_not_allowed"}),
            response_headers,
        );
    }
    let content_type = single_header(headers, "content-type")
        .and_then(|value| value.split(';').next())
        .map(str::trim)
        .unwrap_or_default();
    if !content_type.eq_ignore_ascii_case("application/json") {
        return json_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            json!({"error":"json_required"}),
            response_headers,
        );
    }
    let bytes = match Limited::new(request.into_body(), MAX_BODY).collect().await {
        Ok(body) => body.to_bytes(),
        Err(_) => {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({"error":"invalid_request"}),
                response_headers,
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
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"error":"invalid_request"}),
            response_headers,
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
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"error":"invalid_request"}),
            response_headers,
        );
    }
    let Some(attempt) = LoginAttempt::prepare(&identifier) else {
        return json_response(
            StatusCode::UNAUTHORIZED,
            json!({"error":FAILURE}),
            response_headers,
        );
    };
    let reserved = match reserve(attempt).await {
        Ok(value) => value,
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error":"login_unavailable"}),
                response_headers,
            );
        }
    };
    match reserved.get("status").and_then(Value::as_str) {
        Some("rate_limited") => {
            return json_response(
                StatusCode::TOO_MANY_REQUESTS,
                json!({"error":"rate_limited"}),
                response_headers,
            );
        }
        Some("ok") => {}
        _ => {
            return json_response(
                StatusCode::UNAUTHORIZED,
                json!({"error":FAILURE}),
                response_headers,
            );
        }
    }
    let Some(email) = reserved.get("identifier").and_then(Value::as_str) else {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error":"login_unavailable"}),
            response_headers,
        );
    };
    let session = match sign_in(email, &password).await {
        Ok(session) => session,
        Err(429) => {
            return json_response(
                StatusCode::TOO_MANY_REQUESTS,
                json!({"error":"rate_limited"}),
                response_headers,
            );
        }
        Err(401) => {
            return json_response(
                StatusCode::UNAUTHORIZED,
                json!({"error":FAILURE}),
                response_headers,
            );
        }
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error":"login_unavailable"}),
                response_headers,
            );
        }
    };
    drop(password);
    if session
        .user_id
        .parse::<luminovia_backend::identifiers::UserId>()
        .is_err()
    {
        return json_response(
            StatusCode::UNAUTHORIZED,
            json!({"error":FAILURE}),
            response_headers,
        );
    }
    let is_active = match active(session.user_id).await {
        Ok(Value::Bool(active)) => active,
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error":"login_unavailable"}),
                response_headers,
            );
        }
        _ => false,
    };
    if !is_active {
        return json_response(
            StatusCode::UNAUTHORIZED,
            json!({"error":FAILURE}),
            response_headers,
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

fn json_response(status: StatusCode, value: Value, mut headers: HeaderMap) -> Response<Body> {
    let mut response = Response::new(Body::from(value.to_string()));
    *response.status_mut() = status;
    *response.headers_mut() = std::mem::take(&mut headers);
    response
}

fn empty_response(status: StatusCode, headers: HeaderMap) -> Response<Body> {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    response
}

#[cfg(test)]
mod tests {
    use super::super::login_auth::Session;
    use super::*;
    const PORTAL: &str = "https://portal.example.invalid";
    const USER: &str = "e9c513d0-482c-45cb-aadf-a1185dd42fea";

    fn post(body: impl Into<Body>) -> Request<Body> {
        Request::post("/functions/v1/human-login")
            .header("content-type", "application/json; charset=utf-8")
            .header("origin", PORTAL)
            .body(body.into())
            .unwrap()
    }
    async fn result(response: Response<Body>, status: u16) -> Value {
        assert_eq!(response.status(), status);
        assert_eq!(response.headers()["cache-control"], "no-store, private");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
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
            assert_eq!(
                result(response, status).await,
                json!({"error":if status==403 || status==401 {FAILURE} else {"invalid_request"}})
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
            json!({"error":"method_not_allowed"})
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
            json!({"error":"json_required"})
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
                assert_eq!(body, json!({"error":error}));
            }
        }
    }
}
