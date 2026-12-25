use luminovia_auth::pinned;

use std::{
    net::SocketAddr,
    time::{Duration, SystemTime},
};
pub(super) type Outcome = (&'static str, Option<&'static str>, Option<u32>);

const PROVIDERS: &[&str] = &[
    "fcm.googleapis.com",
    "updates.push.services.mozilla.com",
    "web.push.apple.com",
];

pub(crate) fn endpoint(raw: &str) -> Result<reqwest::Url, ()> {
    if raw.len() > 2048
        || raw.chars().any(|c| c.is_whitespace() || c.is_control())
        || raw.contains('\\')
    {
        return Err(());
    }
    let url = reqwest::Url::parse(raw).map_err(|_| ())?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() == "/"
        || !url.host_str().is_some_and(|host| PROVIDERS.contains(&host))
    {
        return Err(());
    }
    Ok(url)
}

fn retry_after(value: Option<&reqwest::header::HeaderValue>, now: SystemTime) -> Option<u32> {
    let value = value?.to_str().ok()?;
    let value = value.trim();
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        return Some(value.parse::<u32>().unwrap_or(u32::MAX).min(86_400));
    }
    let date = httpdate::parse_http_date(value).ok()?;
    if httpdate::fmt_http_date(date) != value {
        return None;
    }
    let wait = date.duration_since(now).unwrap_or_default();
    Some((wait.as_secs() + u64::from(wait.subsec_nanos() != 0)).min(86_400) as u32)
}

fn destination(answers: impl Iterator<Item = SocketAddr>) -> Result<Vec<SocketAddr>, Outcome> {
    pinned::select_all(answers).map_err(|error| match error {
        pinned::Error::Unavailable => ("retry", Some("provider_resolution"), None),
        pinned::Error::Denied => ("failed", Some("endpoint_address_blocked"), None),
    })
}

fn receipt(status: u16, header: Option<&reqwest::header::HeaderValue>, now: SystemTime) -> Outcome {
    match status {
        200..=299 => ("accepted", None, None),
        404 | 410 => ("gone", Some("subscription_gone"), None),
        408 | 429 | 500..=599 => (
            "retry",
            Some(if status == 429 {
                "provider_rate_limited"
            } else {
                "provider_rejected"
            }),
            retry_after(header, now),
        ),
        _ => ("failed", Some("provider_rejected"), None),
    }
}

use std::collections::BTreeMap;

const MAX_CLIENTS: usize = 32;
const BREAKER_THRESHOLD: u32 = 5;
const BREAKER_COOLDOWN: Duration = Duration::from_secs(60);

struct CircuitBreaker {
    epoch: std::time::Instant,
    threshold: u32,
    cooldown_ms: u64,
    failures: std::sync::atomic::AtomicU32,
    open_until_ms: std::sync::atomic::AtomicU64,
}

impl CircuitBreaker {
    fn new(threshold: u32, cooldown: Duration) -> Self {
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

    fn allow_at(&self, now_ms: u64) -> Result<(), u32> {
        use std::sync::atomic::Ordering;
        let open_until = self.open_until_ms.load(Ordering::Acquire);
        if open_until == 0 {
            return Ok(());
        }
        if now_ms < open_until {
            let wait_secs = (open_until - now_ms).div_ceil(1000).max(1);
            return Err(u32::try_from(wait_secs).unwrap_or(u32::MAX));
        }
        let probe_until = now_ms.saturating_add(self.cooldown_ms);
        if self
            .open_until_ms
            .compare_exchange(open_until, probe_until, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            Ok(())
        } else {
            let wait_secs = self.cooldown_ms.div_ceil(1000).max(1);
            Err(u32::try_from(wait_secs).unwrap_or(u32::MAX))
        }
    }

    fn allow(&self) -> Result<(), u32> {
        self.allow_at(self.now_ms())
    }

    fn record_success(&self) {
        use std::sync::atomic::Ordering;
        self.failures.store(0, Ordering::Release);
        self.open_until_ms.store(0, Ordering::Release);
    }

    fn record_failure_at(&self, now_ms: u64) {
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

    fn record_failure(&self) {
        self.record_failure_at(self.now_ms());
    }
}

#[derive(Default)]
pub(super) struct ClientPool {
    clients: BTreeMap<(String, SocketAddr), reqwest::Client>,
    breakers: BTreeMap<String, CircuitBreaker>,
}

impl ClientPool {
    fn get_or_build(&mut self, host: &str, address: SocketAddr) -> Result<reqwest::Client, ()> {
        let key = (host.to_owned(), address);
        if let Some(client) = self.clients.get(&key) {
            return Ok(client.clone());
        }
        if self.clients.len() >= MAX_CLIENTS {
            self.clients.clear();
        }
        let client = reqwest::Client::builder()
            .no_proxy()
            .retry(reqwest::retry::never())
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .resolve(host, address)
            .build()
            .map_err(|_| ())?;
        self.clients.insert(key, client.clone());
        Ok(client)
    }

    fn breaker(&mut self, host: &str) -> &CircuitBreaker {
        if !self.breakers.contains_key(host) && self.breakers.len() >= PROVIDERS.len() {
            self.breakers.clear();
        }
        self.breakers
            .entry(host.to_owned())
            .or_insert_with(|| CircuitBreaker::new(BREAKER_THRESHOLD, BREAKER_COOLDOWN))
    }

    pub(super) async fn transmit(
        &mut self,
        url: reqwest::Url,
        authorization: String,
        body: Vec<u8>,
    ) -> Outcome {
        let Some(host) = url.host_str().map(str::to_owned) else {
            return ("failed", Some("endpoint_or_keys_invalid"), None);
        };
        if let Err(retry_secs) = self.breaker(&host).allow() {
            return (
                "retry",
                Some("provider_connection"),
                Some(retry_secs.min(86_400)),
            );
        }
        let addresses = match tokio::time::timeout(
            Duration::from_secs(15),
            tokio::net::lookup_host((host.as_str(), 443)),
        )
        .await
        {
            Ok(Ok(found)) => match destination(found) {
                Ok(addrs) => addrs,
                Err(outcome) => {
                    if outcome.0 == "retry" {
                        self.breaker(&host).record_failure();
                    }
                    return outcome;
                }
            },
            _ => {
                self.breaker(&host).record_failure();
                return ("retry", Some("provider_resolution"), None);
            }
        };
        let Some((last_idx, _)) = addresses.iter().enumerate().next_back() else {
            self.breaker(&host).record_failure();
            return ("retry", Some("provider_resolution"), None);
        };
        for (idx, address) in addresses.into_iter().enumerate() {
            let Ok(client) = self.get_or_build(&host, address) else {
                self.breaker(&host).record_failure();
                return ("retry", Some("provider_connection"), None);
            };
            let response = client
                .post(url.clone())
                .header(reqwest::header::AUTHORIZATION, authorization.clone())
                .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
                .header(reqwest::header::CONTENT_ENCODING, "aes128gcm")
                .header("TTL", "300")
                .header("Urgency", "normal")
                .body(body.clone())
                .send()
                .await;
            match response {
                Err(error) if error.is_connect() && idx < last_idx => continue,
                Err(error) if error.is_connect() => {
                    self.breaker(&host).record_failure();
                    return ("retry", Some("provider_connection"), None);
                }
                Err(_) => {
                    self.breaker(&host).record_failure();
                    return ("uncertain", Some("provider_acceptance_unknown"), None);
                }
                Ok(response) => {
                    let status = response.status().as_u16();
                    if matches!(status, 408 | 500..=599) {
                        self.breaker(&host).record_failure();
                    } else if status != 429 {
                        self.breaker(&host).record_success();
                    }
                    return receipt(
                        status,
                        response.headers().get(reqwest::header::RETRY_AFTER),
                        SystemTime::now(),
                    );
                }
            }
        }
        self.breaker(&host).record_failure();
        ("retry", Some("provider_connection"), None)
    }
}

#[cfg(test)]
#[test]
fn client_pool_reuses_and_bounds_pinned_clients() {
    let mut pool = ClientPool::default();
    let addr: SocketAddr = "8.8.8.8:443".parse().unwrap();
    assert!(pool.get_or_build("fcm.googleapis.com", addr).is_ok());
    assert!(pool.get_or_build("fcm.googleapis.com", addr).is_ok());
    assert_eq!(pool.clients.len(), 1);
    for i in 0..MAX_CLIENTS {
        let next = SocketAddr::from(([8, 8, 8, (i as u8).wrapping_add(1)], 443));
        assert!(pool.get_or_build("fcm.googleapis.com", next).is_ok());
    }
    assert!(pool.clients.len() <= MAX_CLIENTS);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_https_endpoints_and_public_dns_answers_are_usable() {
        for raw in [
            "http://fcm.googleapis.com/a",
            "https://fcm.googleapis.com.invalid/a",
            "https://user@web.push.apple.com/a",
            "https://web.push.apple.com:444/a",
            "https://web.push.apple.com/",
            "https://web.push.apple.com/a?b",
            "https://web.push.apple.com/a#b",
            "https://web.push.apple.com/a\x00",
        ] {
            assert!(endpoint(raw).is_err());
        }
        for host in PROVIDERS {
            assert!(endpoint(&format!("https://{host}/push/token")).is_ok());
        }
        let public: SocketAddr = "8.8.8.8:443".parse().unwrap();
        assert_eq!(destination([public].into_iter()), Ok(vec![public]));
        assert_eq!(destination(std::iter::empty()).unwrap_err().0, "retry");
        for blocked in [
            "127.0.0.1:443",
            "10.0.0.1:443",
            "[::1]:443",
            "[::ffff:127.0.0.1]:443",
            "169.254.169.254:443",
        ] {
            let private = blocked.parse().unwrap();
            for answers in [[public, private], [private, public]] {
                assert_eq!(
                    destination(answers.into_iter()).unwrap_err().1,
                    Some("endpoint_address_blocked")
                );
            }
        }
    }
    #[test]
    fn provider_receipts_only_honor_bounded_retry_delays_on_transient_failures() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_millis(1700000000500);
        let date = httpdate::fmt_http_date(now + Duration::from_secs(31));
        let delay = date.parse().unwrap();
        for (status, outcome) in [
            (200, "accepted"),
            (202, "accepted"),
            (301, "failed"),
            (401, "failed"),
            (404, "gone"),
            (410, "gone"),
            (408, "retry"),
            (429, "retry"),
            (500, "retry"),
            (503, "retry"),
        ] {
            let (kind, _, wait) = receipt(status, Some(&delay), now);
            assert_eq!(kind, outcome);
            assert_eq!(wait, (kind == "retry").then_some(31));
        }
        assert_eq!(
            receipt(429, Some(&delay), now + Duration::from_secs(60)).2,
            Some(0)
        );
        for (text, expected) in [
            ("00045", Some(45)),
            ("99999999999", Some(86400)),
            ("-1", None),
            ("", None),
            ("2.5", None),
        ] {
            assert_eq!(retry_after(Some(&text.parse().unwrap()), now), expected);
        }
    }

    #[test]
    fn circuit_breaker_opens_reports_retry_after_and_half_opens() {
        let breaker = CircuitBreaker::new(2, Duration::from_secs(60));
        assert_eq!(breaker.allow_at(1), Ok(()));
        breaker.record_failure_at(10);
        assert_eq!(breaker.allow_at(11), Ok(()));
        breaker.record_failure_at(20);
        assert_eq!(breaker.allow_at(21), Err(60));
        assert_eq!(breaker.allow_at(59_020), Err(1));
        assert_eq!(breaker.allow_at(60_020), Ok(()));
        assert_eq!(breaker.allow_at(60_021), Err(60));
        breaker.record_success();
        assert_eq!(breaker.allow_at(60_022), Ok(()));
    }
}
