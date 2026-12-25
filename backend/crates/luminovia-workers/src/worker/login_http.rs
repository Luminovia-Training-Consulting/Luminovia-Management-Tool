use super::http_common::{self, is_json_content_type, single_header};
use super::{dispatch::Worker, login_auth::Auth};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::Response,
};
use http_body_util::{BodyExt, Limited};
use hyper::{Request, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use luminovia_db::invoice_repository::entry_worker::LoginAttempt;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    net::{IpAddr, Ipv4Addr},
    num::NonZeroU32,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::net::UnixStream;

const MAX_BODY: usize = 1024;
const FAILURE: &str = "invalid_credentials";
const DEFAULT_LOGIN_PER_MIN: u32 = 120;
const MAX_RATE_LIMIT_BUCKETS: usize = 4096;
const WINDOW_NS: u128 = 60_000_000_000;

struct TokenBucket {
    tokens_scaled: u128,
    last_refill: Instant,
}

pub(super) struct LoginRateLimiter {
    enabled: bool,
    trust_proxy: bool,
    rate_per_min: u128,
    capacity_scaled: u128,
    full_refill: Duration,
    buckets: Mutex<HashMap<IpAddr, TokenBucket>>,
}

fn env_flag(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(val) => match val.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => default,
        },
        Err(_) => default,
    }
}

fn parse_rate_limit_env(name: &str, default: u32) -> NonZeroU32 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .and_then(NonZeroU32::new)
        .or_else(|| NonZeroU32::new(default))
        .unwrap_or(NonZeroU32::MIN)
}

fn parse_optional_burst_env(name: &str) -> Option<NonZeroU32> {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .and_then(NonZeroU32::new)
}

impl LoginRateLimiter {
    pub(super) fn from_env() -> Self {
        let per_min =
            parse_rate_limit_env("PORTAL_RATE_LIMIT_LOGIN_PER_MIN", DEFAULT_LOGIN_PER_MIN);
        let burst = parse_optional_burst_env("PORTAL_RATE_LIMIT_LOGIN_BURST").unwrap_or(per_min);
        Self::new(
            env_flag("PORTAL_RATE_LIMIT_ENABLED", true),
            env_flag("PORTAL_RATE_LIMIT_TRUST_PROXY", false),
            per_min,
            burst,
        )
    }

    pub(super) fn new(
        enabled: bool,
        trust_proxy: bool,
        per_min: NonZeroU32,
        burst: NonZeroU32,
    ) -> Self {
        let rate_per_min = u128::from(per_min.get());
        let capacity = u128::from(burst.get());
        let full_ns = capacity
            .saturating_mul(WINDOW_NS)
            .div_ceil(rate_per_min)
            .min(u128::from(u64::MAX));
        Self {
            enabled,
            trust_proxy,
            rate_per_min,
            capacity_scaled: capacity.saturating_mul(WINDOW_NS),
            full_refill: Duration::from_nanos(full_ns as u64),
            buckets: Mutex::new(HashMap::new()),
        }
    }

    fn client_key(&self, headers: &HeaderMap) -> IpAddr {
        if self.trust_proxy
            && let Some(raw) = single_header(headers, "x-real-ip")
            && let Ok(ip) = raw.trim().parse::<IpAddr>()
        {
            return ip.to_canonical();
        }
        IpAddr::V4(Ipv4Addr::UNSPECIFIED)
    }

    fn check(&self, key: IpAddr, now: Instant) -> Result<(), u64> {
        if !self.enabled {
            return Ok(());
        }
        let mut map = match self.buckets.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if !map.contains_key(&key) && map.len() >= MAX_RATE_LIMIT_BUCKETS {
            map.retain(|_, bucket| {
                now.saturating_duration_since(bucket.last_refill) < self.full_refill
            });
            if map.len() >= MAX_RATE_LIMIT_BUCKETS
                && let Some(oldest) = map
                    .iter()
                    .min_by_key(|(_, bucket)| bucket.last_refill)
                    .map(|(ip, _)| *ip)
            {
                map.remove(&oldest);
            }
        }
        let bucket = map.entry(key).or_insert(TokenBucket {
            tokens_scaled: self.capacity_scaled,
            last_refill: now,
        });
        let elapsed_ns = now.saturating_duration_since(bucket.last_refill).as_nanos();
        if elapsed_ns > 0 {
            let added = elapsed_ns.saturating_mul(self.rate_per_min);
            bucket.tokens_scaled = bucket
                .tokens_scaled
                .saturating_add(added)
                .min(self.capacity_scaled);
            bucket.last_refill = now;
        }
        if bucket.tokens_scaled >= WINDOW_NS {
            bucket.tokens_scaled -= WINDOW_NS;
            return Ok(());
        }
        let deficit = WINDOW_NS - bucket.tokens_scaled;
        let wait_ns = deficit.div_ceil(self.rate_per_min);
        let retry_after = wait_ns.div_ceil(1_000_000_000).max(1);
        Err(u64::try_from(retry_after).unwrap_or(u64::MAX))
    }
}

pub(super) async fn serve(
    stream: UnixStream,
    worker: Arc<Worker>,
    auth: Arc<Auth>,
    limiter: Arc<LoginRateLimiter>,
) {
    let service = service_fn(move |request| {
        let worker = worker.clone();
        let auth = auth.clone();
        let limiter = limiter.clone();
        async move { Ok::<_, io::Error>(handle(request, worker, auth, limiter).await) }
    });
    let mut connection = http1::Builder::new();
    connection.keep_alive(false);
    let _ = connection
        .serve_connection(TokioIo::new(stream), service)
        .await;
}

fn gotrue_breaker() -> &'static super::site::CircuitBreaker {
    static BREAKER: std::sync::OnceLock<super::site::CircuitBreaker> = std::sync::OnceLock::new();
    BREAKER.get_or_init(|| super::site::CircuitBreaker::new(5, Duration::from_secs(30)))
}

async fn sign_in_guarded(
    breaker: &super::site::CircuitBreaker,
    call: impl AsyncFnOnce() -> Result<super::login_auth::Session, u16>,
) -> Result<super::login_auth::Session, u16> {
    if !breaker.allow() {
        return Err(503);
    }
    let result = call().await;
    match result {
        Ok(_) | Err(401 | 429) => breaker.record_success(),
        Err(_) => breaker.record_failure(),
    }
    result
}

async fn handle(
    request: Request<hyper::body::Incoming>,
    worker: Arc<Worker>,
    auth: Arc<Auth>,
    limiter: Arc<LoginRateLimiter>,
) -> Response<Body> {
    respond(
        request.map(Body::new),
        auth.origin(),
        &limiter,
        async |attempt| worker.reserve_login(attempt).await,
        async |email, password| {
            sign_in_guarded(gotrue_breaker(), async || {
                auth.sign_in(email, password).await
            })
            .await
        },
        async |id| worker.profile_active(id).await,
    )
    .await
}

async fn respond(
    request: Request<Body>,
    portal_origin: &str,
    limiter: &LoginRateLimiter,
    reserve: impl AsyncFnOnce(LoginAttempt) -> super::dispatch::Reply,
    sign_in: impl AsyncFnOnce(&str, &str) -> Result<super::login_auth::Session, u16>,
    active: impl AsyncFnOnce(String) -> super::dispatch::Reply,
) -> Response<Body> {
    if request.uri().path() != "/functions/v1/human-login" {
        return http_common::body_response(StatusCode::NOT_FOUND, Body::empty(), HeaderMap::new());
    }
    let headers = request.headers();
    let origin_present = headers.contains_key("origin");
    let origin = single_header(headers, "origin");
    let allowed_origin = origin.filter(|value| *value == portal_origin);
    let mut response_headers = allowed_origin
        .map(|origin| http_common::cors_headers(origin, "POST, OPTIONS", None))
        .unwrap_or_default();
    http_common::secure_headers(&mut response_headers, None);
    response_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let method = request.method().clone();
    if origin_present && allowed_origin.is_none() {
        return http_common::secure_error(StatusCode::FORBIDDEN, FAILURE, Some(response_headers));
    }
    if method == Method::OPTIONS {
        return http_common::body_response(StatusCode::NO_CONTENT, Body::empty(), response_headers);
    }
    if method != Method::POST {
        return http_common::secure_error(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            Some(response_headers),
        );
    }
    let client_key = limiter.client_key(headers);
    if let Err(retry_after_secs) = limiter.check(client_key, Instant::now()) {
        response_headers.insert(header::RETRY_AFTER, HeaderValue::from(retry_after_secs));
        let mut response = http_common::secure_error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            Some(response_headers),
        );
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        return response;
    }
    if !is_json_content_type(headers) {
        return http_common::secure_error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "json_required",
            Some(response_headers),
        );
    }
    let bytes = match Limited::new(request.into_body(), MAX_BODY).collect().await {
        Ok(body) => body.to_bytes(),
        Err(_) => {
            return http_common::secure_error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                Some(response_headers),
            );
        }
    };
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Credentials {
        identifier: String,
        password: String,
    }
    let Ok(Credentials {
        identifier,
        password,
    }) = serde_json::from_slice::<Credentials>(&bytes)
    else {
        return http_common::secure_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            Some(response_headers),
        );
    };
    let password = zeroize::Zeroizing::new(password);
    drop(bytes);
    let password_length = password.encode_utf16().count();
    if !(1..=128).contains(&password_length)
        || password
            .chars()
            .any(|character| matches!(character as u32, 0..=0x1f | 0x7f))
    {
        return http_common::secure_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            Some(response_headers),
        );
    }
    let Some(attempt) = LoginAttempt::prepare(&identifier) else {
        return http_common::secure_error(
            StatusCode::UNAUTHORIZED,
            FAILURE,
            Some(response_headers),
        );
    };
    let reserved = match reserve(attempt).await {
        Ok(value) => value,
        Err(_) => {
            return http_common::secure_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "login_unavailable",
                Some(response_headers),
            );
        }
    };
    match reserved.get("status").and_then(Value::as_str) {
        Some("rate_limited") => {
            return http_common::secure_error(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                Some(response_headers),
            );
        }
        Some("ok") => {}
        _ => {
            return http_common::secure_error(
                StatusCode::UNAUTHORIZED,
                FAILURE,
                Some(response_headers),
            );
        }
    }
    let Some(email) = reserved.get("identifier").and_then(Value::as_str) else {
        return http_common::secure_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "login_unavailable",
            Some(response_headers),
        );
    };
    let session = match sign_in(email, &password).await {
        Ok(session) => session,
        Err(429) => {
            return http_common::secure_error(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                Some(response_headers),
            );
        }
        Err(401) => {
            return http_common::secure_error(
                StatusCode::UNAUTHORIZED,
                FAILURE,
                Some(response_headers),
            );
        }
        Err(_) => {
            return http_common::secure_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "login_unavailable",
                Some(response_headers),
            );
        }
    };
    drop(password);
    if session
        .user_id
        .parse::<luminovia_domain::identifiers::UserId>()
        .is_err()
    {
        return http_common::secure_error(
            StatusCode::UNAUTHORIZED,
            FAILURE,
            Some(response_headers),
        );
    }
    let is_active = match active(session.user_id).await {
        Ok(Value::Bool(active)) => active,
        Err(_) => {
            return http_common::secure_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "login_unavailable",
                Some(response_headers),
            );
        }
        _ => false,
    };
    if !is_active {
        return http_common::secure_error(
            StatusCode::UNAUTHORIZED,
            FAILURE,
            Some(response_headers),
        );
    }
    json_response(
        StatusCode::OK,
        json!({
            "access_token":session.access_token,
            "refresh_token":session.refresh_token,
            "expires_in":session.expires_in,
            "token_type":"bearer"
        }),
        response_headers,
    )
}

fn json_response(status: StatusCode, value: Value, headers: HeaderMap) -> Response<Body> {
    http_common::body_response(status, Body::from(value.to_string()), headers)
}

#[cfg(test)]
mod tests {
    use super::super::login_auth::Session;
    use super::*;
    use luminovia_domain::problem::PROBLEM_JSON;
    const PORTAL: &str = "https://portal.example.invalid";
    const USER: &str = "e9c513d0-482c-45cb-aadf-a1185dd42fea";

    fn post(body: impl Into<Body>) -> Request<Body> {
        Request::post("/functions/v1/human-login")
            .header("content-type", "application/json; charset=utf-8")
            .header("origin", PORTAL)
            .body(body.into())
            .unwrap()
    }
    fn expected_problem(status: u16, slug: &str) -> Value {
        json!({
            "type": format!("urn:luminovia:problem:{}", slug.replace('_', "-")),
            "title": StatusCode::from_u16(status).unwrap().canonical_reason().unwrap(),
            "status": status,
            "detail": slug,
            "error": slug,
            "code": slug,
            "message": slug,
        })
    }
    async fn result(response: Response<Body>, status: u16) -> Value {
        assert_eq!(response.status(), status);
        assert_eq!(response.headers()["cache-control"], "no-store, private");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            if status >= 400 {
                PROBLEM_JSON
            } else {
                "application/json"
            }
        );
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
    }
    fn permissive_limiter() -> LoginRateLimiter {
        LoginRateLimiter::new(
            true,
            false,
            NonZeroU32::new(600).unwrap(),
            NonZeroU32::new(600).unwrap(),
        )
    }
    #[tokio::test]
    async fn invalid_requests_never_reserve_or_authenticate() {
        let limiter = permissive_limiter();
        let mut foreign = post("{}");
        foreign
            .headers_mut()
            .insert("origin", HeaderValue::from_static("https://other.invalid"));
        let mut duplicate = post("{}");
        duplicate
            .headers_mut()
            .append("origin", HeaderValue::from_static(PORTAL));
        for (request, status) in [
            (
                post(r#"{"identifier":"missing.alias","password":"Valid42!"}"#),
                401,
            ),
            (foreign, 403),
            (duplicate, 403),
            (post("{"), 400),
            (post("x".repeat(MAX_BODY + 1)), 400),
            (
                post(r#"{"identifier":"a","password":"x","extra":true}"#),
                400,
            ),
            (post(r#"{"identifier":"a","password":"x\n"}"#), 400),
        ] {
            let response = respond(
                request,
                PORTAL,
                &limiter,
                async |_| panic!("reservation"),
                async |_, _| panic!("auth"),
                async |_| panic!("profile"),
            )
            .await;
            if status == 403 {
                assert!(
                    !response
                        .headers()
                        .contains_key("access-control-allow-origin")
                );
            }
            let expected = if status == 403 || status == 401 {
                FAILURE
            } else {
                "invalid_request"
            };
            assert_eq!(
                result(response, status).await,
                expected_problem(status, expected)
            );
        }
    }

    #[tokio::test]
    async fn legacy_method_and_json_content_type_contract() {
        let limiter = permissive_limiter();
        let response = respond(
            Request::get("/functions/v1/human-login")
                .body(Body::empty())
                .unwrap(),
            PORTAL,
            &limiter,
            async |_| panic!("reservation"),
            async |_, _| panic!("auth"),
            async |_| panic!("profile"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            result(response, 405).await,
            expected_problem(405, "method_not_allowed")
        );

        let mut request = post(r#"{"identifier":"x","password":"x"}"#);
        request
            .headers_mut()
            .insert("content-type", HeaderValue::from_static("text/plain"));
        let response = respond(
            request,
            PORTAL,
            &limiter,
            async |_| panic!("reservation"),
            async |_, _| panic!("auth"),
            async |_| panic!("profile"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(
            result(response, 415).await,
            expected_problem(415, "json_required")
        );

        let mut options = Request::options("/functions/v1/human-login")
            .body(Body::empty())
            .unwrap();
        options
            .headers_mut()
            .insert("origin", HeaderValue::from_static(PORTAL));
        let response = respond(
            options,
            PORTAL,
            &limiter,
            async |_| panic!("reservation"),
            async |_, _| panic!("auth"),
            async |_| panic!("profile"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert!(
            response
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn login_limits_and_profile_failures_are_private() {
        let limiter = permissive_limiter();
        for (reservation, auth_error, profile, status, error) in [
            ("invalid_credentials", 0, Ok(false), 401, FAILURE),
            ("rate_limited", 0, Ok(false), 429, "rate_limited"),
            ("ok", 401, Ok(false), 401, FAILURE),
            ("ok", 429, Ok(false), 429, "rate_limited"),
            ("ok", 503, Ok(false), 503, "login_unavailable"),
            (
                "ok",
                0,
                Err("private database detail"),
                503,
                "login_unavailable",
            ),
            ("ok", 0, Ok(false), 401, FAILURE),
            ("ok", 0, Ok(true), 200, ""),
        ] {
            let request = post(r#"{"identifier":" LEAD@EXAMPLE.INVALID ","password":"Valid42!"}"#);
            let response = respond(
                request,
                PORTAL,
                &limiter,
                async |_| Ok(json!({"status":reservation,"identifier":"lead@example.invalid"})),
                async |email, password| {
                    assert_eq!(reservation, "ok");
                    assert_eq!((email, password), ("lead@example.invalid", "Valid42!"));
                    if auth_error != 0 {
                        return Err(auth_error);
                    }
                    Ok(Session {
                        user_id: USER.into(),
                        access_token: "access".into(),
                        refresh_token: "refresh".into(),
                        expires_in: 3600,
                    })
                },
                async |id| {
                    assert_eq!(auth_error, 0);
                    assert_eq!(id, USER);
                    profile.map(Value::Bool)
                },
            )
            .await;
            assert_eq!(response.headers()["access-control-allow-origin"], PORTAL);
            assert_eq!(
                response.headers()["access-control-allow-headers"],
                "authorization,apikey,content-type,x-client-info"
            );
            let body = result(response, status).await;
            if status == 200 {
                assert_eq!(
                    body,
                    json!({"access_token":"access","refresh_token":"refresh","expires_in":3600,"token_type":"bearer"})
                );
            } else {
                assert_eq!(body, expected_problem(status, error));
            }
        }
    }

    #[tokio::test]
    async fn rate_limiter_enforces_quota_sets_retry_after_and_no_store() {
        let one = NonZeroU32::MIN;
        let limiter = LoginRateLimiter::new(true, true, one, one);

        let mut options = Request::options("/functions/v1/human-login")
            .body(Body::empty())
            .unwrap();
        options
            .headers_mut()
            .insert("origin", HeaderValue::from_static(PORTAL));
        options
            .headers_mut()
            .insert("x-real-ip", HeaderValue::from_static("203.0.113.10"));
        let preflight = respond(
            options,
            PORTAL,
            &limiter,
            async |_| panic!("reservation"),
            async |_, _| panic!("auth"),
            async |_| panic!("profile"),
        )
        .await;
        assert_eq!(preflight.status(), StatusCode::NO_CONTENT);

        let mut first = post(r#"{"identifier":"lead@example.invalid","password":"Valid42!"}"#);
        first
            .headers_mut()
            .insert("x-real-ip", HeaderValue::from_static("203.0.113.10"));
        first
            .headers_mut()
            .insert("cf-connecting-ip", HeaderValue::from_static("192.0.2.1"));
        let ok = respond(
            first,
            PORTAL,
            &limiter,
            async |_| Ok(json!({"status":"ok","identifier":"lead@example.invalid"})),
            async |_, _| {
                Ok(Session {
                    user_id: USER.into(),
                    access_token: "access".into(),
                    refresh_token: "refresh".into(),
                    expires_in: 3600,
                })
            },
            async |_| Ok(Value::Bool(true)),
        )
        .await;
        assert_eq!(ok.status(), StatusCode::OK);

        // Changing spoofed headers must not bypass the 203.0.113.10 bucket.
        let mut second = post(r#"{"identifier":"lead@example.invalid","password":"Valid42!"}"#);
        second
            .headers_mut()
            .insert("x-real-ip", HeaderValue::from_static("203.0.113.10"));
        second
            .headers_mut()
            .insert("cf-connecting-ip", HeaderValue::from_static("192.0.2.2"));
        second
            .headers_mut()
            .insert("x-forwarded-for", HeaderValue::from_static("198.51.100.9"));
        let limited = respond(
            second,
            PORTAL,
            &limiter,
            async |_| panic!("must be rate limited before DB"),
            async |_, _| panic!("must be rate limited before Auth"),
            async |_| panic!("must be rate limited before profile"),
        )
        .await;
        assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(limited.headers()[header::CONTENT_TYPE], PROBLEM_JSON);
        assert_eq!(limited.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(limited.headers()["x-content-type-options"], "nosniff");
        let retry_after: u64 = limited.headers()[header::RETRY_AFTER]
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!(retry_after >= 1);
        let body: Value =
            serde_json::from_slice(&limited.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(body, expected_problem(429, "rate_limited"));

        // Distinct X-Real-IP receives an independent bucket.
        let mut other = post(r#"{"identifier":"lead@example.invalid","password":"Valid42!"}"#);
        other
            .headers_mut()
            .insert("x-real-ip", HeaderValue::from_static("203.0.113.11"));
        let allowed = respond(
            other,
            PORTAL,
            &limiter,
            async |_| Ok(json!({"status":"ok","identifier":"lead@example.invalid"})),
            async |_, _| {
                Ok(Session {
                    user_id: USER.into(),
                    access_token: "access".into(),
                    refresh_token: "refresh".into(),
                    expires_in: 3600,
                })
            },
            async |_| Ok(Value::Bool(true)),
        )
        .await;
        assert_eq!(allowed.status(), StatusCode::OK);
    }

    #[test]
    fn rate_limiter_ignores_untrusted_proxy_headers_refills_and_caps_buckets() {
        let one = NonZeroU32::MIN;
        let untrusted = LoginRateLimiter::new(true, false, one, one);
        let mut headers = HeaderMap::new();
        headers.insert("x-real-ip", HeaderValue::from_static("203.0.113.10"));
        assert_eq!(
            untrusted.client_key(&headers),
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        );

        let trusted = LoginRateLimiter::new(true, true, NonZeroU32::new(60).unwrap(), one);
        let mut dup = HeaderMap::new();
        dup.append("x-real-ip", HeaderValue::from_static("203.0.113.10"));
        dup.append("x-real-ip", HeaderValue::from_static("203.0.113.11"));
        assert_eq!(trusted.client_key(&dup), IpAddr::V4(Ipv4Addr::UNSPECIFIED));
        let start = Instant::now();
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 20));
        assert_eq!(trusted.check(ip, start), Ok(()));
        assert_eq!(trusted.check(ip, start), Err(1));
        assert_eq!(trusted.check(ip, start + Duration::from_secs(1)), Ok(()));

        for idx in 0..(MAX_RATE_LIMIT_BUCKETS + 32) {
            let synthetic = IpAddr::V4(Ipv4Addr::from(0x0a00_0000u32 + idx as u32));
            let _ = trusted.check(synthetic, start + Duration::from_millis(idx as u64));
        }
        assert!(trusted.buckets.lock().unwrap().len() <= MAX_RATE_LIMIT_BUCKETS);

        let disabled = LoginRateLimiter::new(false, false, one, one);
        assert_eq!(disabled.check(ip, start), Ok(()));
        assert_eq!(disabled.check(ip, start), Ok(()));
    }

    #[tokio::test]
    async fn gotrue_circuit_breaker_opens_on_outages_and_stays_closed_on_401() {
        let breaker = super::super::site::CircuitBreaker::new(2, Duration::from_secs(30));
        let mut calls = 0u32;
        assert_eq!(
            sign_in_guarded(&breaker, async || {
                calls += 1;
                Err(401)
            })
            .await
            .err(),
            Some(401)
        );
        assert_eq!(
            sign_in_guarded(&breaker, async || {
                calls += 1;
                Err(503)
            })
            .await
            .err(),
            Some(503)
        );
        assert_eq!(
            sign_in_guarded(&breaker, async || {
                calls += 1;
                Err(503)
            })
            .await
            .err(),
            Some(503)
        );
        // Circuit is now open; subsequent calls short-circuit without invoking GoTrue.
        assert_eq!(
            sign_in_guarded(&breaker, async || {
                calls += 1;
                Err(401)
            })
            .await
            .err(),
            Some(503)
        );
        assert_eq!(calls, 3);
    }
}
