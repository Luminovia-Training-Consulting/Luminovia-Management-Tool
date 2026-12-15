//! Protected native document HTTP ingress. Caller credentials remain bound to
//! this request; the service credential is kept inside the private service.
use super::dispatch::Worker;
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use http_body_util::BodyExt;
use hyper::{Request, body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use reqwest::{Client, Url};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    sync::Arc,
};
use tokio::net::UnixStream;
use zeroize::Zeroizing;

const ROUTE: &str = "/functions/v1/course-documents";
const FILE_ROUTE: &str = "/functions/v1/files";
const MAX_BODY: usize = 4096;
const MAX_SECRET: u64 = 16 * 1024;

pub(super) struct Service {
    pub(super) worker: Arc<Worker>,
    pub(super) client: Client,
    pub(super) root: Url,
    pub(super) secret: Zeroizing<String>,
}

impl Service {
    pub(super) fn load(worker: Arc<Worker>) -> Result<Self, &'static str> {
        const CONFIG: &str = "invalid documents configuration";
        let origin = std::env::var("LUMINOVIA_DOCUMENTS_ORIGIN")
            .map_err(|_| "documents origin unavailable")?;
        let (root, client) = super::site::connect(&origin)?;
        let secret_path = std::env::var_os("LUMINOVIA_DOCUMENTS_SERVICE_KEY_FILE")
            .ok_or("documents service credential unavailable")?;
        let secret = read_secret(Path::new(&secret_path))?;
        if secret.is_empty()
            || secret.len() > MAX_SECRET as usize
            || secret
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
            || HeaderValue::from_str(&secret).is_err()
        {
            return Err(CONFIG);
        }
        Ok(Self {
            worker,
            client,
            root,
            secret,
        })
    }

    fn origin(&self) -> String {
        self.root.origin().ascii_serialization()
    }
}

pub(super) async fn serve(stream: UnixStream, service: Arc<Service>) {
    let service_fn = service_fn(move |request| {
        let service = service.clone();
        async move { Ok::<_, std::io::Error>(handle_http(service.as_ref(), request).await) }
    });
    let _ = http1::Builder::new()
        .keep_alive(false)
        .max_buf_size(32_768)
        .serve_connection(TokioIo::new(stream), service_fn)
        .await;
}

async fn handle_http(service: &Service, request: Request<Incoming>) -> Response {
    let path = request.uri().path();
    let files = path == FILE_ROUTE;
    if request.uri().authority().is_some()
        || request.uri().scheme().is_some()
        || (path != ROUTE && !files)
        || (!files && request.uri().query().is_some())
    {
        return error(StatusCode::NOT_FOUND, "not_found", None);
    }
    if [
        header::ORIGIN,
        header::AUTHORIZATION,
        header::CONTENT_TYPE,
        header::CONTENT_ENCODING,
    ]
    .iter()
    .any(|name| request.headers().get_all(name).iter().nth(1).is_some())
        || request.headers().contains_key(header::CONTENT_ENCODING)
    {
        return error(StatusCode::BAD_REQUEST, "invalid_request", None);
    }
    let headers = request.headers();
    let origin = single_header(headers, header::ORIGIN.as_str());
    let expected_origin = service.origin();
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
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 16 * 1024
                && !value.starts_with("sb_secret_")
                && !value
                    .bytes()
                    .any(|c| c.is_ascii_whitespace() || c.is_ascii_control())
        })
        .map(str::to_owned);
    let Some(token) = token else {
        return error(
            StatusCode::UNAUTHORIZED,
            "authentication_required",
            Some(cors),
        );
    };
    let query = request.uri().query().unwrap_or_default();
    if query.len() > 128 {
        return error(StatusCode::BAD_REQUEST, "invalid_request", Some(cors));
    }
    let query = if query.is_empty() {
        String::new()
    } else {
        format!("?{query}")
    };
    if files {
        let content_type =
            single_header(headers, header::CONTENT_TYPE.as_str()).unwrap_or_default();
        if content_type
            .split(';')
            .next()
            .is_some_and(|t| t.trim().eq_ignore_ascii_case("multipart/form-data"))
        {
            if std::env::var("LUMINOVIA_UPLOAD_CLAMAV_ADDR").as_deref() != Ok("127.0.0.1:3310") {
                return error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "scanner_unavailable",
                    Some(cors),
                );
            }
            let mut response = super::upload_flow::handle(
                service,
                &token,
                &query,
                &content_type,
                request.into_body(),
            )
            .await;
            secure_headers(response.headers_mut(), Some(&expected_origin));
            response.headers_mut().extend(cors);
            return response;
        }
        let is_json = single_header(headers, header::CONTENT_TYPE.as_str())
            .and_then(|value| value.split(';').next().map(str::trim).map(str::to_owned))
            .is_some_and(|value| value.eq_ignore_ascii_case("application/json"));
        if !is_json {
            return error(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "json_required",
                Some(cors),
            );
        }
    }
    let body = match read_json(request.into_body()).await {
        Ok(value) if value.is_object() => value,
        _ => return error(StatusCode::BAD_REQUEST, "invalid_request", Some(cors)),
    };
    let mut response = if files {
        let plan = serde_json::to_vec(&json!({"query":query,"multipart":false,"download":body}))
            .unwrap_or_default();
        if luminovia_backend::invoice_repository::file_worker::file_request(&plan).is_null() {
            return error(StatusCode::BAD_REQUEST, "invalid_request", Some(cors));
        }
        match service.authenticate(&token).await {
            Ok(Some(actor)) => {
                super::file_download_http::handle(service, &token, &actor, &body).await
            }
            Ok(None) => error(
                StatusCode::UNAUTHORIZED,
                "authentication_required",
                Some(cors.clone()),
            ),
            Err(()) => error(
                StatusCode::SERVICE_UNAVAILABLE,
                "service_unavailable",
                Some(cors.clone()),
            ),
        }
    } else {
        super::document_flow::handle(service, &token, body).await
    };
    secure_headers(response.headers_mut(), Some(&expected_origin));
    // Keep application headers from document_flow, including attachment type
    // and filename, while adding the same restricted CORS contract as the Edge handler.
    response.headers_mut().extend(cors);
    response
}

async fn read_json(mut body: Incoming) -> Result<Value, ()> {
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|_| ())?;
        if let Some(data) = frame.data_ref() {
            if bytes.len().saturating_add(data.len()) > MAX_BODY {
                return Err(());
            }
            bytes.extend_from_slice(data);
        }
    }
    serde_json::from_slice(&bytes).map_err(|_| ())
}

fn read_secret(path: &Path) -> Result<Zeroizing<String>, &'static str> {
    const CONFIG: &str = "invalid documents service credential";
    let before = fs::symlink_metadata(path).map_err(|_| CONFIG)?;
    if !path.is_absolute()
        || !before.is_file()
        || before.permissions().mode() & 0o077 != 0
        || before.nlink() != 1
        || !(1..=MAX_SECRET + 2).contains(&before.len())
    {
        return Err(CONFIG);
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|_| CONFIG)?;
    let opened = file.metadata().map_err(|_| CONFIG)?;
    if !opened.is_file()
        || opened.permissions().mode() & 0o077 != 0
        || opened.dev() != before.dev()
        || opened.ino() != before.ino()
    {
        return Err(CONFIG);
    }
    let mut bytes = Vec::with_capacity(opened.len() as usize);
    file.take(MAX_SECRET + 3)
        .read_to_end(&mut bytes)
        .map_err(|_| CONFIG)?;
    let after = fs::symlink_metadata(path).map_err(|_| CONFIG)?;
    if bytes.len() as u64 != opened.len()
        || after.dev() != opened.dev()
        || after.ino() != opened.ino()
        || after.len() != opened.len()
    {
        return Err(CONFIG);
    }
    let mut value = Zeroizing::new(String::from_utf8(bytes).map_err(|_| CONFIG)?);
    let trimmed = value.trim_end_matches(['\n', '\r']).len();
    value.truncate(trimmed);
    Ok(value)
}

pub(super) fn single_header(headers: &HeaderMap, name: &'static str) -> Option<String> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    value.to_str().ok().map(str::to_owned)
}

pub(super) fn cors_headers(origin: &str) -> HeaderMap {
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
        HeaderValue::from_static("POST, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static("Content-Disposition,X-Avatar-Version"),
    );
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    headers
}

pub(super) fn secure_headers(headers: &mut HeaderMap, origin: Option<&str>) {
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
    if let Some(origin) = origin.and_then(|value| HeaderValue::from_str(value).ok()) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
    }
}

pub(super) fn error(status: StatusCode, reason: &str, headers: Option<HeaderMap>) -> Response {
    use axum::response::IntoResponse;
    let mut response = (status, axum::Json(json!({"error":reason}))).into_response();
    secure_headers(response.headers_mut(), None);
    if let Some(headers) = headers {
        for (name, value) in headers {
            if let Some(name) = name {
                response.headers_mut().insert(name, value);
            }
        }
    }
    response
}

pub(super) fn response(status: StatusCode, body: Body, mut headers: HeaderMap) -> Response {
    let mut response = Response::new(body);
    *response.status_mut() = status;
    secure_headers(&mut headers, None);
    *response.headers_mut() = headers;
    response
}
