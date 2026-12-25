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

fn destination(answers: impl Iterator<Item = SocketAddr>) -> Result<SocketAddr, Outcome> {
    pinned::select(answers).map_err(|error| match error {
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

#[derive(Default)]
pub(super) struct ClientPool {
    clients: BTreeMap<(String, SocketAddr), reqwest::Client>,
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

    pub(super) async fn transmit(
        &mut self,
        url: reqwest::Url,
        authorization: String,
        body: Vec<u8>,
    ) -> Outcome {
        let Some(host) = url.host_str() else {
            return ("failed", Some("endpoint_or_keys_invalid"), None);
        };
        let address = match tokio::time::timeout(
            Duration::from_secs(15),
            tokio::net::lookup_host((host, 443)),
        )
        .await
        {
            Ok(Ok(found)) => match destination(found) {
                Ok(addr) => addr,
                Err(outcome) => return outcome,
            },
            _ => return ("retry", Some("provider_resolution"), None),
        };
        let Ok(client) = self.get_or_build(host, address) else {
            return ("retry", Some("provider_connection"), None);
        };
        let response = client
            .post(url)
            .header(reqwest::header::AUTHORIZATION, authorization)
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .header(reqwest::header::CONTENT_ENCODING, "aes128gcm")
            .header("TTL", "300")
            .header("Urgency", "normal")
            .body(body)
            .send()
            .await;
        match response {
            Err(error) if error.is_connect() => ("retry", Some("provider_connection"), None),
            Err(_) => ("uncertain", Some("provider_acceptance_unknown"), None),
            Ok(response) => receipt(
                response.status().as_u16(),
                response.headers().get(reqwest::header::RETRY_AFTER),
                SystemTime::now(),
            ),
        }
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
        assert_eq!(destination([public].into_iter()), Ok(public));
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
}
