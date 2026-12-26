//! One structured JSON diagnostic event per completed HTTP request. Never retain
//! URLs, query strings, credentials, cookies, request bodies, response bodies,
//! user identifiers, or client headers.
use axum::{
    Router,
    extract::{MatchedPath, Request},
    http::{HeaderMap, Method, header},
    middleware::{self, Next},
    response::Response,
};
use std::{
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tower_http::{classify::ServerErrorsFailureClass, trace::TraceLayer};
use tracing::Span;
use tracing_subscriber::{EnvFilter, layer::SubscriberExt as _, util::SubscriberInitExt as _};

/// Threshold at which completed HTTP requests emit a `WARN` event.
pub(crate) const SLOW_REQUEST_MS: u64 = 300;

const SENTRY_WINDOW_SECS: u64 = 60;
const SENTRY_MAX_PER_WINDOW: u64 = 10;

/// Response extension attached by `server::heavy_route_shedding` when a heavy
/// request is rejected with HTTP 503 due to concurrency saturation.
#[derive(Clone, Copy)]
pub(crate) struct LoadShedMarker;

#[derive(Clone, Copy)]
pub(crate) struct ImportResult {
    pub code: &'static str,
    pub step: Option<&'static str>,
}

struct Event {
    at_ms: u64,
    request_id: Option<u64>,
    method: &'static str,
    route: Option<MatchedPath>,
    fallback: &'static str,
    route_group: &'static str,
    status: u16,
    elapsed_us: u64,
    import: Option<ImportResult>,
    has_auth: bool,
    load_shed: bool,
    content_type: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SentryDsn {
    store_url: String,
    public_key: String,
}

struct SentryRateLimiter {
    window_start_sec: AtomicU64,
    count: AtomicU64,
}

impl SentryRateLimiter {
    const fn new() -> Self {
        Self {
            window_start_sec: AtomicU64::new(0),
            count: AtomicU64::new(0),
        }
    }

    fn allow(&self, now_sec: u64) -> bool {
        let start = self.window_start_sec.load(Ordering::Relaxed);
        if now_sec.saturating_sub(start) >= SENTRY_WINDOW_SECS
            && self
                .window_start_sec
                .compare_exchange(start, now_sec, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            self.count.store(1, Ordering::Relaxed);
            return true;
        }
        self.count.fetch_add(1, Ordering::Relaxed) < SENTRY_MAX_PER_WINDOW
    }
}

static SENTRY_LIMITER: SentryRateLimiter = SentryRateLimiter::new();

pub(crate) fn verb(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::POST => "POST",
        Method::HEAD => "HEAD",
        Method::OPTIONS => "OPTIONS",
        Method::PATCH => "PATCH",
        Method::PUT => "PUT",
        Method::DELETE => "DELETE",
        _ => "OTHER",
    }
}

fn status_class(status: u16) -> &'static str {
    match status {
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        500..=599 => "5xx",
        _ => "other",
    }
}

fn content_type_family(headers: &HeaderMap) -> &'static str {
    let Some(value) = headers.get(header::CONTENT_TYPE) else {
        return "other";
    };
    let Ok(raw) = value.to_str() else {
        return "other";
    };
    let media = raw
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match media.as_str() {
        "application/problem+json" => "problem",
        "application/json" => "json",
        "application/pdf" => "pdf",
        "application/xml" | "text/xml" => "xml",
        "text/event-stream" => "sse",
        m if m.starts_with("text/") => "text",
        _ => "other",
    }
}

/// Classify a path or static fallback label into a fixed wide-event route group.
pub(crate) fn route_group(path: &str) -> &'static str {
    let path = path.split('?').next().unwrap_or(path);
    if path.starts_with("/rest/v1/rpc/") {
        "rpc"
    } else if path.starts_with("/functions/v1/portal-api/") || path == "portal-api" {
        "portal-api"
    } else if path.starts_with("/functions/v1/accounts") || path == "accounts" {
        "accounts"
    } else if path == "/health/live" {
        "health"
    } else if path == "/metrics" {
        "metrics"
    } else if path == "/functions/v1/human-login"
        || path.starts_with("/functions/v1/human-login/")
        || path == "/functions/v1/website-enquiry"
        || path.starts_with("/functions/v1/website-enquiry/")
        || path == "/functions/v1/website-enquiries"
        || path.starts_with("/functions/v1/website-enquiries/")
        || path == "/functions/v1/invite"
        || path.starts_with("/functions/v1/invite/")
        || path.starts_with("/functions/v1/invite-")
        || matches!(
            path,
            "human-login" | "website-enquiry" | "invite-lecturer" | "invite"
        )
    {
        "public"
    } else {
        "other"
    }
}

/// Map an unmatched or pre-routing path to a fixed static label without ever
/// echoing incoming path segments or query parameters into logs.
pub(crate) fn fallback_route(path: &str) -> &'static str {
    let path = path.split('?').next().unwrap_or(path);
    if path.starts_with("/functions/v1/portal-api/") {
        "portal-api"
    } else if path.starts_with("/functions/v1/accounts") {
        "accounts"
    } else if path == "/functions/v1/human-login" || path.starts_with("/functions/v1/human-login/")
    {
        "human-login"
    } else if path == "/functions/v1/website-enquiry"
        || path.starts_with("/functions/v1/website-enquiry/")
        || path == "/functions/v1/website-enquiries"
        || path.starts_with("/functions/v1/website-enquiries/")
    {
        "website-enquiry"
    } else if path == "/functions/v1/invite-lecturer"
        || path.starts_with("/functions/v1/invite-lecturer/")
    {
        "invite-lecturer"
    } else if path == "/functions/v1/invite"
        || path.starts_with("/functions/v1/invite/")
        || path.starts_with("/functions/v1/invite-")
    {
        "invite"
    } else if path == "/metrics" {
        "/metrics"
    } else if path == "/health/live" {
        "/health/live"
    } else {
        "unmatched"
    }
}

fn parse_sentry_dsn(raw: &str) -> Option<SentryDsn> {
    let parsed = url::Url::parse(raw.trim()).ok()?;
    let scheme = parsed.scheme();
    let host = parsed.host_str()?;
    if host.is_empty() {
        return None;
    }
    let is_loopback = matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]");
    if scheme != "https" && !(scheme == "http" && is_loopback) {
        return None;
    }
    if parsed.password().is_some() || parsed.query().is_some() || parsed.fragment().is_some() {
        return None;
    }
    let public_key = parsed.username();
    if public_key.is_empty()
        || public_key
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return None;
    }
    let raw_path = parsed.path().trim_end_matches('/');
    if raw_path.contains("//") {
        return None;
    }
    let (prefix, project_id) = raw_path.rsplit_once('/')?;
    if project_id.is_empty() || !project_id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port_part = parsed
        .port()
        .map_or_else(String::new, |port| format!(":{port}"));
    let store_url = format!("{scheme}://{host}{port_part}{prefix}/api/{project_id}/store/");
    Some(SentryDsn {
        store_url,
        public_key: public_key.to_owned(),
    })
}

fn build_sentry_event_payload(event: &Event) -> serde_json::Value {
    let event_id = luminovia_domain::identifiers::random_uuid_v4()
        .map(|uuid| uuid.replace('-', ""))
        .unwrap_or_else(|_| format!("{:016x}{:016x}", event.at_ms, event.request_id.unwrap_or(0)));
    let route = event.route_label();
    let status = event.status;
    serde_json::json!({
        "event_id": event_id,
        "timestamp": event.at_ms as f64 / 1000.0,
        "level": "error",
        "platform": "other",
        "server_name": "luminovia-api",
        "message": format!("HTTP {status} on {route}"),
        "tags": {
            "route": route,
            "route_group": event.route_group,
            "status": status.to_string(),
            "method": event.method,
        },
        "extra": {
            "request_id": event.request_id.unwrap_or_default(),
            "latency_ms": event.elapsed_us / 1000,
            "load_shed": event.load_shed,
        }
    })
}

fn sentry_dsn() -> Option<&'static SentryDsn> {
    static DSN: OnceLock<Option<SentryDsn>> = OnceLock::new();
    DSN.get_or_init(|| {
        std::env::var("SENTRY_DSN")
            .ok()
            .and_then(|raw| parse_sentry_dsn(&raw))
    })
    .as_ref()
}

fn sentry_client() -> Option<&'static reqwest::Client> {
    static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .timeout(Duration::from_secs(3))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok()
        })
        .as_ref()
}

/// Forward unexpected HTTP 5xx events (excluding deliberate concurrency load-shedding)
/// as PII-free JSON payloads to a configured GlitchTip/Sentry store endpoint.
fn maybe_report_sentry(event: &Event) {
    if event.status < 500 || event.load_shed {
        return;
    }
    let Some(dsn) = sentry_dsn() else {
        return;
    };
    if !SENTRY_LIMITER.allow(event.at_ms / 1000) {
        return;
    }
    let Some(client) = sentry_client() else {
        return;
    };
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let payload = build_sentry_event_payload(event);
    let auth_header = format!(
        "Sentry sentry_version=7, sentry_key={}, sentry_client=luminovia-api/1.0",
        dsn.public_key
    );
    let url = dsn.store_url.clone();
    handle.spawn(async move {
        let _ = client
            .post(url)
            .header("X-Sentry-Auth", auth_header)
            .json(&payload)
            .send()
            .await;
    });
}

impl Event {
    fn route_label(&self) -> &str {
        // MatchedPath is the router's registered template, never the incoming path.
        self.route
            .as_ref()
            .map_or(self.fallback, MatchedPath::as_str)
    }

    fn is_slow(&self) -> bool {
        self.elapsed_us >= SLOW_REQUEST_MS.saturating_mul(1000)
    }

    fn emit(&self) {
        let route = self.route_label();
        let request_id = self.request_id.unwrap_or_default();
        let (import_code, import_step) = self
            .import
            .map_or(("-", "-"), |v| (v.code, v.step.unwrap_or("-")));
        let latency_ms = self.elapsed_us / 1000;
        let class = status_class(self.status);
        let rate_limited = self.status == 429;
        if self.is_slow() {
            tracing::warn!(
                target: "luminovia_api::http",
                event = "http",
                at_ms = self.at_ms,
                request_id,
                method = self.method,
                route,
                route_group = self.route_group,
                status = self.status,
                status_class = class,
                elapsed_us = self.elapsed_us,
                latency_ms,
                import_code,
                import_step,
                has_auth = self.has_auth,
                rate_limited,
                load_shed = self.load_shed,
                content_type = self.content_type,
                slow = true,
                "slow HTTP request"
            );
        } else {
            tracing::info!(
                target: "luminovia_api::http",
                event = "http",
                at_ms = self.at_ms,
                request_id,
                method = self.method,
                route,
                route_group = self.route_group,
                status = self.status,
                status_class = class,
                elapsed_us = self.elapsed_us,
                latency_ms,
                import_code,
                import_step,
                has_auth = self.has_auth,
                rate_limited,
                load_shed = self.load_shed,
                content_type = self.content_type,
                slow = false,
                "HTTP request completed"
            );
        }
        maybe_report_sentry(self);
    }
}

#[cfg(feature = "sentry")]
fn init_sentry_hook() {
    if sentry_dsn().is_some() {
        // Never log or retain the DSN value itself.
        tracing::info!(
            target: "luminovia_api::sentry",
            sentry_enabled = true,
            "SENTRY_DSN configured for HTTP 5xx reporting"
        );
    }
}

static TRACING_INIT: std::sync::Once = std::sync::Once::new();

/// Initialize structured JSON tracing to stderr using `RUST_LOG` (defaulting
/// to `info`). Safe to call once at startup; repeat calls are ignored.
pub(crate) fn init_tracing() {
    TRACING_INIT.call_once(|| {
        let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
        let layer = tracing_subscriber::fmt::layer()
            .json()
            .with_writer(std::io::stderr)
            .flatten_event(true)
            .with_current_span(false)
            .with_span_list(false);
        let _ = tracing_subscriber::registry()
            .with(filter)
            .with(layer)
            .try_init();
        #[cfg(feature = "sentry")]
        init_sentry_hook();
    });
}

/// Record the router's static `MatchedPath` template onto the active
/// `TraceLayer` span once route matching completes.
pub(crate) fn record_matched_path(route: &MatchedPath) {
    Span::current().record("route", route.as_str());
}

async fn observe(request: Request, next: Next) -> Response {
    let start = Instant::now();
    let method = verb(request.method());
    let path = request.uri().path();
    let fallback = fallback_route(path);
    let group = route_group(path);
    let has_auth = request.headers().contains_key(header::AUTHORIZATION);
    let response = next.run(request).await;
    let route = response.extensions().get::<MatchedPath>().cloned();
    if let Some(ref matched) = route {
        record_matched_path(matched);
    }
    let at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let load_shed = response.extensions().get::<LoadShedMarker>().is_some();
    let content_type = content_type_family(response.headers());
    let event = Event {
        at_ms: u64::try_from(at_ms).unwrap_or(u64::MAX),
        request_id: response
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok()?.parse().ok()),
        method,
        route,
        fallback,
        route_group: group,
        status: response.status().as_u16(),
        elapsed_us: u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX),
        import: response.extensions().get::<ImportResult>().copied(),
        has_auth,
        load_shed,
        content_type,
    };
    event.emit();
    response
}

/// Attach a PII-safe `TraceLayer` span and one structured completion event per
/// request without spawning a dedicated logger thread.
pub(crate) fn attach(app: Router) -> Router {
    let trace = TraceLayer::new_for_http()
        .make_span_with(|request: &Request| {
            let method = verb(request.method());
            let route = request
                .extensions()
                .get::<MatchedPath>()
                .map_or_else(|| fallback_route(request.uri().path()), MatchedPath::as_str);
            tracing::info_span!("http_request", method, route)
        })
        .on_request(())
        .on_response(())
        .on_body_chunk(())
        .on_eos(())
        .on_failure(
            |failure: ServerErrorsFailureClass, latency: Duration, span: &Span| {
                let latency_ms = u64::try_from(latency.as_millis()).unwrap_or(u64::MAX);
                match failure {
                    ServerErrorsFailureClass::StatusCode(code) => {
                        tracing::error!(
                            parent: span,
                            event = "http_failure",
                            status = code.as_u16(),
                            latency_ms,
                            "HTTP request failed"
                        );
                    }
                    ServerErrorsFailureClass::Error(_) => {
                        tracing::error!(
                            parent: span,
                            event = "http_failure",
                            error = "transport_error",
                            latency_ms,
                            "HTTP request failed"
                        );
                    }
                }
            },
        );
    // Wrap `observe` inside `trace` so completion events and matched route
    // updates share the active `http_request` span.
    app.layer(middleware::from_fn(observe)).layer(trace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt as _;

    #[derive(Clone, Default)]
    struct SharedWriter(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for SharedWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let mut guard = self.0.lock().unwrap_or_else(|err| err.into_inner());
            guard.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::writer::MakeWriter<'a> for SharedWriter {
        type Writer = Self;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    fn capture_logs() -> (SharedWriter, tracing::subscriber::DefaultGuard) {
        let writer = SharedWriter::default();
        let subscriber = tracing_subscriber::registry().with(
            tracing_subscriber::fmt::layer()
                .json()
                .with_writer(writer.clone())
                .flatten_event(true)
                .with_current_span(true)
                .with_span_list(false),
        );
        let guard = tracing::subscriber::set_default(subscriber);
        (writer, guard)
    }

    fn captured_output(writer: &SharedWriter) -> String {
        let guard = writer.0.lock().unwrap_or_else(|err| err.into_inner());
        String::from_utf8(guard.clone()).unwrap()
    }

    #[tokio::test]
    async fn logs_only_the_route_template_and_server_request_id() {
        let (writer, _guard) = capture_logs();
        let app = attach(crate::server::router(
            Router::new().route("/example/{id}", axum::routing::get(|| async { "private" })),
        ));
        let request = Request::builder()
            .uri("/example/private?token=private")
            .header("authorization", "Bearer private")
            .header("cookie", "session=private")
            .header("x-request-id", "forged")
            .body(axum::body::Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status().as_u16(), 200);
        let request_id = response
            .headers()
            .get("x-request-id")
            .unwrap()
            .to_str()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let line = captured_output(&writer);
        assert!(line.contains("\"event\":\"http\""), "{line}");
        assert!(line.contains("\"level\":\"INFO\""), "{line}");
        assert!(line.contains("\"route\":\"/example/{id}\""), "{line}");
        assert!(
            line.contains(&format!("\"request_id\":{request_id}")),
            "{line}"
        );
        assert!(line.contains("\"slow\":false"), "{line}");
        assert!(line.contains("\"latency_ms\":"), "{line}");
        assert!(line.contains("\"status_class\":\"2xx\""), "{line}");
        assert!(line.contains("\"route_group\":\"other\""), "{line}");
        assert!(line.contains("\"has_auth\":true"), "{line}");
        assert!(line.contains("\"rate_limited\":false"), "{line}");
        assert!(line.contains("\"load_shed\":false"), "{line}");
        assert!(line.contains("\"content_type\":\"text\""), "{line}");
        assert!(
            !line.contains("private")
                && !line.contains("forged")
                && !line.contains("token")
                && !line.contains("session")
                && !line.contains("Bearer"),
            "{line}"
        );
    }

    #[test]
    fn only_fixed_methods_and_diagnostic_fields_are_written() {
        let (writer, _guard) = capture_logs();
        let event = Event {
            at_ms: 1,
            request_id: Some(19),
            method: verb(&Method::from_bytes(b"SECRET").unwrap()),
            route: None,
            fallback: fallback_route("/functions/v1/calendar-feed?token=secret"),
            route_group: route_group("/functions/v1/calendar-feed?token=secret"),
            status: 403,
            elapsed_us: 72,
            import: Some(ImportResult {
                code: "42501",
                step: Some("course_json_material"),
            }),
            has_auth: false,
            load_shed: false,
            content_type: "problem",
        };
        event.emit();
        let line = captured_output(&writer);
        assert!(line.contains("\"level\":\"INFO\""), "{line}");
        assert!(line.contains("\"event\":\"http\""), "{line}");
        assert!(line.contains("\"at_ms\":1"), "{line}");
        assert!(line.contains("\"request_id\":19"), "{line}");
        assert!(line.contains("\"method\":\"OTHER\""), "{line}");
        assert!(line.contains("\"route\":\"unmatched\""), "{line}");
        assert!(line.contains("\"route_group\":\"other\""), "{line}");
        assert!(line.contains("\"status\":403"), "{line}");
        assert!(line.contains("\"status_class\":\"4xx\""), "{line}");
        assert!(line.contains("\"elapsed_us\":72"), "{line}");
        assert!(line.contains("\"latency_ms\":0"), "{line}");
        assert!(line.contains("\"import_code\":\"42501\""), "{line}");
        assert!(
            line.contains("\"import_step\":\"course_json_material\""),
            "{line}"
        );
        assert!(line.contains("\"has_auth\":false"), "{line}");
        assert!(line.contains("\"rate_limited\":false"), "{line}");
        assert!(line.contains("\"load_shed\":false"), "{line}");
        assert!(line.contains("\"content_type\":\"problem\""), "{line}");
        assert!(line.contains("\"slow\":false"), "{line}");
        assert!(
            !line.contains("secret") && !line.contains("SECRET"),
            "{line}"
        );
    }

    #[test]
    fn slow_requests_emit_warn_and_fallback_routes_stay_static() {
        assert_eq!(
            fallback_route("/functions/v1/portal-api/private"),
            "portal-api"
        );
        assert_eq!(
            fallback_route("/functions/v1/accounts/v1/sessions"),
            "accounts"
        );
        assert_eq!(
            fallback_route("/functions/v1/human-login?email=secret"),
            "human-login"
        );
        assert_eq!(
            fallback_route("/functions/v1/website-enquiry"),
            "website-enquiry"
        );
        assert_eq!(
            fallback_route("/functions/v1/website-enquiries"),
            "website-enquiry"
        );
        assert_eq!(
            fallback_route("/functions/v1/website-enquiries/123"),
            "website-enquiry"
        );
        assert_eq!(
            fallback_route("/functions/v1/invite-lecturer"),
            "invite-lecturer"
        );
        assert_eq!(fallback_route("/functions/v1/invite-company"), "invite");
        assert_eq!(fallback_route("/metrics"), "/metrics");
        assert_eq!(fallback_route("/health/live"), "/health/live");

        assert_eq!(route_group("/rest/v1/rpc/list_invoices"), "rpc");
        assert_eq!(
            route_group("/functions/v1/portal-api/v1/certificate_pdf"),
            "portal-api"
        );
        assert_eq!(
            route_group("/functions/v1/accounts/v1/sessions"),
            "accounts"
        );
        assert_eq!(route_group("/health/live"), "health");
        assert_eq!(route_group("/metrics"), "metrics");
        assert_eq!(route_group("/functions/v1/human-login"), "public");
        assert_eq!(route_group("/functions/v1/website-enquiry"), "public");
        assert_eq!(route_group("/functions/v1/invite-lecturer"), "public");
        assert_eq!(route_group("/functions/v1/invite/accept"), "public");
        assert_eq!(route_group("/unknown/path"), "other");

        let (writer, _guard) = capture_logs();
        let event = Event {
            at_ms: 2,
            request_id: Some(7),
            method: "POST",
            route: None,
            fallback: "human-login",
            route_group: route_group("human-login"),
            status: 200,
            elapsed_us: SLOW_REQUEST_MS * 1000,
            import: None,
            has_auth: true,
            load_shed: false,
            content_type: "json",
        };
        event.emit();
        let line = captured_output(&writer);
        assert!(line.contains("\"level\":\"WARN\""), "{line}");
        assert!(line.contains("\"slow\":true"), "{line}");
        assert!(line.contains("\"route\":\"human-login\""), "{line}");
        assert!(line.contains("\"route_group\":\"public\""), "{line}");
        assert!(line.contains("\"latency_ms\":300"), "{line}");
        assert!(line.contains("\"status_class\":\"2xx\""), "{line}");
        assert!(line.contains("\"has_auth\":true"), "{line}");
        assert!(line.contains("\"rate_limited\":false"), "{line}");
        assert!(line.contains("\"load_shed\":false"), "{line}");
        assert!(line.contains("\"content_type\":\"json\""), "{line}");
    }

    #[test]
    fn init_tracing_is_idempotent() {
        init_tracing();
        init_tracing();
    }

    #[tokio::test]
    async fn trace_layer_span_records_matched_path() {
        let (writer, _guard) = capture_logs();
        let app = attach(crate::server::router(Router::new().route(
            "/items/{id}",
            axum::routing::get(|| async { axum::http::StatusCode::INTERNAL_SERVER_ERROR }),
        )));
        let response = app
            .oneshot(
                Request::get("/items/secret-id")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            axum::http::StatusCode::INTERNAL_SERVER_ERROR
        );
        let output = captured_output(&writer);
        assert!(output.contains("\"event\":\"http_failure\""), "{output}");
        assert!(output.contains("\"route\":\"/items/{id}\""), "{output}");
        assert!(!output.contains("secret-id"), "{output}");
    }

    #[test]
    fn parse_sentry_dsn_handles_saas_glitchtip_prefix_and_rejects_invalid() {
        assert_eq!(
            parse_sentry_dsn("https://abc123@o999.ingest.sentry.io/4567"),
            Some(SentryDsn {
                store_url: "https://o999.ingest.sentry.io/api/4567/store/".to_owned(),
                public_key: "abc123".to_owned(),
            })
        );
        assert_eq!(
            parse_sentry_dsn("https://key9@errors.luminovia.org:8443/glitchtip/42/"),
            Some(SentryDsn {
                store_url: "https://errors.luminovia.org:8443/glitchtip/api/42/store/".to_owned(),
                public_key: "key9".to_owned(),
            })
        );
        assert_eq!(
            parse_sentry_dsn("http://devkey@127.0.0.1:8000/1"),
            Some(SentryDsn {
                store_url: "http://127.0.0.1:8000/api/1/store/".to_owned(),
                public_key: "devkey".to_owned(),
            })
        );
        assert_eq!(
            parse_sentry_dsn("http://devkey@localhost:8000/sub/2"),
            Some(SentryDsn {
                store_url: "http://localhost:8000/sub/api/2/store/".to_owned(),
                public_key: "devkey".to_owned(),
            })
        );

        for invalid in [
            "",
            "not-a-url",
            "ftp://abc@sentry.io/1",
            "http://abc@sentry.io/1",
            "https://sentry.io/1",
            "https://@sentry.io/1",
            "https://abc:secret@sentry.io/1",
            "https://abc@sentry.io/",
            "https://abc@sentry.io/not-numeric",
            "https://abc@sentry.io//1",
            "https://abc@sentry.io/1?token=x",
            "https://abc@sentry.io/1#frag",
        ] {
            assert_eq!(parse_sentry_dsn(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn build_sentry_event_payload_is_pii_free() {
        let event = Event {
            at_ms: 1_700_000_000_500,
            request_id: Some(77),
            method: "POST",
            route: None,
            fallback: "portal-api",
            route_group: "portal-api",
            status: 500,
            elapsed_us: 123_456,
            import: None,
            has_auth: true,
            load_shed: false,
            content_type: "problem",
        };
        let payload = build_sentry_event_payload(&event);
        let event_id = payload["event_id"].as_str().unwrap();
        assert_eq!(event_id.len(), 32);
        assert!(event_id.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(payload["level"], "error");
        assert_eq!(payload["platform"], "other");
        assert_eq!(payload["server_name"], "luminovia-api");
        assert_eq!(payload["message"], "HTTP 500 on portal-api");
        assert_eq!(payload["tags"]["route"], "portal-api");
        assert_eq!(payload["tags"]["route_group"], "portal-api");
        assert_eq!(payload["tags"]["status"], "500");
        assert_eq!(payload["tags"]["method"], "POST");
        assert_eq!(payload["extra"]["request_id"], 77);
        assert_eq!(payload["extra"]["latency_ms"], 123);
        assert_eq!(payload["extra"]["load_shed"], false);
        assert!(payload.get("request").is_none());
        assert!(payload.get("user").is_none());
        assert!(payload.get("headers").is_none());

        let serialized = payload.to_string();
        assert!(!serialized.contains("authorization"));
        assert!(!serialized.contains("cookie"));
        assert!(!serialized.contains("query"));
    }

    #[test]
    fn sentry_rate_limiter_caps_events_per_minute() {
        let limiter = SentryRateLimiter::new();
        for _ in 0..SENTRY_MAX_PER_WINDOW {
            assert!(limiter.allow(1_000));
        }
        assert!(!limiter.allow(1_030));
        assert!(limiter.allow(1_060));
    }

    #[test]
    fn wide_event_fields_include_load_shed_and_content_type_families() {
        let mut headers = HeaderMap::new();
        assert_eq!(content_type_family(&headers), "other");
        headers.insert(
            header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/problem+json; charset=utf-8"),
        );
        assert_eq!(content_type_family(&headers), "problem");
        headers.insert(
            header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/json"),
        );
        assert_eq!(content_type_family(&headers), "json");
        headers.insert(
            header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/pdf"),
        );
        assert_eq!(content_type_family(&headers), "pdf");
        headers.insert(
            header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/xml"),
        );
        assert_eq!(content_type_family(&headers), "xml");
        headers.insert(
            header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("text/event-stream; charset=utf-8"),
        );
        assert_eq!(content_type_family(&headers), "sse");
        headers.insert(
            header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("text/plain; charset=utf-8"),
        );
        assert_eq!(content_type_family(&headers), "text");
        headers.insert(
            header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/octet-stream"),
        );
        assert_eq!(content_type_family(&headers), "other");

        let (writer, _guard) = capture_logs();
        let event = Event {
            at_ms: 5,
            request_id: Some(99),
            method: "POST",
            route: None,
            fallback: "portal-api",
            route_group: "portal-api",
            status: 503,
            elapsed_us: 2_500,
            import: None,
            has_auth: true,
            load_shed: true,
            content_type: "problem",
        };
        event.emit();
        let line = captured_output(&writer);
        assert!(line.contains("\"status_class\":\"5xx\""), "{line}");
        assert!(line.contains("\"load_shed\":true"), "{line}");
        assert!(line.contains("\"rate_limited\":false"), "{line}");
        assert!(line.contains("\"latency_ms\":2"), "{line}");
        assert!(line.contains("\"content_type\":\"problem\""), "{line}");
        assert!(line.contains("\"route_group\":\"portal-api\""), "{line}");
    }
}
