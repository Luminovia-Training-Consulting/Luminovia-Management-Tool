//! Caller authenticated account deletion HTTP adapter.
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use reqwest::{Client, Url};
use serde_json::{Value, json};
use std::{io, sync::Arc};
use tokio::net::UnixStream;
use zeroize::Zeroizing;

const PREFIX: &str = "/functions/v1/accounts/v1/deletions/";
const MAX_BODY: usize = 16 * 1024;
const MAX_TOKEN: usize = 16 * 1024;

pub(super) struct Service {
    pub(super) root: Url,
    pub(super) client: Client,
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
    let uri = request.uri();
    let path_owned = uri.path().to_owned();
    let query_owned = uri.query().unwrap_or("").to_owned();
    let method = request.method().as_str().to_owned();
    if uri.scheme().is_some()
        || uri.authority().is_some()
        || uri.path().len() > 256
        || uri.query().is_some_and(|query| query.len() > 8192)
        || uri.path().contains('%')
        || uri.path().contains('\\')
        || [
            header::ORIGIN,
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::CONTENT_ENCODING,
        ]
        .iter()
        .any(|name| request.headers().get_all(name).iter().nth(1).is_some())
        || request.headers().contains_key(header::CONTENT_ENCODING)
    {
        return reply(
            StatusCode::BAD_REQUEST,
            json!({"error":"invalid_request"}),
            None,
        );
    }
    let Some(path) = path_owned.strip_prefix(PREFIX) else {
        return reply(StatusCode::NOT_FOUND, json!({"error":"not_found"}), None);
    };
    let origin = single_header(request.headers(), header::ORIGIN.as_str());
    let expected_origin = service.root.origin().ascii_serialization();
    if request.headers().contains_key(header::ORIGIN) && origin.is_none() {
        return reply(
            StatusCode::FORBIDDEN,
            json!({"error":"origin_not_allowed"}),
            None,
        );
    }
    if origin
        .as_deref()
        .is_some_and(|origin| origin != expected_origin)
    {
        return reply(
            StatusCode::FORBIDDEN,
            json!({"error":"origin_not_allowed"}),
            None,
        );
    }
    let mut cors = origin.as_deref().map(cors_headers).unwrap_or_default();
    if method == "OPTIONS" {
        return response(StatusCode::NO_CONTENT, Bytes::new(), cors);
    }
    let token = match single_header(request.headers(), header::AUTHORIZATION.as_str())
        .as_deref()
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| {
            !value.is_empty()
                && value.len() <= MAX_TOKEN
                && !value.starts_with("sb_secret_")
                && !value
                    .bytes()
                    .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
        }) {
        Some(token) => token.to_owned(),
        None => {
            return json_response(
                StatusCode::UNAUTHORIZED,
                json!({"error":"authentication_required"}),
                cors,
            );
        }
    };

    match service.rpc(&token, "account_me", &json!({})).await {
        Ok(value) if value.is_object() => {}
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
    if !matches!(method.as_str(), "GET" | "POST" | "DELETE") {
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
    let input = if matches!(method.as_str(), "POST" | "DELETE") {
        let is_json = single_header(request.headers(), header::CONTENT_TYPE.as_str())
            .and_then(|value| value.split(';').next().map(str::trim).map(str::to_owned))
            .is_some_and(|value| value.eq_ignore_ascii_case("application/json"));
        if !is_json {
            return json_response(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                json!({"error":"json_required"}),
                cors,
            );
        }
        match read_json(request.into_body()).await {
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
    let (status, data) =
        super::deletion_flow::handle(service, &token, &method, path, &query_owned, &input).await;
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
fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}
fn single_header(headers: &HeaderMap, name: &'static str) -> Option<String> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    value.to_str().ok().map(str::to_owned)
}
fn cors_headers(origin: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Ok(value) = HeaderValue::from_str(origin) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("authorization,apikey,content-type,x-client-info"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
    );
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    headers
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
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, private"),
    );
    headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    let mut result = Response::new(Full::new(body));
    *result.status_mut() = status;
    *result.headers_mut() = headers;
    result
}
fn reply(status: StatusCode, body: Value, headers: Option<HeaderMap>) -> Response<Full<Bytes>> {
    json_response(status, body, headers.unwrap_or_default())
}
