//! Protected native document HTTP ingress. Caller credentials remain bound to
//! this request; the service credential is kept inside the private service.
use super::dispatch::Worker;
use super::http_common::{
    self, bearer_token, is_json_content_type, owned_header as single_header, secure_error as error,
    secure_headers,
};
use axum::{
    body::Body,
    http::{HeaderValue, StatusCode, header},
    response::Response,
};
use http_body_util::BodyExt;
use hyper::{Request, body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use reqwest::{Client, Url};
use serde_json::Value;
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
    if http_common::invalid_transport_headers(request.headers()) {
        return error(StatusCode::BAD_REQUEST, "invalid_request", None);
    }
    let headers = request.headers();
    let origin = single_header(headers, header::ORIGIN.as_str());
    let expected_origin = service.origin();
    if origin.as_deref() != Some(expected_origin.as_str()) {
        return error(StatusCode::FORBIDDEN, "origin_not_allowed", None);
    }
    let mut cors = http_common::cors_headers(
        &expected_origin,
        "POST, OPTIONS",
        Some(http_common::MEDIA_EXPOSE_HEADERS),
    );
    match request.method().as_str() {
        "OPTIONS" => {
            return http_common::secure_response(StatusCode::NO_CONTENT, Body::empty(), cors);
        }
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
    let Some(token) = bearer_token(headers).map(str::to_owned) else {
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
            if !valid_clamav_endpoint(
                std::env::var("LUMINOVIA_UPLOAD_CLAMAV_ADDR")
                    .ok()
                    .as_deref(),
            ) {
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
        if !is_json_content_type(headers) {
            return error(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "json_required",
                Some(cors),
            );
        }
    }
    let range_headers = files.then(|| headers.clone());
    let body = match read_json(request.into_body()).await {
        Ok(value) if value.is_object() => value,
        Err(ReadJsonError::TooLarge) if files => {
            return error(StatusCode::PAYLOAD_TOO_LARGE, "file_size", Some(cors));
        }
        _ => return error(StatusCode::BAD_REQUEST, "invalid_request", Some(cors)),
    };
    let mut response = if files {
        if !luminovia_db::invoice_repository::file_worker::file_download_request(&query, &body) {
            return error(StatusCode::BAD_REQUEST, "invalid_request", Some(cors));
        }
        match service.authenticate(&token).await {
            Ok(Some(actor)) => {
                super::file_download_http::handle_with_range(
                    service,
                    &token,
                    &actor,
                    &body,
                    range_headers.as_ref(),
                )
                .await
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

enum ReadJsonError {
    TooLarge,
    Invalid,
}

async fn read_json(mut body: Incoming) -> Result<Value, ReadJsonError> {
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|_| ReadJsonError::Invalid)?;
        if let Some(data) = frame.data_ref() {
            if bytes.len().saturating_add(data.len()) > MAX_BODY {
                return Err(ReadJsonError::TooLarge);
            }
            bytes.extend_from_slice(data);
        }
    }
    serde_json::from_slice(&bytes).map_err(|_| ReadJsonError::Invalid)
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

fn valid_clamav_endpoint(raw: Option<&str>) -> bool {
    let Some(raw) = raw else {
        return false;
    };
    let Ok(addr) = raw.parse::<std::net::SocketAddr>() else {
        return false;
    };
    let ip = addr.ip();
    let private = ip.is_loopback()
        || match ip {
            std::net::IpAddr::V4(v) => v.is_private() || v.is_link_local(),
            std::net::IpAddr::V6(v) => v.is_unique_local() || v.is_unicast_link_local(),
        };
    addr.port() == 3310 && private
}

#[cfg(test)]
mod tests {
    use super::valid_clamav_endpoint;

    #[test]
    fn valid_clamav_endpoint_matches_private_port_3310_policy() {
        for allowed in [
            super::super::clamd::UPLOAD_ENDPOINT,
            "[::1]:3310",
            "10.0.0.5:3310",
            "172.16.1.2:3310",
            "192.168.1.20:3310",
            "169.254.1.2:3310",
            "[fd00::1]:3310",
            "[fe80::1]:3310",
        ] {
            assert!(valid_clamav_endpoint(Some(allowed)), "expected {allowed}");
        }
        for rejected in [
            None,
            Some(""),
            Some("   "),
            Some("127.0.0.1:3311"),
            Some("8.8.8.8:3310"),
            Some("0.0.0.0:3310"),
            Some("[2001:db8::1]:3310"),
            Some("clamav:3310"),
            Some("127.0.0.1:3310 "),
        ] {
            assert!(!valid_clamav_endpoint(rejected), "rejected {rejected:?}");
        }
    }
}
