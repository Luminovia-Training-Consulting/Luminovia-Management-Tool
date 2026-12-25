//! Caller authenticated account deletion HTTP adapter.
use super::http_common::{self, bearer_token, is_json_content_type, is_uuid, single_header};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use luminovia_domain::problem::ApiError;
use reqwest::Url;
use serde_json::{Value, json};
use std::{io, sync::Arc};
use tokio::net::UnixStream;
use zeroize::Zeroizing;

const PREFIX: &str = "/functions/v1/accounts/v1/deletions/";
const MAX_BODY: usize = 16 * 1024;

pub(super) struct Service {
    pub(super) templates_only: bool,
    pub(super) accounts: bool,
    pub(super) root: Url,
    pub(super) key: Zeroizing<String>,
}

pub(super) async fn serve(stream: UnixStream, service: Arc<Service>) {
    let adapter = service_fn(move |request| {
        let service = service.clone();
        async move { Ok::<_, io::Error>(handle(service.as_ref(), request).await) }
    });
    let mut connection = http1::Builder::new();
    connection.keep_alive(false);
    connection.max_buf_size(32_768);
    let _ = connection
        .serve_connection(TokioIo::new(stream), adapter)
        .await;
}

async fn handle(service: &Service, request: Request<Incoming>) -> Response<Full<Bytes>> {
    let (parts, body) = request.into_parts();
    let uri = &parts.uri;
    let method = parts.method.as_str();
    if uri.scheme().is_some()
        || uri.authority().is_some()
        || uri.path().len() > 256
        || uri.query().is_some_and(|query| query.len() > 8192)
        || uri.path().contains('%')
        || uri.path().contains('\\')
        || http_common::invalid_transport_headers(&parts.headers)
    {
        return reply(StatusCode::BAD_REQUEST, "invalid_request", None);
    }
    let Some(path) = uri.path().strip_prefix(PREFIX) else {
        return reply(StatusCode::NOT_FOUND, "not_found", None);
    };
    let origin = single_header(&parts.headers, header::ORIGIN.as_str());
    let expected_origin = service.root.origin().ascii_serialization();
    if parts.headers.contains_key(header::ORIGIN) && origin.is_none() {
        return reply(StatusCode::FORBIDDEN, "origin_not_allowed", None);
    }
    if origin.is_some_and(|origin| origin != expected_origin) {
        return reply(StatusCode::FORBIDDEN, "origin_not_allowed", None);
    }
    let mut cors = origin
        .map(|origin| http_common::cors_headers(origin, "GET, POST, DELETE, OPTIONS", None))
        .unwrap_or_default();
    if method == "OPTIONS" {
        return response(StatusCode::NO_CONTENT, Bytes::new(), cors);
    }
    let Some(token) = bearer_token(&parts.headers) else {
        return error_response(StatusCode::UNAUTHORIZED, "authentication_required", cors);
    };

    match service.operation(token, "account_me", &json!({})).await {
        Ok(value) if value.get("authenticated") == Some(&Value::Bool(true)) => {}
        Err(401 | 403) | Ok(_) => {
            return error_response(StatusCode::UNAUTHORIZED, "authentication_required", cors);
        }
        Err(_) => {
            return error_response(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable", cors);
        }
    }
    if !valid_path(path) {
        return error_response(StatusCode::NOT_FOUND, "not_found", cors);
    }
    if !matches!(method, "GET" | "POST" | "DELETE") {
        cors.insert(
            header::ALLOW,
            HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
        );
        return error_response(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", cors);
    }
    let input = if matches!(method, "POST" | "DELETE") {
        if !is_json_content_type(&parts.headers) {
            return error_response(StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required", cors);
        }
        match read_json(body).await {
            Ok(value) if value.is_object() => value,
            Err(ReadError::TooLarge) => {
                return error_response(StatusCode::PAYLOAD_TOO_LARGE, "request_too_large", cors);
            }
            _ => {
                return error_response(StatusCode::BAD_REQUEST, "invalid_request", cors);
            }
        }
    } else {
        Value::Null
    };
    let (status, data) = super::deletion_flow::handle(
        service,
        token,
        method,
        path,
        uri.query().unwrap_or_default(),
        &input,
    )
    .await;
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    if (status.is_client_error() || status.is_server_error())
        && data.as_object().is_some_and(|obj| obj.len() == 1)
        && let Some(slug) = data.get("error").and_then(Value::as_str)
    {
        return error_response(status, slug, cors);
    }
    json_response(status, data, cors)
}

enum ReadError {
    Invalid,
    TooLarge,
}
async fn read_json(body: Incoming) -> Result<Value, ReadError> {
    let bytes = Limited::new(body, MAX_BODY)
        .collect()
        .await
        .map_err(|error| {
            if error.is::<http_body_util::LengthLimitError>() {
                ReadError::TooLarge
            } else {
                ReadError::Invalid
            }
        })?
        .to_bytes();
    serde_json::from_slice(&bytes).map_err(|_| ReadError::Invalid)
}

fn valid_path(path: &str) -> bool {
    matches!(
        path,
        "access" | "operations" | "resources" | "preview" | "confirm"
    ) || path.strip_prefix("operations/").is_some_and(is_uuid)
}

fn json_response(
    status: StatusCode,
    value: Value,
    mut headers: HeaderMap,
) -> Response<Full<Bytes>> {
    let Ok(bytes) = serde_json::to_vec(&value) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "service_unavailable",
            headers,
        );
    };
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response(status, Bytes::from(bytes), headers)
}
fn error_response(status: StatusCode, slug: &str, mut headers: HeaderMap) -> Response<Full<Bytes>> {
    http_common::secure_headers(&mut headers, None);
    http_common::problem_full_response(&ApiError::from_slug(status, slug), headers)
}
fn response(status: StatusCode, body: Bytes, mut headers: HeaderMap) -> Response<Full<Bytes>> {
    http_common::secure_headers(&mut headers, None);
    http_common::full_response(status, body, headers)
}
fn reply(status: StatusCode, slug: &str, headers: Option<HeaderMap>) -> Response<Full<Bytes>> {
    error_response(status, slug, headers.unwrap_or_default())
}
