//! The optional browser boundary loads a signing key only on the dedicated launch worker.
use super::{dispatch::Worker, lti_ags, lti_memberships, lti_token};
use super::{lti_browser::Browser, lti_deep, lti_registration};
use axum::{
    Json,
    response::{IntoResponse, Response},
};
use hyper::{
    Request, StatusCode,
    body::Incoming,
    header::{self, HeaderValue},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::{io, sync::Arc};
use tokio::net::UnixStream;

const ROOT: &str = "/functions/v1/learning-lti/";

pub(super) struct Service {
    base: String,
    browser: Option<Browser>,
}
impl Service {
    pub(super) fn load(full: bool) -> Result<Self, &'static str> {
        const CONFIG: &str = "invalid LTI service URL";
        let base = std::env::var("LUMINOVIA_LTI_SERVICE_URL").map_err(|_| CONFIG)?;
        let url = reqwest::Url::parse(&base).map_err(|_| CONFIG)?;
        if url.scheme() != "https"
            || base
                != format!(
                    "{}/backend/functions/v1/learning-lti",
                    url.origin().ascii_serialization()
                )
        {
            return Err(CONFIG);
        }
        let browser = full.then(|| Browser::load(&url)).transpose()?;
        Ok(Self { base, browser })
    }
}

pub(super) async fn serve(stream: UnixStream, worker: Arc<Worker>, base: Arc<Service>) {
    let service = service_fn(move |request| {
        let worker = worker.clone();
        let base = base.clone();
        async move {
            let mut response = route(&worker, &base, request).await;
            let headers = response.headers_mut();
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
            headers.insert(
                header::REFERRER_POLICY,
                HeaderValue::from_static("no-referrer"),
            );
            headers.insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            Ok::<_, io::Error>(response)
        }
    });
    let _ = http1::Builder::new()
        .keep_alive(false)
        .max_buf_size(32768)
        .serve_connection(TokioIo::new(stream), service)
        .await;
}

async fn route(worker: &Worker, service: &Service, request: Request<Incoming>) -> Response {
    let base = service.base.as_str();
    let uri = request.uri();
    if uri.scheme().is_some()
        || uri.authority().is_some()
        || uri.path().len() > 256
        || uri.query().is_some_and(|q| q.len() > 8192)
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
        return json(400, json!({"error":"invalid_request"}));
    }
    if let Some(browser) = &service.browser {
        match uri.path() {
            "/functions/v1/learning-lti" | "/functions/v1/learning-lti/jwks" => {
                return browser.handle(base, request).await;
            }
            "/functions/v1/learning-lti/deep-link-return"
                if request.method() == hyper::Method::POST =>
            {
                return lti_deep::handle(
                    worker,
                    base,
                    browser.signing.issuer(),
                    &browser.origin,
                    request,
                )
                .await;
            }
            "/functions/v1/learning-lti/registration"
            | "/functions/v1/learning-lti/registration/configuration" => {
                return lti_registration::handle(
                    worker,
                    base,
                    browser.signing.issuer(),
                    &browser.origin,
                    request,
                )
                .await;
            }
            _ => {}
        }
    }
    let Some(path) = uri.path().strip_prefix(ROOT) else {
        return json(404, json!({"error":"not_found"}));
    };
    match (request.method().as_str(), path) {
        ("POST", "token") => lti_token::handle(worker, base, request).await,
        ("GET", p) if p.starts_with("memberships/") => {
            lti_memberships::handle(worker, base, request).await
        }
        ("GET" | "POST" | "PUT" | "DELETE", p) if p.starts_with("ags/") => {
            lti_ags::handle(worker, base, request).await
        }
        _ => json(405, json!({"error":"lti_method"})),
    }
}

pub(super) fn json(status: u16, body: Value) -> Response {
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        Json(body),
    )
        .into_response()
}

pub(super) fn token(headers: &hyper::HeaderMap) -> Option<&str> {
    let (scheme, value) = headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .split_once(' ')?;
    (scheme.eq_ignore_ascii_case("Bearer")
        && value.len() == 64
        && value.bytes().all(|b| b.is_ascii_hexdigit()))
    .then_some(value)
}
pub(super) fn uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}
