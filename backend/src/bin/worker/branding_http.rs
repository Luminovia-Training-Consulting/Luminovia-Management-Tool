//! Caller-authenticated HTTP adapter for academy branding uploads.
use super::dispatch::Worker;
use super::document_http::{cors_headers, error, response, secure_headers, single_header};
use axum::{
    body::Body,
    http::{HeaderValue, StatusCode, header},
    response::Response,
};
use hyper::{Request, body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use reqwest::{Client, Url};
use serde_json::json;
use std::sync::Arc;
use tokio::net::UnixStream;

const ROUTE: &str = "/functions/v1/files";

pub(super) struct Service {
    pub(super) worker: Arc<Worker>,
    pub(super) root: Url,
    pub(super) client: Client,
}

impl Service {
    pub(super) fn load(worker: Arc<Worker>) -> Result<Self, &'static str> {
        let origin = std::env::var("LUMINOVIA_BRANDING_ORIGIN")
            .map_err(|_| "branding origin unavailable")?;
        let (root, client) = super::site::connect(&origin)?;
        Ok(Self {
            worker,
            root,
            client,
        })
    }
    fn origin(&self) -> String {
        self.root.origin().ascii_serialization()
    }
}

pub(super) async fn serve(stream: UnixStream, service: Arc<Service>) {
    let service_fn = service_fn(move |request| {
        let service = service.clone();
        async move { Ok::<_, std::io::Error>(handle(service.as_ref(), request).await) }
    });
    let _ = http1::Builder::new()
        .keep_alive(false)
        .max_buf_size(32_768)
        .serve_connection(TokioIo::new(stream), service_fn)
        .await;
}

async fn handle(service: &Service, request: Request<Incoming>) -> Response {
    let uri = request.uri();
    if uri.path() != ROUTE || uri.scheme().is_some() || uri.authority().is_some() {
        return error(StatusCode::NOT_FOUND, "not_found", None);
    }
    let headers = request.headers();
    if [
        header::ORIGIN,
        header::AUTHORIZATION,
        header::CONTENT_TYPE,
        header::CONTENT_ENCODING,
    ]
    .iter()
    .any(|name| headers.get_all(name).iter().nth(1).is_some())
        || headers.contains_key(header::CONTENT_ENCODING)
    {
        return error(StatusCode::BAD_REQUEST, "invalid_request", None);
    }
    let expected_origin = service.origin();
    let origin = single_header(headers, header::ORIGIN.as_str());
    if origin.as_deref() != Some(expected_origin.as_str()) {
        return error(StatusCode::FORBIDDEN, "origin_not_allowed", None);
    }
    let mut cors = cors_headers(&expected_origin);
    match request.method().as_str() {
        "OPTIONS" => return response(StatusCode::NO_CONTENT, Body::empty(), cors),
        "POST" => {}
        _ => {
            cors.insert(header::ALLOW, HeaderValue::from_static("POST, OPTIONS"));
            return error(
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                Some(cors),
            );
        }
    }
    let token = single_header(headers, header::AUTHORIZATION.as_str())
        .as_deref()
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| {
            !v.is_empty()
                && v.len() <= 16 * 1024
                && !v.starts_with("sb_secret_")
                && !v
                    .bytes()
                    .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        })
        .map(str::to_owned);
    let Some(token) = token else {
        return error(
            StatusCode::UNAUTHORIZED,
            "authentication_required",
            Some(cors),
        );
    };
    let content_type = single_header(headers, header::CONTENT_TYPE.as_str()).unwrap_or_default();
    if content_type.len() > 256 {
        return error(StatusCode::BAD_REQUEST, "invalid_request", Some(cors));
    }
    let query = uri.query().unwrap_or_default();
    if query.len() > 256 {
        return error(StatusCode::BAD_REQUEST, "invalid_request", Some(cors));
    }
    let query: Vec<_> = form_urlencoded::parse(query.as_bytes()).collect();
    let mode = query
        .iter()
        .find(|(key, _)| key == "mode")
        .map(|(_, value)| value.as_ref())
        .unwrap_or_default();
    let logo = mode == "academy-logo";
    let raw = serde_json::to_vec(&json!({"mode":mode,"query":query})).unwrap_or_default();
    let input = luminovia_backend::invoice_repository::file_worker::academy_asset_input(&raw);
    let version = match input.as_i64().and_then(|n| i32::try_from(n).ok()) {
        Some(version) => version,
        None => return error(StatusCode::BAD_REQUEST, "invalid_request", Some(cors)),
    };

    let mut result = super::branding_flow::handle(
        service,
        &token,
        logo,
        version,
        &content_type,
        request.into_body(),
    )
    .await;
    secure_headers(result.headers_mut(), Some(&expected_origin));
    result.headers_mut().extend(cors);
    result
}
