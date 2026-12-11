//! Opt-in loopback HTTP transport for the Rust backend.
//! The sole endpoint reports that the process is serving requests.

use std::{
    error::Error as _,
    future::Future,
    net::SocketAddr,
    process::ExitCode,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use axum::{
    Extension, Json, Router,
    body::{Body, HttpBody, to_bytes},
    extract::Request,
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use http_body_util::LengthLimitError;
use serde::Serialize;
use tokio::{net::TcpListener, sync::oneshot, time::timeout};

const BODY_LIMIT: usize = 16 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const DRAIN_TIMEOUT: Duration = Duration::from_secs(8);

// IDs correlate responses within this process. They can repeat across restarts
// and carry no authority. Relaxed ordering is enough for the counter.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy)]
struct RequestId(u64);

/// Fixed public error fields shared by the router and its middleware.
#[derive(Serialize)]
struct ErrorBody {
    code: &'static str,
    request_id: u64,
}

/// Serialize only the public code and server-generated correlation ID.
fn api_error(status: StatusCode, code: &'static str, id: RequestId) -> Response {
    (
        status,
        Json(ErrorBody {
            code,
            request_id: id.0,
        }),
    )
        .into_response()
}

/// Supply the structured fallback for paths outside the liveness route.
async fn not_found(Extension(id): Extension<RequestId>) -> Response {
    api_error(StatusCode::NOT_FOUND, "not_found", id)
}

/// Publish the allowed methods for the sole route on a method mismatch.
async fn method_not_allowed(Extension(id): Extension<RequestId>) -> Response {
    let mut response = api_error(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", id);
    response
        .headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
    response
}

/// Confirm that the process can receive and answer a local request.
async fn live() -> &'static str {
    "ok\n"
}

/// Enforce the byte cap even when the matched route ignores its request body.
/// Preserve request parts, including the server-owned ID, for downstream routing.
async fn bounded_request(request: Request, next: Next, id: RequestId) -> Response {
    let (parts, body) = request.into_parts();
    if body.size_hint().lower() > BODY_LIMIT as u64 {
        return api_error(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large", id);
    }

    match to_bytes(body, BODY_LIMIT).await {
        Ok(bytes) => {
            next.run(Request::from_parts(parts, Body::from(bytes)))
                .await
        }
        Err(error)
            if error
                .source()
                .is_some_and(|source| source.is::<LengthLimitError>()) =>
        {
            api_error(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large", id)
        }
        Err(_) => api_error(StatusCode::BAD_REQUEST, "invalid_body", id),
    }
}

/// Apply correlation and the deadline to every request admitted by the router.
/// An elapsed deadline drops the in-flight body read or handler future.
async fn transport(mut request: Request, next: Next) -> Response {
    let id = RequestId(NEXT_ID.fetch_add(1, Ordering::Relaxed));
    request.headers_mut().remove("x-request-id");
    request.extensions_mut().insert(id);

    let mut response = match timeout(REQUEST_TIMEOUT, bounded_request(request, next, id)).await {
        Ok(response) => response,
        Err(_) => api_error(StatusCode::REQUEST_TIMEOUT, "request_timeout", id),
    };
    response
        .headers_mut()
        .insert("x-request-id", HeaderValue::from(id.0));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Place the Tower-backed Axum middleware around the route and both fallbacks.
fn router() -> Router {
    Router::new()
        .route("/health/live", get(live).head(live))
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(middleware::from_fn(transport))
}

/// Operator configuration requires a numeric loopback socket and nonzero port.
/// Tests can separately supply a listener bound with an explicit port zero.
fn parse_bind(input: &str) -> Result<SocketAddr, &'static str> {
    let address = input
        .parse::<SocketAddr>()
        .map_err(|_| "LUMINOVIA_API_BIND must be an IP socket address")?;
    if !address.ip().is_loopback() || address.port() == 0 {
        return Err("LUMINOVIA_API_BIND must use loopback and a nonzero port");
    }
    Ok(address)
}

/// Register the supported operating-system signals before serving requests.
fn shutdown_signal() -> std::io::Result<impl Future<Output = ()>> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};

        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut terminate = signal(SignalKind::terminate())?;
        Ok(async move {
            tokio::select! {
                _ = interrupt.recv() => {},
                _ = terminate.recv() => {},
            }
        })
    }

    #[cfg(windows)]
    {
        let mut interrupt = tokio::signal::windows::ctrl_c()?;
        Ok(async move {
            let _ = interrupt.recv().await;
        })
    }
}

/// Own the serving future through shutdown. Start the drain budget only after
/// the stop signal. On expiry, returning from main drops the dedicated runtime
/// and its remaining asynchronous connection tasks.
async fn serve(listener: TcpListener, stop: impl Future<Output = ()>) -> Result<(), &'static str> {
    let (trigger, shutdown) = oneshot::channel::<()>();
    let server = async move {
        axum::serve(listener, router())
            .with_graceful_shutdown(async {
                let _ = shutdown.await;
            })
            .await
    };
    tokio::pin!(server);

    tokio::select! {
        biased;
        _ = stop => {},
        result = &mut server => return result.map_err(|_| "HTTP server failed"),
    }

    let _ = trigger.send(());
    timeout(DRAIN_TIMEOUT, server)
        .await
        .map_err(|_| "HTTP shutdown exceeded the drain deadline")?
        .map_err(|_| "HTTP server failed during shutdown")
}

/// Validate configuration and start the listener. All diagnostics are fixed
/// strings so configuration values and internal errors stay out of logs.
async fn run() -> Result<(), &'static str> {
    let bind = std::env::var("LUMINOVIA_API_BIND")
        .map_err(|_| "Set LUMINOVIA_API_BIND to an explicit loopback socket address")?;
    let address = parse_bind(&bind)?;
    let signal = shutdown_signal().map_err(|_| "Could not register HTTP shutdown signals")?;
    let listener = TcpListener::bind(address)
        .await
        .map_err(|_| "Could not bind the HTTP listener")?;
    serve(listener, signal).await
}

/// Report startup or drain failure through the process exit status.
#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
    };

    /// Operator binds accept both loopback families and reject implicit or
    /// ephemeral configuration. The TCP fixture exercises port zero separately.
    #[test]
    fn operator_bind_requires_an_explicit_loopback_socket() {
        for input in ["127.0.0.1:8080", "[::1]:8080"] {
            assert!(parse_bind(input).is_ok(), "{input}");
        }
        for input in [
            "",
            "localhost:8080",
            "127.0.0.1",
            "0.0.0.0:8080",
            "[::]:8080",
            "127.0.0.1:0",
        ] {
            assert!(parse_bind(input).is_err(), "{input}");
        }
    }

    /// Issue one HTTP/1.1 request over the isolated listener and bound the
    /// harness wait so a regression cannot leave the test hanging.
    async fn exchange(address: SocketAddr, request: &[u8]) -> String {
        timeout(Duration::from_secs(10), async {
            let mut socket = TcpStream::connect(address).await.unwrap();
            socket.write_all(request).await.unwrap();
            let mut response = Vec::new();
            socket.read_to_end(&mut response).await.unwrap();
            String::from_utf8(response).unwrap()
        })
        .await
        .expect("TCP exchange exceeded the test deadline")
    }

    /// Read a header without relying on wire casing or header order.
    fn header_value<'a>(headers: &'a str, name: &str) -> &'a str {
        headers
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find_map(|(key, value)| key.eq_ignore_ascii_case(name).then(|| value.trim()))
            .expect("expected response header")
    }

    /// Exercise actual HTTP parsing, liveness, method errors, and a clean
    /// shutdown using a loopback port allocated by the operating system.
    #[tokio::test]
    async fn liveness_and_method_error_over_loopback() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, signal) = oneshot::channel();
        let server = tokio::spawn(serve(listener, async {
            signal.await.expect("test sends a shutdown signal");
        }));

        let response = exchange(
            address,
            b"GET /health/live HTTP/1.1\r\nHost: localhost\r\n\
              x-request-id: forged\r\nConnection: close\r\n\r\n",
        )
        .await;
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 200 "));
        assert_eq!(body, "ok\n");
        assert_eq!(header_value(headers, "cache-control"), "no-store");
        let live_id = header_value(headers, "x-request-id")
            .parse::<u64>()
            .unwrap();

        let response = exchange(
            address,
            b"POST /health/live HTTP/1.1\r\nHost: localhost\r\n\
              Content-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 405 "));
        let allowed: Vec<_> = header_value(headers, "allow")
            .split(',')
            .map(str::trim)
            .collect();
        assert!(allowed.contains(&"GET"));
        assert!(allowed.contains(&"HEAD"));
        let error_id = header_value(headers, "x-request-id")
            .parse::<u64>()
            .unwrap();
        assert_ne!(live_id, error_id);
        assert!(body.contains("\"code\":\"method_not_allowed\""));
        assert!(body.contains(&format!("\"request_id\":{error_id}")));

        stop.send(()).unwrap();
        timeout(Duration::from_secs(10), server)
            .await
            .expect("server did not stop")
            .expect("server task panicked")
            .expect("server failed to drain");
    }
}
