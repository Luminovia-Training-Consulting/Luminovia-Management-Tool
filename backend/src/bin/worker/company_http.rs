use super::dispatch::Worker;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Bytes;
use hyper::{
    Request, Response, StatusCode,
    body::Incoming,
    header::{
        ALLOW, CACHE_CONTROL, CONTENT_TYPE, HeaderValue, RETRY_AFTER, X_CONTENT_TYPE_OPTIONS,
    },
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use luminovia_backend::invoice_repository::integration_worker::http::Envelope;
use serde_json::{Value, json};
use std::{io, sync::Arc};
use tokio::net::UnixStream;

const MAX_BODY: usize = 512;
const BASE: &str = "/functions/v1/company-integration";

pub(super) async fn serve(stream: UnixStream, worker: Arc<Worker>) {
    let service = service_fn(move |request| {
        let worker = worker.clone();
        async move { Ok::<_, io::Error>(handle(request, worker).await) }
    });
    let mut connection = http1::Builder::new();
    connection.keep_alive(false);
    let _ = connection
        .serve_connection(TokioIo::new(stream), service)
        .await;
}

async fn handle(request: Request<Incoming>, worker: Arc<Worker>) -> Response<Full<Bytes>> {
    let method = request.method().as_str().to_owned();
    let path = request.uri().path().to_owned();
    if request.uri().authority().is_some()
        || request.uri().scheme().is_some()
        || !matches!(
            path.strip_prefix(BASE),
            Some("" | "/participation" | "/enrolments")
        )
    {
        return unavailable(StatusCode::NOT_FOUND, "not_found");
    }
    let headers = request.headers();
    let origin = headers.contains_key("origin");
    let authorization = single_header(headers, "authorization").unwrap_or_default();
    let content_type = single_header(headers, "content-type").unwrap_or_default();
    let search = request
        .uri()
        .query()
        .map_or_else(String::new, |value| format!("?{value}"));
    let request_body = request.into_body();
    let body = if method == "POST" {
        match Limited::new(request_body, MAX_BODY).collect().await {
            Ok(collected) => String::from_utf8(collected.to_bytes().to_vec()).ok(),
            Err(_) => None,
        }
    } else {
        None
    };
    let request = Envelope {
        method,
        path,
        origin,
        authorization,
        search,
        content_type,
        body,
    };
    let Ok(data) = worker.company(request).await else {
        return unavailable(StatusCode::SERVICE_UNAVAILABLE, "integration_unavailable");
    };
    response(data)
}

fn single_header(headers: &hyper::HeaderMap, name: &'static str) -> Option<String> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    value.to_str().ok().map(str::to_owned)
}

fn response(data: Value) -> Response<Full<Bytes>> {
    let status = data["status"]
        .as_u64()
        .and_then(|v| u16::try_from(v).ok())
        .and_then(|n| StatusCode::from_u16(n).ok());
    let Some(status) =
        status.filter(|s| s.is_client_error() || s.is_server_error() || *s == StatusCode::OK)
    else {
        return unavailable(StatusCode::SERVICE_UNAVAILABLE, "integration_unavailable");
    };
    if !data["body"].is_object() {
        return unavailable(StatusCode::SERVICE_UNAVAILABLE, "integration_unavailable");
    }
    let mut reply = json_response(status, &data["body"]);
    if status == StatusCode::METHOD_NOT_ALLOWED {
        match data["allow"].as_str() {
            Some("POST") => reply
                .headers_mut()
                .insert(ALLOW, HeaderValue::from_static("POST")),
            Some("GET") => reply
                .headers_mut()
                .insert(ALLOW, HeaderValue::from_static("GET")),
            _ => return unavailable(StatusCode::SERVICE_UNAVAILABLE, "integration_unavailable"),
        };
    }
    if status == StatusCode::TOO_MANY_REQUESTS && data["retry_after"] == "60" {
        reply
            .headers_mut()
            .insert(RETRY_AFTER, HeaderValue::from_static("60"));
    }
    reply
}

fn unavailable(status: StatusCode, error: &str) -> Response<Full<Bytes>> {
    json_response(status, &json!({"error": error}))
}

fn json_response(status: StatusCode, value: &Value) -> Response<Full<Bytes>> {
    let mut reply = Response::new(Full::new(Bytes::from(value.to_string())));
    *reply.status_mut() = status;
    let headers = reply.headers_mut();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    reply
}
