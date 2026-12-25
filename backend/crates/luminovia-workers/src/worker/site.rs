//! Only send credentials over local TLS with the configured site name.
use reqwest::{Client, Url};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

pub(super) fn origin_url(origin: &str) -> Result<Url, &'static str> {
    let url = Url::parse(origin).map_err(|_| "invalid worker site configuration")?;
    let host = url.host_str().ok_or("invalid worker site configuration")?;
    if url.scheme() != "https"
        || url.origin().ascii_serialization() != origin
        || !host.contains('.')
        || host.parse::<IpAddr>().is_ok()
        || url.port().is_some()
        || url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("invalid worker site");
    }
    Ok(url)
}
const SITE_TIMEOUT: Duration = Duration::from_secs(12);
const SITE_BREAKER_THRESHOLD: u32 = 5;
const SITE_BREAKER_COOLDOWN: Duration = Duration::from_secs(30);

pub(super) struct CircuitBreaker {
    epoch: std::time::Instant,
    threshold: u32,
    cooldown_ms: u64,
    failures: std::sync::atomic::AtomicU32,
    open_until_ms: std::sync::atomic::AtomicU64,
}

impl CircuitBreaker {
    pub(super) fn new(threshold: u32, cooldown: Duration) -> Self {
        Self {
            epoch: std::time::Instant::now(),
            threshold,
            cooldown_ms: u64::try_from(cooldown.as_millis())
                .unwrap_or(u64::MAX)
                .max(1),
            failures: std::sync::atomic::AtomicU32::new(0),
            open_until_ms: std::sync::atomic::AtomicU64::new(0),
        }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis())
            .unwrap_or(u64::MAX)
            .max(1)
    }

    pub(super) fn allow_at(&self, now_ms: u64) -> bool {
        use std::sync::atomic::Ordering;
        let open_until = self.open_until_ms.load(Ordering::Acquire);
        if open_until == 0 {
            return true;
        }
        if now_ms < open_until {
            return false;
        }
        let probe_until = now_ms.saturating_add(self.cooldown_ms);
        self.open_until_ms
            .compare_exchange(open_until, probe_until, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub(super) fn allow(&self) -> bool {
        self.allow_at(self.now_ms())
    }

    pub(super) fn record_success(&self) {
        use std::sync::atomic::Ordering;
        self.failures.store(0, Ordering::Release);
        self.open_until_ms.store(0, Ordering::Release);
    }

    pub(super) fn record_failure_at(&self, now_ms: u64) {
        use std::sync::atomic::Ordering;
        let count = self
            .failures
            .fetch_add(1, Ordering::AcqRel)
            .saturating_add(1);
        if count >= self.threshold {
            let until = now_ms.saturating_add(self.cooldown_ms);
            self.open_until_ms.store(until, Ordering::Release);
        }
    }

    pub(super) fn record_failure(&self) {
        self.record_failure_at(self.now_ms());
    }
}

fn site_breaker() -> &'static CircuitBreaker {
    static BREAKER: std::sync::OnceLock<CircuitBreaker> = std::sync::OnceLock::new();
    BREAKER.get_or_init(|| CircuitBreaker::new(SITE_BREAKER_THRESHOLD, SITE_BREAKER_COOLDOWN))
}

pub(super) fn connect(origin: &str) -> Result<(Url, Client), &'static str> {
    let url = origin_url(origin)?;
    let host = url.host_str().ok_or("invalid worker site configuration")?;
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .resolve(host, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 443))
        .timeout(SITE_TIMEOUT)
        .build()
        .map_err(|_| "worker site unavailable")?;
    Ok((url, client))
}

use reqwest::header::HeaderValue;
use serde_json::Value;
const MAX_HTTP_RESPONSE: usize = 1024 * 1024;
const RESERVE_DOCUMENT_TIMEOUT: Duration = Duration::from_secs(42);

fn operation_timeout(operation: &str) -> Option<Duration> {
    (operation == "reserve_document").then_some(RESERVE_DOCUMENT_TIMEOUT)
}

pub(super) async fn post_user(
    client: &Client,
    root: &Url,
    operation: &str,
    bearer: &str,
    body: &Value,
) -> Result<Value, u16> {
    post_bounded(client, root, operation, bearer, body, MAX_HTTP_RESPONSE).await
}

pub(super) async fn post_bounded(
    client: &Client,
    root: &Url,
    operation: &str,
    bearer: &str,
    body: &Value,
    limit: usize,
) -> Result<Value, u16> {
    if !super::http_common::valid_bearer_token(bearer) {
        return Err(401);
    }
    let mut authorization =
        HeaderValue::from_str(&format!("Bearer {bearer}")).map_err(|_| 401u16)?;
    authorization.set_sensitive(true);
    // Callers restrict their own operation sets. Additionally require a
    // compiled Rust handler before constructing a same-origin user request.
    let path = format!("/rest/v1/rpc/{operation}");
    if luminovia_db::invoice_repository::routes::all()
        .binary_search(&path.as_str())
        .is_err()
    {
        return Err(503);
    }
    let breaker = site_breaker();
    if !breaker.allow() {
        return Err(503);
    }
    let mut url = root.clone();
    url.set_path(&format!("/backend{path}"));
    let payload = serde_json::to_vec(body).map_err(|_| 503u16)?;
    if payload.len() > 16 * 1024 {
        return Err(400);
    }
    let mut request = client
        .post(url)
        .header("authorization", authorization)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(payload);
    if let Some(timeout) = operation_timeout(operation) {
        request = request.timeout(timeout);
    }
    let response = match request.send().await {
        Ok(response) => response,
        Err(_) => {
            breaker.record_failure();
            return Err(503);
        }
    };
    let status = response.status().as_u16();
    if response.status().is_server_error() {
        breaker.record_failure();
    } else {
        breaker.record_success();
    }
    // Keep the reservation timeout distinct from a generic service outage.
    // Do not forward the upstream response body or change unrelated RPCs.
    if operation == "reserve_document" && status == 408 {
        return Err(408);
    }
    if status == 409
        && matches!(
            operation,
            "reserve_academy_account" | "academy_reserve_invitation_delivery_retry"
        )
    {
        let bytes = super::response::private_bytes(response, 4096)
            .await
            .map_err(|e| e.status(409))?;
        let limit = serde_json::from_slice::<Value>(&bytes)
            .is_ok_and(|v| v["code"] == "PT409" && v["details"] == "academy_seat_limit");
        // Internal marker only. Academy maps both failures to HTTP 409.
        return Err(if limit { 460 } else { 409 });
    }
    if !response.status().is_success() {
        return Err(if matches!(status, 401 | 403 | 400 | 409 | 429) {
            status
        } else {
            503
        });
    }
    let bytes = super::response::private_bytes(response, limit)
        .await
        .map_err(|_| 503u16)?;
    serde_json::from_slice(&bytes).map_err(|_| 503)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_timeout_exceeds_api_ten_second_budget_and_reserve_document_stays_42s() {
        assert!(SITE_TIMEOUT > Duration::from_secs(10));
        assert_eq!(SITE_TIMEOUT, Duration::from_secs(12));
        assert_eq!(
            operation_timeout("reserve_document"),
            Some(Duration::from_secs(42))
        );
        assert_eq!(operation_timeout("reserve_academy_account"), None);
        assert_eq!(operation_timeout("other_rpc"), None);
    }

    #[test]
    fn site_circuit_breaker_opens_half_opens_and_closes() {
        let breaker = CircuitBreaker::new(2, Duration::from_secs(30));
        assert!(breaker.allow_at(1));
        breaker.record_failure_at(10);
        assert!(breaker.allow_at(11));
        breaker.record_failure_at(20);
        assert!(!breaker.allow_at(21));
        assert!(!breaker.allow_at(30_019));
        assert!(breaker.allow_at(30_020));
        assert!(!breaker.allow_at(30_021));
        breaker.record_success();
        assert!(breaker.allow_at(30_022));
    }
}
