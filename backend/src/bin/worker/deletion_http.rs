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
use reqwest::Url;
use serde_json::{Value, json};
use std::{io, sync::Arc};
use tokio::net::UnixStream;
use zeroize::Zeroizing;

const PREFIX: &str = "/functions/v1/accounts/v1/deletions/";
const MAX_BODY: usize = 16 * 1024;

pub(super) struct Service {
    pub(super) templates_only: bool,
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
        return reply(
            StatusCode::BAD_REQUEST,
            json!({"error":"invalid_request"}),
            None,
        );
    }
    let Some(path) = uri.path().strip_prefix(PREFIX) else {
        return reply(StatusCode::NOT_FOUND, json!({"error":"not_found"}), None);
    };
    let origin = single_header(&parts.headers, header::ORIGIN.as_str());
    let expected_origin = service.root.origin().ascii_serialization();
    if parts.headers.contains_key(header::ORIGIN) && origin.is_none() {
        return reply(
            StatusCode::FORBIDDEN,
            json!({"error":"origin_not_allowed"}),
            None,
        );
    }
    if origin.is_some_and(|origin| origin != expected_origin) {
        return reply(
            StatusCode::FORBIDDEN,
            json!({"error":"origin_not_allowed"}),
            None,
        );
    }
    let mut cors = origin
        .map(|origin| http_common::cors_headers(origin, "GET, POST, DELETE, OPTIONS", None))
        .unwrap_or_default();
    if method == "OPTIONS" {
        return response(StatusCode::NO_CONTENT, Bytes::new(), cors);
    }
    let Some(token) = bearer_token(&parts.headers) else {
        return json_response(
            StatusCode::UNAUTHORIZED,
            json!({"error":"authentication_required"}),
            cors,
        );
    };

    match service.operation(token, "account_me", &json!({})).await {
        Ok(value) if value.get("authenticated") == Some(&Value::Bool(true)) => {}
        Err(401 | 403) | Ok(_) => {
            return json_response(
                StatusCode::UNAUTHORIZED,
                json!({"error":"authentication_required"}),
                cors,
            );
        }
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error":"service_unavailable"}),
                cors,
            );
        }
    }
    if !valid_path(path) {
        return json_response(StatusCode::NOT_FOUND, json!({"error":"not_found"}), cors);
    }
    if !matches!(method, "GET" | "POST" | "DELETE") {
        cors.insert(
            header::ALLOW,
            HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
        );
        return json_response(
            StatusCode::METHOD_NOT_ALLOWED,
            json!({"error":"method_not_allowed"}),
            cors,
        );
    }
    let input = if matches!(method, "POST" | "DELETE") {
        if !is_json_content_type(&parts.headers) {
            return json_response(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                json!({"error":"json_required"}),
                cors,
            );
        }
        match read_json(body).await {
            Ok(value) if value.is_object() => value,
            Err(ReadError::TooLarge) => {
                return json_response(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    json!({"error":"request_too_large"}),
                    cors,
                );
            }
            _ => {
                return json_response(
                    StatusCode::BAD_REQUEST,
                    json!({"error":"invalid_request"}),
                    cors,
                );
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
    json_response(
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        data,
        cors,
    )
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
    let bytes = serde_json::to_vec(&value)
        .unwrap_or_else(|_| b"{\"error\":\"service_unavailable\"}".to_vec());
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response(status, Bytes::from(bytes), headers)
}
fn response(status: StatusCode, body: Bytes, mut headers: HeaderMap) -> Response<Full<Bytes>> {
    http_common::secure_headers(&mut headers, None);
    http_common::full_response(status, body, headers)
}
fn reply(status: StatusCode, body: Value, headers: Option<HeaderMap>) -> Response<Full<Bytes>> {
    json_response(status, body, headers.unwrap_or_default())
}
