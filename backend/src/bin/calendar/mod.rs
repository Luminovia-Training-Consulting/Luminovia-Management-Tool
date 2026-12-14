pub(crate) mod direct;
#[cfg(test)]
pub(crate) mod rpc;
mod wire;

#[derive(Clone)]
enum Source {
    #[cfg(test)]
    Gateway(rpc::CalendarRpc),
    Storage(sqlx::PgPool),
}

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
    routing::any,
};
use sha2::{Digest, Sha256};
use tokio::time::{Instant, timeout_at};
use zeroize::Zeroizing;

const ROUTE: &str = "/functions/v1/calendar-feed";
const REQUEST_BUDGET: Duration = Duration::from_secs(10);

#[cfg(test)]
pub(crate) fn routes(client: rpc::CalendarRpc) -> Router {
    router(Source::Gateway(client))
}
fn router(client: Source) -> Router {
    Router::new()
        .route(ROUTE, any(calendar_feed))
        .with_state(client)
}

async fn calendar_feed(State(client): State<Source>, request: Request) -> Response {
    if request.method() != axum::http::Method::GET {
        let mut headers = privacy_headers();
        headers.insert(header::ALLOW, HeaderValue::from_static("GET"));
        return response(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            headers,
        );
    }

    let Some(token) = parse_token(request.uri().query()) else {
        return unavailable();
    };
    // Discard the request URI and clear the decoded capability before any
    // database wait. Only the digest is needed for either authorization.
    drop(request);
    let hash = Zeroizing::new(token_hash(&Zeroizing::new(token)));
    let deadline = Instant::now() + REQUEST_BUDGET;

    // Both independent reads, decoding and synchronous rendering share one deadline.
    let Some(first) = snapshot_before(&client, &hash, deadline).await else {
        return unavailable();
    };
    if Instant::now() >= deadline {
        return unavailable();
    }
    let Some(stamp_ms) = now_millis() else {
        return unavailable();
    };
    let Some(body) = first.render(stamp_ms) else {
        return unavailable();
    };
    if Instant::now() >= deadline {
        return unavailable();
    }

    let Some(second) = snapshot_before(&client, &hash, deadline).await else {
        return unavailable();
    };
    if first != second || Instant::now() >= deadline {
        return unavailable();
    }

    let mut headers = privacy_headers();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/calendar; charset=utf-8"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("inline; filename=\"luminovia-calendar.ics\""),
    );
    response(StatusCode::OK, body, headers)
}

async fn snapshot_before(client: &Source, hash: &str, deadline: Instant) -> Option<wire::Snapshot> {
    if Instant::now() >= deadline {
        return None;
    }
    let result = timeout_at(deadline, async {
        match client {
            #[cfg(test)]
            Source::Gateway(rpc) => wire::decode(&rpc.snapshot(hash).await?),
            Source::Storage(pool) => direct::snapshot(pool, hash).await,
        }
    })
    .await
    .ok()??;
    (Instant::now() < deadline).then_some(result)
}

fn parse_token(query: Option<&str>) -> Option<String> {
    let query = query?;
    let mut pairs = form_urlencoded::parse(query.as_bytes());
    let (key, value) = pairs.next()?;
    if key != "token" || pairs.next().is_some() {
        return None;
    }
    let token = value.into_owned();
    (token.len() == 64
        && token
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
    .then_some(token)
}

fn token_hash(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

fn now_millis() -> Option<i64> {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(elapsed.as_millis()).ok()
}

fn unavailable() -> Response {
    response(
        StatusCode::NOT_FOUND,
        "calendar_unavailable",
        privacy_headers(),
    )
}

fn privacy_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store, max-age=0"),
    );
    headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers
}

fn response(status: StatusCode, body: impl Into<Body>, headers: HeaderMap) -> Response {
    let mut response = Response::new(body.into());
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    if !response.headers().contains_key(header::CONTENT_TYPE) {
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, routing::post};
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[derive(Clone)]
    struct RpcFixture {
        responses: Arc<Mutex<VecDeque<serde_json::Value>>>,
        hashes: Arc<Mutex<Vec<String>>>,
    }

    async fn fixture_rpc(
        State(state): State<RpcFixture>,
        Json(request): Json<serde_json::Value>,
    ) -> Json<serde_json::Value> {
        state.hashes.lock().unwrap().push(
            request["p_token_hash"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        );
        Json(
            state
                .responses
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(serde_json::Value::Null),
        )
    }

    async fn run_route(responses: Vec<serde_json::Value>) -> (StatusCode, String, Vec<String>) {
        let rpc_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let rpc_address = rpc_listener.local_addr().unwrap();
        let state = RpcFixture {
            responses: Arc::new(Mutex::new(responses.into())),
            hashes: Arc::new(Mutex::new(Vec::new())),
        };
        let rpc_hashes = state.hashes.clone();
        let rpc_server = tokio::spawn(async move {
            let app = Router::new()
                .route(
                    "/rest/v1/rpc/calendar_subscription_snapshot",
                    post(fixture_rpc),
                )
                .with_state(state);
            axum::serve(rpc_listener, app).await.unwrap();
        });

        let api_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api_address = api_listener.local_addr().unwrap();
        let rpc = rpc::CalendarRpc::new(&format!("http://{rpc_address}"), "fixture-key").unwrap();
        let api_server = tokio::spawn(async move {
            axum::serve(api_listener, routes(rpc)).await.unwrap();
        });

        let response = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://{api_address}{ROUTE}?token={TOKEN}"))
            .send()
            .await
            .unwrap();
        let status = response.status();
        let body = response.text().await.unwrap();
        let hashes = rpc_hashes.lock().unwrap().clone();
        api_server.abort();
        rpc_server.abort();
        let _ = api_server.await;
        let _ = rpc_server.await;
        (status, body, hashes)
    }

    fn snapshot(label: &str) -> serde_json::Value {
        serde_json::json!({
            "label": label,
            "items": [{
                "id": "bb1f0c6e-1c6c-4f3d-adc5-a374e60dcd97",
                "kind": "private",
                "title": "Fixture event",
                "starts_at": "2026-01-01T10:00:00Z",
                "ends_at": "2026-01-01T11:00:00Z",
                "time_zone": "UTC"
            }]
        })
    }

    fn expected_hash() -> String {
        token_hash(TOKEN)
    }

    #[test]
    fn query_requires_one_lowercase_hex_token_and_no_other_fields() {
        assert_eq!(
            parse_token(Some(&format!("token={TOKEN}"))),
            Some(TOKEN.to_owned())
        );
        assert_eq!(
            parse_token(Some(&format!("token={TOKEN}&token={TOKEN}"))),
            None
        );
        assert_eq!(parse_token(Some(&format!("token={TOKEN}&other=x"))), None);
        assert_eq!(parse_token(Some(&format!("Token={TOKEN}"))), None);
        assert_eq!(
            parse_token(Some(&format!("token={}", TOKEN.to_uppercase()))),
            None
        );
        assert_eq!(parse_token(Some("token=short")), None);
        assert_eq!(parse_token(Some("token=%ZZ")), None);
        assert_eq!(parse_token(None), None);
        assert_eq!(parse_token(Some("")), None);
    }

    #[test]
    fn token_hash_uses_sha256_lowercase_hex() {
        assert_eq!(
            token_hash("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[tokio::test]
    async fn method_and_invalid_query_fail_closed_with_privacy_headers() {
        let client = rpc::CalendarRpc::new("http://127.0.0.1:54321", "fixture-key").unwrap();
        let head = Request::builder()
            .method("HEAD")
            .uri(ROUTE)
            .body(Body::empty())
            .unwrap();
        let response = calendar_feed(State(Source::Gateway(client.clone())), head).await;
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(response.headers()[header::ALLOW], "GET");
        assert_privacy_headers(&response);

        let bad_query = Request::builder()
            .method("GET")
            .uri(format!("{ROUTE}?token={TOKEN}&token={TOKEN}"))
            .body(Body::empty())
            .unwrap();
        let response = calendar_feed(State(Source::Gateway(client)), bad_query).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_privacy_headers(&response);
    }

    #[tokio::test]
    async fn registered_route_rejects_head_with_private_headers() {
        let client = rpc::CalendarRpc::new("http://127.0.0.1:54321", "fixture-key").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, routes(client)).await.unwrap();
        });

        let mut socket = tokio::net::TcpStream::connect(address).await.unwrap();
        socket
            .write_all(
                format!("HEAD {ROUTE} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        let mut bytes = Vec::new();
        socket.read_to_end(&mut bytes).await.unwrap();
        server.abort();
        let _ = server.await;

        let response = String::from_utf8(bytes).unwrap();
        let (headers, _) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 405 "));
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("allow: GET"))
        );
        assert!(headers.lines().any(|line| {
            line.eq_ignore_ascii_case("cache-control: private, no-store, max-age=0")
        }));
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("pragma: no-cache"))
        );
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("x-content-type-options: nosniff"))
        );
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("referrer-policy: no-referrer"))
        );
    }

    #[tokio::test]
    async fn valid_route_fetches_twice_with_same_hash_and_returns_ics() {
        let (status, body, hashes) = run_route(vec![snapshot("Fixture calendar"); 2]).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(body.contains("SUMMARY:Fixture event\r\n"));
        assert_eq!(hashes, vec![expected_hash(), expected_hash()]);
    }

    #[tokio::test]
    async fn changed_second_snapshot_fails_without_leaking_ics() {
        let (status, body, hashes) = run_route(vec![snapshot("Before"), snapshot("After")]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "calendar_unavailable");
        assert!(!body.contains("BEGIN:VCALENDAR"));
        assert_eq!(hashes, vec![expected_hash(), expected_hash()]);
    }

    #[tokio::test]
    async fn null_or_malformed_second_snapshot_fails_without_leaking_ics() {
        for invalid in [
            serde_json::Value::Null,
            serde_json::json!({"label": "broken"}),
        ] {
            let (status, body, hashes) = run_route(vec![snapshot("Stable"), invalid]).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(body, "calendar_unavailable");
            assert!(!body.contains("BEGIN:VCALENDAR"));
            assert_eq!(hashes, vec![expected_hash(), expected_hash()]);
        }
    }

    #[tokio::test]
    async fn unavailable_uses_private_headers() {
        let response = unavailable();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_privacy_headers(&response);
    }

    fn assert_privacy_headers(response: &Response) {
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store, max-age=0"
        );
        assert_eq!(response.headers()[header::PRAGMA], "no-cache");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/plain; charset=utf-8"
        );
    }
}
