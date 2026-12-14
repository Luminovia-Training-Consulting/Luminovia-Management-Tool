use super::{dispatch::Worker, login_auth::Auth};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::Response,
};
use http_body_util::{BodyExt, Limited};
use hyper::{Request, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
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
    if request.uri().path() != "/functions/v1/human-login" {
        return empty_response(StatusCode::NOT_FOUND, HeaderMap::new());
    }
    let headers = request.headers();
    let origin_present = headers.contains_key("origin");
    let origin = single_header(headers, "origin")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let allowed_origin = origin
        .as_deref()
        .filter(|value| *value == auth.origin())
        .map(str::to_owned);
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
    if let Some(origin) = allowed_origin.as_deref() {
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
        .and_then(|value| value.to_str().ok())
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
    let reserve =
        serde_json::to_vec(&json!({"identifier":identifier,"password_length":password_length}));
    let Ok(reserve) = reserve else {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error":"login_unavailable"}),
            response_headers,
        );
    };
    let reserved = match worker.call("reserve_human_login", &reserve).await {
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
    let session = match auth.sign_in(email, &password).await {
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
    let active = serde_json::to_vec(&json!({"p_user_id":session.user_id}));
    let is_active = match active {
        Ok(body) => match worker.call("human_login_profile_active", &body).await {
            Ok(Value::Bool(active)) => active,
            Err(_) => {
                return json_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    json!({"error":"login_unavailable"}),
                    response_headers,
                );
            }
            _ => false,
        },
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error":"login_unavailable"}),
                response_headers,
            );
        }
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

fn single_header<'a>(headers: &'a HeaderMap, name: &'static str) -> Option<&'a HeaderValue> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    values.next().is_none().then_some(value)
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
