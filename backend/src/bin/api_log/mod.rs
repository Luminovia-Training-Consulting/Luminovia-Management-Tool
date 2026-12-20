//! One bounded diagnostic event per completed HTTP request. Never retain URLs,
//! credentials, request bodies, response bodies, user identifiers or client headers.
use axum::{
    Router,
    extract::{MatchedPath, Request, State},
    http::Method,
    middleware::{self, Next},
    response::Response,
};
use std::{
    io::Write,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy)]
pub(super) struct ImportResult {
    pub code: &'static str,
    pub step: Option<&'static str>,
}

#[derive(Clone)]
struct Sink {
    tx: mpsc::SyncSender<Event>,
    lost: Arc<AtomicU64>,
}

struct Event {
    at: u128,
    request_id: Option<u64>,
    method: &'static str,
    route: Option<MatchedPath>,
    fallback: &'static str,
    status: u16,
    elapsed_us: u128,
    import: Option<ImportResult>,
}

fn verb(method: &Method) -> &'static str {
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

impl Event {
    fn write(&self, out: &mut impl Write, dropped: u64) -> std::io::Result<()> {
        // MatchedPath is the router's registered template, never the incoming path.
        let route = self
            .route
            .as_ref()
            .map_or(self.fallback, MatchedPath::as_str);
        let id = self.request_id.unwrap_or_default();
        let (code, step) = self
            .import
            .map_or(("-", "-"), |v| (v.code, v.step.unwrap_or("-")));
        writeln!(
            out,
            "event=http at_ms={} request_id={id} method={} route={route} status={} elapsed_us={} import_code={code} import_step={step} dropped={dropped}",
            self.at, self.method, self.status, self.elapsed_us
        )
    }
}

async fn observe(State(sink): State<Sink>, request: Request, next: Next) -> Response {
    let start = Instant::now();
    let method = verb(request.method());
    let fallback = match request.uri().path() {
        p if p.starts_with("/functions/v1/portal-api/") => "portal-api",
        p if p.starts_with("/functions/v1/accounts") => "accounts",
        _ => "unmatched",
    };
    let response = next.run(request).await;
    let event = Event {
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
        request_id: response
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok()?.parse().ok()),
        method,
        route: response.extensions().get::<MatchedPath>().cloned(),
        fallback,
        status: response.status().as_u16(),
        elapsed_us: start.elapsed().as_micros(),
        import: response.extensions().get::<ImportResult>().copied(),
    };
    if sink.tx.try_send(event).is_err() {
        sink.lost.fetch_add(1, Ordering::Relaxed);
    }
    response
}

// The HTTP runtime is single-threaded. A slow log collector must not block it.
pub(super) fn attach(app: Router) -> Result<(Router, mpsc::Receiver<()>), &'static str> {
    let (tx, rx) = mpsc::sync_channel::<Event>(2048);
    let (done, drained) = mpsc::channel();
    let lost = Arc::new(AtomicU64::new(0));
    let sink = Sink {
        tx,
        lost: Arc::clone(&lost),
    };
    std::thread::Builder::new()
        .name("api-log".into())
        .spawn(move || {
            let stderr = std::io::stderr();
            for event in rx {
                let dropped = lost.swap(0, Ordering::Relaxed);
                if event.write(&mut stderr.lock(), dropped).is_err() {
                    lost.fetch_add(dropped.saturating_add(1), Ordering::Relaxed);
                }
            }
            let _ = done.send(());
        })
        .map_err(|_| "Could not start API logging")?;
    Ok((
        app.layer(middleware::from_fn_with_state(sink, observe)),
        drained,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn logs_only_the_route_template_and_server_request_id() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (tx, rx) = mpsc::sync_channel(1);
        let sink = Sink {
            tx,
            lost: Arc::new(AtomicU64::new(0)),
        };
        let app = crate::router(
            Router::new().route("/example/{id}", axum::routing::get(|| async { "private" })),
        )
        .layer(middleware::from_fn_with_state(sink, observe));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        stream.write_all(b"GET /example/private?token=private HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer private\r\nx-request-id: forged\r\nConnection: close\r\n\r\n").await.unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).await.unwrap();
        server.abort();
        let event = rx.try_recv().unwrap();
        assert_eq!(event.status, 200);
        assert!(reply.contains(&format!("x-request-id: {}\r\n", event.request_id.unwrap())));
        let mut line = Vec::new();
        event.write(&mut line, 0).unwrap();
        let line = String::from_utf8(line).unwrap();
        assert!(line.contains("route=/example/{id} "));
        assert!(!line.contains("private") && !line.contains("forged"));
    }

    #[test]
    fn only_fixed_methods_and_diagnostic_fields_are_written() {
        let event = Event {
            at: 1,
            request_id: Some(19),
            method: verb(&Method::from_bytes(b"SECRET").unwrap()),
            route: None,
            fallback: "unmatched",
            status: 403,
            elapsed_us: 72,
            import: Some(ImportResult {
                code: "42501",
                step: Some("course_json_material"),
            }),
        };
        let mut line = Vec::new();
        event.write(&mut line, 2).unwrap();
        assert_eq!(
            String::from_utf8(line).unwrap(),
            "event=http at_ms=1 request_id=19 method=OTHER route=unmatched status=403 elapsed_us=72 import_code=42501 import_step=course_json_material dropped=2\n"
        );
    }
}
