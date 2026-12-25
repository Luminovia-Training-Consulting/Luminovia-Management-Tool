//! Server-Sent Events (SSE) invalidation hub for `/functions/v1/portal-api/events`.
//! Emits metadata-only invalidation hints (zero message text, zero PII) after
//! verifying the caller's bearer JWT via Supabase Auth.

use super::Failure;
use crate::finance::repository::DashboardRepository;
use axum::{
    body::Body,
    extract::Request,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use bytes::Bytes;
use http_body::Frame;
use luminovia_domain::identifiers::{is_uuid_lower, uuid_lower};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    convert::Infallible,
    pin::Pin,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};
use tokio::sync::{broadcast, mpsc, watch};

pub(crate) const PORTAL_EVENTS_CHANNEL: &str = "luminovia_portal_events";
pub(crate) const EVENTS_PATH: &str = "/functions/v1/portal-api/events";

pub(crate) const MAX_SSE_CONNECTIONS: usize = 512;
pub(crate) const MAX_SSE_PER_USER: usize = 8;

const BROADCAST_CAPACITY: usize = 1024;
const STREAM_BUFFER_CAPACITY: usize = 64;
const MAX_ROOMS: usize = 16;
const MAX_QUERY_LEN: usize = 2048;
const MAX_PAYLOAD_BYTES: usize = 7500;
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(20);
const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
const KEEPALIVE_FRAME: Bytes = Bytes::from_static(b": keepalive\n\n");

/// Metadata-only invalidation hint delivered over SSE.
/// Never carries message plaintext, profile fields, emails, or credentials.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct PortalEvent {
    pub(crate) kind: String,
    pub(crate) room_id: Option<String>,
    pub(crate) user_id: Option<String>,
    pub(crate) seq: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IncomingEvent {
    kind: String,
    #[serde(default)]
    room_id: Option<String>,
    #[serde(default)]
    user_id: Option<String>,
}

struct UserStreamState {
    count: usize,
    revoke_tx: watch::Sender<u64>,
}

struct HubCounters {
    total: usize,
    users: HashMap<String, UserStreamState>,
}

/// Shared in-process broadcast hub enforcing global/per-user caps, shutdown,
/// and immediate per-user stream revocation.
pub(crate) struct SseHub {
    tx: broadcast::Sender<PortalEvent>,
    seq: AtomicU64,
    max_connections: usize,
    max_per_user: usize,
    shutdown: watch::Receiver<bool>,
    counters: Mutex<HubCounters>,
    keepalive_interval: Duration,
}

impl SseHub {
    pub(crate) fn new(shutdown: watch::Receiver<bool>) -> Self {
        Self::with_limits(
            shutdown,
            MAX_SSE_CONNECTIONS,
            MAX_SSE_PER_USER,
            KEEPALIVE_INTERVAL,
        )
    }

    fn with_limits(
        shutdown: watch::Receiver<bool>,
        max_connections: usize,
        max_per_user: usize,
        keepalive_interval: Duration,
    ) -> Self {
        let (tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        Self {
            tx,
            seq: AtomicU64::new(0),
            max_connections,
            max_per_user,
            shutdown,
            counters: Mutex::new(HubCounters {
                total: 0,
                users: HashMap::new(),
            }),
            keepalive_interval,
        }
    }

    fn next_seq(&self) -> u64 {
        self.seq.fetch_add(1, Ordering::Relaxed).saturating_add(1)
    }

    /// Validate a JSON notification payload against the closed hint allowlist
    /// and publish it to active SSE subscribers. Malformed or unknown payloads
    /// are dropped without echoing payload contents to logs.
    pub(crate) fn publish_payload(&self, payload: &str) -> bool {
        let Some((kind, room_id, user_id)) = parse_payload(payload) else {
            tracing::warn!(
                target: "luminovia_api::sse",
                "ignored invalid portal event payload"
            );
            return false;
        };
        let event = PortalEvent {
            kind,
            room_id,
            user_id,
            seq: self.next_seq(),
        };
        let _ = self.tx.send(event);
        true
    }

    /// Broadcast a `resync` hint to all active authenticated streams.
    pub(crate) fn broadcast_resync(&self) {
        let event = PortalEvent {
            kind: "resync".to_owned(),
            room_id: None,
            user_id: None,
            seq: self.next_seq(),
        };
        let _ = self.tx.send(event);
    }

    /// Immediately terminate every open SSE stream owned by `user_id`.
    pub(crate) fn disconnect_user(&self, user_id: &str) {
        let Ok(canonical) = uuid_lower(user_id) else {
            return;
        };
        let counters = self.counters.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = counters.users.get(&canonical) {
            entry
                .revoke_tx
                .send_modify(|epoch| *epoch = epoch.wrapping_add(1));
        }
    }

    fn try_acquire(self: &Arc<Self>, user_id: &str) -> Result<StreamRegistration, Failure> {
        if *self.shutdown.borrow() {
            return Err((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"));
        }
        let mut counters = self.counters.lock().unwrap_or_else(PoisonError::into_inner);
        if counters.total >= self.max_connections {
            return Err((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"));
        }
        let revoke_rx = if let Some(entry) = counters.users.get_mut(user_id) {
            if entry.count >= self.max_per_user {
                return Err((StatusCode::TOO_MANY_REQUESTS, "rate_limited"));
            }
            entry.count += 1;
            entry.revoke_tx.subscribe()
        } else {
            if self.max_per_user == 0 {
                return Err((StatusCode::TOO_MANY_REQUESTS, "rate_limited"));
            }
            let (revoke_tx, revoke_rx) = watch::channel(0_u64);
            counters.users.insert(
                user_id.to_owned(),
                UserStreamState {
                    count: 1,
                    revoke_tx,
                },
            );
            revoke_rx
        };
        counters.total += 1;
        let events_rx = self.tx.subscribe();
        let shutdown_rx = self.shutdown.clone();
        drop(counters);
        Ok(StreamRegistration {
            guard: StreamGuard {
                hub: Arc::clone(self),
                user_id: user_id.to_owned(),
            },
            channels: StreamChannels {
                revoke_rx,
                events_rx,
                shutdown_rx,
            },
        })
    }

    #[cfg(test)]
    fn active_counts(&self, user_id: &str) -> (usize, usize) {
        let counters = self.counters.lock().unwrap_or_else(PoisonError::into_inner);
        let user = counters.users.get(user_id).map_or(0, |entry| entry.count);
        (counters.total, user)
    }
}

struct StreamGuard {
    hub: Arc<SseHub>,
    user_id: String,
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        let mut counters = self
            .hub
            .counters
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        counters.total = counters.total.saturating_sub(1);
        if let Some(entry) = counters.users.get_mut(&self.user_id) {
            entry.count = entry.count.saturating_sub(1);
            if entry.count == 0 {
                counters.users.remove(&self.user_id);
            }
        }
    }
}

struct StreamChannels {
    revoke_rx: watch::Receiver<u64>,
    events_rx: broadcast::Receiver<PortalEvent>,
    shutdown_rx: watch::Receiver<bool>,
}

struct StreamRegistration {
    guard: StreamGuard,
    channels: StreamChannels,
}

struct SseBody {
    rx: mpsc::Receiver<Bytes>,
    _guard: StreamGuard,
}

impl http_body::Body for SseBody {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some(chunk)) => Poll::Ready(Some(Ok(Frame::data(chunk)))),
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }
}

fn parse_payload(raw: &str) -> Option<(String, Option<String>, Option<String>)> {
    if raw.len() > MAX_PAYLOAD_BYTES {
        return None;
    }
    let parsed: IncomingEvent = serde_json::from_str(raw).ok()?;
    match parsed.kind.as_str() {
        "notification" | "roles_changed" => {
            if parsed.room_id.is_some() {
                return None;
            }
            let user_id = uuid_lower(parsed.user_id.as_deref()?).ok()?;
            Some((parsed.kind, None, Some(user_id)))
        }
        "chat_revoked" => {
            let room_id = uuid_lower(parsed.room_id.as_deref()?).ok()?;
            let user_id = uuid_lower(parsed.user_id.as_deref()?).ok()?;
            Some((parsed.kind, Some(room_id), Some(user_id)))
        }
        "chat_message" | "chat_member" => {
            if parsed.user_id.is_some() {
                return None;
            }
            let room_id = uuid_lower(parsed.room_id.as_deref()?).ok()?;
            Some((parsed.kind, Some(room_id), None))
        }
        "resync" => {
            if parsed.room_id.is_some() || parsed.user_id.is_some() {
                return None;
            }
            Some((parsed.kind, None, None))
        }
        _ => None,
    }
}

fn should_deliver(
    event: &PortalEvent,
    session_user_id: &str,
    requested_rooms: &BTreeSet<String>,
) -> bool {
    match event.kind.as_str() {
        "notification" | "chat_revoked" | "roles_changed" => {
            event.user_id.as_deref() == Some(session_user_id)
        }
        "chat_message" | "chat_member" => event
            .room_id
            .as_deref()
            .is_some_and(|room| requested_rooms.contains(room)),
        "resync" => true,
        _ => false,
    }
}

fn format_sse_frame(event: &PortalEvent) -> Option<Bytes> {
    let json = serde_json::to_string(event).ok()?;
    Some(Bytes::from(format!(
        "event: {}\ndata: {json}\n\n",
        event.kind
    )))
}

fn parse_rooms(query: Option<&str>) -> Result<BTreeSet<String>, Failure> {
    const INVALID: Failure = (StatusCode::BAD_REQUEST, "invalid_request");
    let Some(query) = query else {
        return Ok(BTreeSet::new());
    };
    if query.is_empty() {
        return Ok(BTreeSet::new());
    }
    if query.len() > MAX_QUERY_LEN {
        return Err(INVALID);
    }
    let mut raw_rooms: Option<String> = None;
    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        if key != "rooms" || raw_rooms.is_some() {
            return Err(INVALID);
        }
        raw_rooms = Some(value.into_owned());
    }
    let Some(raw) = raw_rooms else {
        return Ok(BTreeSet::new());
    };
    if raw.is_empty() {
        return Err(INVALID);
    }
    let mut rooms = BTreeSet::new();
    for (idx, entry) in raw.split(',').enumerate() {
        if idx >= MAX_ROOMS || !is_uuid_lower(entry) {
            return Err(INVALID);
        }
        rooms.insert(entry.to_owned());
    }
    Ok(rooms)
}

async fn pump_stream(
    mut channels: StreamChannels,
    tx: mpsc::Sender<Bytes>,
    session_user_id: String,
    requested_rooms: BTreeSet<String>,
    hub: Arc<SseHub>,
) {
    if *channels.shutdown_rx.borrow() {
        return;
    }
    // Emit an initial comment frame so reverse proxies flush headers immediately.
    if tx.try_send(KEEPALIVE_FRAME).is_err() {
        return;
    }
    let mut ticker = tokio::time::interval(hub.keepalive_interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ticker.tick().await;
    loop {
        tokio::select! {
            biased;
            _ = crate::server::wait_for_shutdown(&mut channels.shutdown_rx) => break,
            _ = channels.revoke_rx.changed() => break,
            _ = tx.closed() => break,
            _ = ticker.tick() => {
                if tx.try_send(KEEPALIVE_FRAME).is_err() {
                    break;
                }
            }
            received = channels.events_rx.recv() => {
                match received {
                    Ok(event) => {
                        if !should_deliver(&event, &session_user_id, &requested_rooms) {
                            continue;
                        }
                        let Some(frame) = format_sse_frame(&event) else {
                            continue;
                        };
                        if tx.try_send(frame).is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let resync = PortalEvent {
                            kind: "resync".to_owned(),
                            room_id: None,
                            user_id: None,
                            seq: hub.next_seq(),
                        };
                        if let Some(frame) = format_sse_frame(&resync)
                            && tx.try_send(frame).is_err()
                        {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
}

fn open_sse_response(
    registration: StreamRegistration,
    session_user_id: String,
    requested_rooms: BTreeSet<String>,
    hub: Arc<SseHub>,
) -> Response {
    let (tx, rx) = mpsc::channel(STREAM_BUFFER_CAPACITY);
    let StreamRegistration { guard, channels } = registration;
    tokio::spawn(pump_stream(
        channels,
        tx,
        session_user_id,
        requested_rooms,
        hub,
    ));
    let mut response = Response::new(Body::new(SseBody { rx, _guard: guard }));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, private"),
    );
    headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    response
}

/// Handle `GET` and `OPTIONS` for `/functions/v1/portal-api/events` before
/// `decision::resolve`. Bearer JWTs are verified exclusively from the
/// `Authorization` header and never from query parameters.
pub(super) async fn dispatch(
    request: Request,
    dashboard: &DashboardRepository,
    sse_hub: Arc<SseHub>,
    headers: &mut HeaderMap,
) -> Result<Response, Failure> {
    const ALLOW: &str = "GET, OPTIONS";
    headers.insert(header::ALLOW, HeaderValue::from_static(ALLOW));
    if headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN) {
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static(ALLOW),
        );
    }
    match *request.method() {
        Method::OPTIONS => return Ok(StatusCode::NO_CONTENT.into_response()),
        Method::GET => {}
        _ => return Err((StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")),
    }
    let auth = super::super::bearer(request.headers())
        .filter(|value| !value.as_bytes()[7..].starts_with(b"lvp_"))
        .ok_or((StatusCode::UNAUTHORIZED, "authentication_required"))?;
    let requested_rooms = parse_rooms(request.uri().query())?;
    let session = tokio::time::timeout(AUTH_TIMEOUT, dashboard.direct_session(auth))
        .await
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?
        .map_err(|status| match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                (StatusCode::UNAUTHORIZED, "authentication_required")
            }
            _ => (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"),
        })?;
    let session_user_id = session.actor.to_string();
    let registration = sse_hub.try_acquire(&session_user_id)?;
    Ok(open_sse_response(
        registration,
        session_user_id,
        requested_rooms,
        sse_hub,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, extract::State, routing::get};
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use http_body_util::BodyExt as _;
    use luminovia_domain::problem::ApiError;
    use serde_json::json;
    use tokio::net::TcpListener;

    const U1: &str = "11111111-1111-4111-8111-111111111111";
    const U2: &str = "22222222-2222-4222-8222-222222222222";
    const R1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    const R2: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    const ORIGIN: &str = "https://portal.example.invalid";

    fn bearer_jwt(issuer: &str, uid: &str, sid: &str) -> String {
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&json!({
                "sub": uid,
                "iss": issuer,
                "aud": "authenticated",
                "role": "authenticated",
                "session_id": sid,
                "exp": 4_102_444_800u64,
                "aal": "aal2"
            }))
            .unwrap_or_default(),
        );
        format!("Bearer {header}.{payload}.sig")
    }

    async fn spawn_mock_gotrue(uid: &'static str) -> Result<(String, watch::Sender<bool>), String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let app = Router::new()
            .route(
                "/auth/v1/user",
                get(|State(user_id): State<&'static str>| async move {
                    axum::Json(json!({
                        "id": user_id,
                        "role": "authenticated",
                        "aud": "authenticated",
                        "is_anonymous": false,
                        "email": "user@example.invalid",
                        "email_confirmed_at": "2026-01-01T00:00:00Z"
                    }))
                }),
            )
            .with_state(uid);
        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    crate::server::wait_for_shutdown(&mut stop_rx).await;
                })
                .await;
        });
        Ok((format!("http://{addr}"), stop_tx))
    }

    async fn run_event_request(
        request: Request,
        dashboard: &DashboardRepository,
        sse_hub: Arc<SseHub>,
    ) -> Response {
        let allowed = HeaderValue::from_static(ORIGIN);
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store, private"),
        );
        headers.insert(header::VARY, HeaderValue::from_static("Origin"));
        let result = match super::super::apply_cors(request.headers(), &allowed, &mut headers) {
            Ok(()) => dispatch(request, dashboard, sse_hub, &mut headers).await,
            Err(err) => Err(err),
        };
        let mut response = match result {
            Ok(resp) => resp,
            Err((status, slug)) => ApiError::from_slug(status, slug)
                .with_request_id(1)
                .into_response(),
        };
        response.headers_mut().extend(headers);
        response
    }

    async fn read_next_chunk(body: &mut Body) -> Option<String> {
        tokio::time::timeout(Duration::from_secs(2), body.frame())
            .await
            .ok()??
            .ok()?
            .into_data()
            .ok()
            .and_then(|bytes| String::from_utf8(bytes.to_vec()).ok())
    }

    #[tokio::test]
    async fn auth_cors_method_and_rooms_validation() {
        let (base, stop_mock) = spawn_mock_gotrue(U1).await.unwrap();
        let issuer = format!("{base}/auth/v1");
        let dashboard = DashboardRepository::new(&base, "sb_publishable_test").unwrap();
        let (_stop_tx, stop_rx) = watch::channel(false);
        let hub = Arc::new(SseHub::new(stop_rx));

        // Preflight from allowed origin succeeds; foreign origin fails with 403.
        let ok_preflight = run_event_request(
            Request::builder()
                .method(Method::OPTIONS)
                .uri(EVENTS_PATH)
                .header(header::ORIGIN, ORIGIN)
                .body(Body::empty())
                .unwrap(),
            &dashboard,
            Arc::clone(&hub),
        )
        .await;
        assert_eq!(ok_preflight.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            ok_preflight
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some(&HeaderValue::from_static(ORIGIN))
        );
        assert_eq!(
            ok_preflight
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_METHODS),
            Some(&HeaderValue::from_static("GET, OPTIONS"))
        );
        assert_eq!(
            ok_preflight.headers().get(header::CACHE_CONTROL),
            Some(&HeaderValue::from_static("no-store, private"))
        );
        assert_eq!(
            ok_preflight.headers().get(header::VARY),
            Some(&HeaderValue::from_static("Origin"))
        );

        let bad_origin = run_event_request(
            Request::builder()
                .method(Method::GET)
                .uri(EVENTS_PATH)
                .header(header::ORIGIN, "https://evil.example.invalid")
                .body(Body::empty())
                .unwrap(),
            &dashboard,
            Arc::clone(&hub),
        )
        .await;
        assert_eq!(bad_origin.status(), StatusCode::FORBIDDEN);

        // Wrong method returns 405 with Allow header.
        let wrong_method = run_event_request(
            Request::builder()
                .method(Method::POST)
                .uri(EVENTS_PATH)
                .body(Body::empty())
                .unwrap(),
            &dashboard,
            Arc::clone(&hub),
        )
        .await;
        assert_eq!(wrong_method.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            wrong_method.headers().get(header::ALLOW),
            Some(&HeaderValue::from_static("GET, OPTIONS"))
        );

        // Missing, malformed, and lvp_ tokens are rejected with 401.
        for auth in [
            None,
            Some("Basic dXNlcjpwYXNz"),
            Some("Bearer "),
            Some("Bearer bad token"),
            Some(
                "Bearer lvp_11111111-1111-4111-8111-111111111111_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            ),
        ] {
            let mut req = Request::builder().method(Method::GET).uri(EVENTS_PATH);
            if let Some(value) = auth {
                req = req.header(header::AUTHORIZATION, value);
            }
            let res = run_event_request(
                req.body(Body::empty()).unwrap(),
                &dashboard,
                Arc::clone(&hub),
            )
            .await;
            assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        }

        // Token in query params and invalid rooms values are rejected with 400.
        let jwt = bearer_jwt(&issuer, U1, "sid-1");
        let raw_token = jwt.strip_prefix("Bearer ").unwrap_or(&jwt);
        let many_rooms = std::iter::repeat_n(R1, MAX_ROOMS + 1)
            .collect::<Vec<_>>()
            .join(",");
        for bad_query in [
            format!("token={raw_token}"),
            "rooms=".to_owned(),
            format!("rooms={}", R1.to_ascii_uppercase()),
            "rooms=not-a-uuid".to_owned(),
            format!("rooms={R1},"),
            format!("rooms={R1}&rooms={R2}"),
            format!("rooms={many_rooms}"),
            format!("rooms={R1}&extra=1"),
        ] {
            let res = run_event_request(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!("{EVENTS_PATH}?{bad_query}"))
                    .header(header::AUTHORIZATION, &jwt)
                    .body(Body::empty())
                    .unwrap(),
                &dashboard,
                Arc::clone(&hub),
            )
            .await;
            assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{bad_query}");
        }

        // Valid JWT and valid rooms open an SSE stream with required headers.
        let mut ok_stream = run_event_request(
            Request::builder()
                .method(Method::GET)
                .uri(format!("{EVENTS_PATH}?rooms={R1}"))
                .header(header::ORIGIN, ORIGIN)
                .header(header::AUTHORIZATION, &jwt)
                .body(Body::empty())
                .unwrap(),
            &dashboard,
            Arc::clone(&hub),
        )
        .await;
        assert_eq!(ok_stream.status(), StatusCode::OK);
        assert_eq!(
            ok_stream.headers().get(header::CONTENT_TYPE),
            Some(&HeaderValue::from_static(
                "text/event-stream; charset=utf-8"
            ))
        );
        assert_eq!(
            ok_stream.headers().get("x-accel-buffering"),
            Some(&HeaderValue::from_static("no"))
        );
        assert_eq!(
            ok_stream.headers().get(header::CACHE_CONTROL),
            Some(&HeaderValue::from_static("no-store, private"))
        );
        assert_eq!(
            ok_stream.headers().get(header::VARY),
            Some(&HeaderValue::from_static("Origin"))
        );
        assert_eq!(
            read_next_chunk(ok_stream.body_mut()).await.as_deref(),
            Some(": keepalive\n\n")
        );
        drop(ok_stream);
        assert_eq!(hub.active_counts(U1), (0, 0));

        let _ = stop_mock.send(true);
    }

    #[test]
    fn parse_payload_filtering_and_sse_frame_format() {
        assert_eq!(
            parse_payload(&format!(
                r#"{{"kind":"notification","user_id":"{}"}}"#,
                U1.to_ascii_uppercase()
            )),
            Some(("notification".to_owned(), None, Some(U1.to_owned())))
        );
        assert_eq!(
            parse_payload(&format!(r#"{{"kind":"chat_message","room_id":"{R1}"}}"#)),
            Some(("chat_message".to_owned(), Some(R1.to_owned()), None))
        );
        assert_eq!(
            parse_payload(&format!(
                r#"{{"kind":"chat_revoked","room_id":"{R1}","user_id":"{U2}"}}"#
            )),
            Some((
                "chat_revoked".to_owned(),
                Some(R1.to_owned()),
                Some(U2.to_owned())
            ))
        );
        assert_eq!(
            parse_payload(r#"{"kind":"resync"}"#),
            Some(("resync".to_owned(), None, None))
        );
        // Reject unknown kinds, extra PII fields, or missing/mismatched identifiers.
        for rejected in [
            r#"{"kind":"unknown"}"#,
            &format!(r#"{{"kind":"chat_message","room_id":"{R1}","body":"secret"}}"#),
            &format!(r#"{{"kind":"notification","room_id":"{R1}","user_id":"{U1}"}}"#),
            &format!(r#"{{"kind":"chat_message","room_id":"{R1}","user_id":"{U1}"}}"#),
            r#"{"kind":"chat_revoked","room_id":"bad","user_id":"11111111-1111-4111-8111-111111111111"}"#,
            r#"{"kind":"resync","user_id":"11111111-1111-4111-8111-111111111111"}"#,
        ] {
            assert_eq!(parse_payload(rejected), None, "{rejected}");
        }

        let rooms = BTreeSet::from([R1.to_owned()]);
        let notif_u1 = PortalEvent {
            kind: "notification".to_owned(),
            room_id: None,
            user_id: Some(U1.to_owned()),
            seq: 1,
        };
        let notif_u2 = PortalEvent {
            user_id: Some(U2.to_owned()),
            ..notif_u1.clone()
        };
        let revoked_u1 = PortalEvent {
            kind: "chat_revoked".to_owned(),
            room_id: Some(R2.to_owned()),
            user_id: Some(U1.to_owned()),
            seq: 2,
        };
        let roles_u1 = PortalEvent {
            kind: "roles_changed".to_owned(),
            room_id: None,
            user_id: Some(U1.to_owned()),
            seq: 3,
        };
        let msg_r1 = PortalEvent {
            kind: "chat_message".to_owned(),
            room_id: Some(R1.to_owned()),
            user_id: None,
            seq: 4,
        };
        let msg_r2 = PortalEvent {
            kind: "chat_member".to_owned(),
            room_id: Some(R2.to_owned()),
            user_id: None,
            seq: 5,
        };
        let resync = PortalEvent {
            kind: "resync".to_owned(),
            room_id: None,
            user_id: None,
            seq: 6,
        };
        assert!(should_deliver(&notif_u1, U1, &rooms));
        assert!(!should_deliver(&notif_u2, U1, &rooms));
        assert!(should_deliver(&revoked_u1, U1, &rooms));
        assert!(!should_deliver(&revoked_u1, U2, &rooms));
        assert!(should_deliver(&roles_u1, U1, &rooms));
        assert!(!should_deliver(&roles_u1, U2, &rooms));
        assert!(should_deliver(&msg_r1, U1, &rooms));
        assert!(!should_deliver(&msg_r2, U1, &rooms));
        assert!(should_deliver(&resync, U2, &BTreeSet::new()));

        let frame = format_sse_frame(&msg_r1).unwrap();
        assert_eq!(
            String::from_utf8(frame.to_vec()).unwrap(),
            format!(
                "event: chat_message\ndata: {{\"kind\":\"chat_message\",\"room_id\":\"{R1}\",\"user_id\":null,\"seq\":4}}\n\n"
            )
        );
    }

    #[tokio::test]
    async fn caps_filtering_disconnect_resync_and_shutdown() {
        let (stop_tx, stop_rx) = watch::channel(false);
        let hub = Arc::new(SseHub::with_limits(stop_rx, 3, 2, Duration::from_secs(60)));

        let reg1 = hub.try_acquire(U1).unwrap();
        let reg2 = hub.try_acquire(U1).unwrap();
        // Per-user cap enforced.
        assert_eq!(
            hub.try_acquire(U1).err(),
            Some((StatusCode::TOO_MANY_REQUESTS, "rate_limited"))
        );
        let reg3 = hub.try_acquire(U2).unwrap();
        // Global cap enforced.
        assert_eq!(
            hub.try_acquire("33333333-3333-4333-8333-333333333333")
                .err(),
            Some((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))
        );
        assert_eq!(hub.active_counts(U1), (3, 2));
        assert_eq!(hub.active_counts(U2), (3, 1));

        let mut resp1 = open_sse_response(
            reg1,
            U1.to_owned(),
            BTreeSet::from([R1.to_owned()]),
            Arc::clone(&hub),
        );
        let mut resp2 = open_sse_response(reg2, U1.to_owned(), BTreeSet::new(), Arc::clone(&hub));
        let mut resp3 = open_sse_response(
            reg3,
            U2.to_owned(),
            BTreeSet::from([R2.to_owned()]),
            Arc::clone(&hub),
        );
        assert_eq!(
            resp1.headers().get(header::CONTENT_TYPE),
            Some(&HeaderValue::from_static(
                "text/event-stream; charset=utf-8"
            ))
        );
        assert_eq!(
            resp1.headers().get("x-accel-buffering"),
            Some(&HeaderValue::from_static("no"))
        );
        assert_eq!(
            read_next_chunk(resp1.body_mut()).await.as_deref(),
            Some(": keepalive\n\n")
        );
        assert_eq!(
            read_next_chunk(resp2.body_mut()).await.as_deref(),
            Some(": keepalive\n\n")
        );
        assert_eq!(
            read_next_chunk(resp3.body_mut()).await.as_deref(),
            Some(": keepalive\n\n")
        );

        // Publish events: R1 message goes only to resp1; U2 notification goes only to resp3; resync goes to all.
        assert!(hub.publish_payload(&format!(r#"{{"kind":"chat_message","room_id":"{R1}"}}"#)));
        assert!(hub.publish_payload(&format!(r#"{{"kind":"notification","user_id":"{U2}"}}"#)));
        hub.broadcast_resync();

        let r1_msg = read_next_chunk(resp1.body_mut()).await.unwrap();
        assert!(r1_msg.starts_with("event: chat_message\ndata: "));
        assert!(r1_msg.contains(R1));
        let r1_resync = read_next_chunk(resp1.body_mut()).await.unwrap();
        assert!(r1_resync.starts_with("event: resync\ndata: "));

        // resp2 has no rooms and is U1, so it receives only resync.
        let r2_resync = read_next_chunk(resp2.body_mut()).await.unwrap();
        assert!(r2_resync.starts_with("event: resync\ndata: "));

        let r3_notif = read_next_chunk(resp3.body_mut()).await.unwrap();
        assert!(r3_notif.starts_with("event: notification\ndata: "));
        assert!(r3_notif.contains(U2));
        let r3_resync = read_next_chunk(resp3.body_mut()).await.unwrap();
        assert!(r3_resync.starts_with("event: resync\ndata: "));

        // disconnect_user terminates only U1 streams; dropping them decrements counters.
        hub.disconnect_user(U1);
        assert!(read_next_chunk(resp1.body_mut()).await.is_none());
        assert!(read_next_chunk(resp2.body_mut()).await.is_none());
        drop(resp1);
        drop(resp2);
        assert_eq!(hub.active_counts(U1), (1, 0));
        assert_eq!(hub.active_counts(U2), (1, 1));

        // Shutdown terminates remaining stream and rejects new connections.
        let _ = stop_tx.send(true);
        assert!(read_next_chunk(resp3.body_mut()).await.is_none());
        drop(resp3);
        assert_eq!(hub.active_counts(U2), (0, 0));
        assert_eq!(
            hub.try_acquire(U2).err(),
            Some((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))
        );
    }
}
