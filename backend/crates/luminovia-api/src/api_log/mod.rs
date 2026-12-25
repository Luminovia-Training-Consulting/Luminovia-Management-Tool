//! One structured JSON diagnostic event per completed HTTP request. Never retain
//! URLs, query strings, credentials, cookies, request bodies, response bodies,
//! user identifiers, or client headers.
use axum::{
    Router,
    extract::{MatchedPath, Request},
    http::Method,
    middleware::{self, Next},
    response::Response,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tower_http::{classify::ServerErrorsFailureClass, trace::TraceLayer};
use tracing::Span;
use tracing_subscriber::{EnvFilter, layer::SubscriberExt as _, util::SubscriberInitExt as _};

/// Threshold at which completed HTTP requests emit a `WARN` event.
pub(crate) const SLOW_REQUEST_MS: u64 = 300;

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
    status: u16,
    elapsed_us: u64,
    import: Option<ImportResult>,
}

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
        if self.is_slow() {
            tracing::warn!(
                target: "luminovia_api::http",
                event = "http",
                at_ms = self.at_ms,
                request_id,
                method = self.method,
                route,
                status = self.status,
                elapsed_us = self.elapsed_us,
                import_code,
                import_step,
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
                status = self.status,
                elapsed_us = self.elapsed_us,
                import_code,
                import_step,
                slow = false,
                "HTTP request completed"
            );
        }
    }
}

#[cfg(feature = "sentry")]
fn init_sentry_hook() {
    if std::env::var_os("SENTRY_DSN").is_some_and(|dsn| !dsn.is_empty()) {
        // Never log or retain the DSN value itself.
        tracing::info!(
            target: "luminovia_api::sentry",
            sentry_enabled = true,
            "SENTRY_DSN detected; external Sentry transport crate is not linked"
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
    let fallback = fallback_route(request.uri().path());
    let response = next.run(request).await;
    let route = response.extensions().get::<MatchedPath>().cloned();
    if let Some(ref matched) = route {
        record_matched_path(matched);
    }
    let at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let event = Event {
        at_ms: u64::try_from(at_ms).unwrap_or(u64::MAX),
        request_id: response
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok()?.parse().ok()),
        method,
        route,
        fallback,
        status: response.status().as_u16(),
        elapsed_us: u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX),
        import: response.extensions().get::<ImportResult>().copied(),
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
            status: 403,
            elapsed_us: 72,
            import: Some(ImportResult {
                code: "42501",
                step: Some("course_json_material"),
            }),
        };
        event.emit();
        let line = captured_output(&writer);
        assert!(line.contains("\"level\":\"INFO\""), "{line}");
        assert!(line.contains("\"event\":\"http\""), "{line}");
        assert!(line.contains("\"at_ms\":1"), "{line}");
        assert!(line.contains("\"request_id\":19"), "{line}");
        assert!(line.contains("\"method\":\"OTHER\""), "{line}");
        assert!(line.contains("\"route\":\"unmatched\""), "{line}");
        assert!(line.contains("\"status\":403"), "{line}");
        assert!(line.contains("\"elapsed_us\":72"), "{line}");
        assert!(line.contains("\"import_code\":\"42501\""), "{line}");
        assert!(
            line.contains("\"import_step\":\"course_json_material\""),
            "{line}"
        );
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

        let (writer, _guard) = capture_logs();
        let event = Event {
            at_ms: 2,
            request_id: Some(7),
            method: "POST",
            route: None,
            fallback: "human-login",
            status: 200,
            elapsed_us: SLOW_REQUEST_MS * 1000,
            import: None,
        };
        event.emit();
        let line = captured_output(&writer);
        assert!(line.contains("\"level\":\"WARN\""), "{line}");
        assert!(line.contains("\"slow\":true"), "{line}");
        assert!(line.contains("\"route\":\"human-login\""), "{line}");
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
}
