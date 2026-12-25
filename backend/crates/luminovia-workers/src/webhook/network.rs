use std::{collections::BTreeMap, net::SocketAddr, time::Duration};

use luminovia_db::company_webhook_round::{
    DestinationResolver, EventSender, Resolution, ResolvedDestination, SendResult, SignedEnvelope,
};

pub struct Resolver {
    destinations: BTreeMap<String, reqwest::Url>,
}

impl Resolver {
    pub(crate) fn new(destinations: BTreeMap<String, String>) -> Result<Self, ()> {
        if destinations.len() > 100 {
            return Err(());
        }
        let mut parsed = BTreeMap::new();
        for (alias, value) in destinations {
            if !luminovia_db::company_webhook_queue::valid_alias(&alias)
                || value.len() > 2048
                || value.chars().any(|c| c.is_whitespace() || c.is_control())
                || value.contains('\\')
            {
                return Err(());
            }
            let url = reqwest::Url::parse(&value).map_err(|_| ())?;
            if url.scheme() != "https"
                || url.host_str().is_none_or(|h| !h.contains('.'))
                || url.port().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
                || url.domain().is_none()
            {
                return Err(());
            }
            parsed.insert(alias, url);
        }
        Ok(Self {
            destinations: parsed,
        })
    }

    /// Probe the same configured endpoint the sender would use. No HTTP
    /// request, authentication, queue access or second DNS lookup.
    pub async fn check(&mut self, alias: &str) -> &'static str {
        if !self.destinations.contains_key(alias) {
            return "unknown_destination";
        }
        let checked = match self.resolve(alias).await {
            Ok(Resolution::Resolved(target)) => target,
            Ok(Resolution::AddressDenied) => return "address_denied",
            Ok(Resolution::DnsUnavailable) | Err(_) => return "dns_unavailable",
        };
        let handshake = async {
            use rustls_platform_verifier::BuilderVerifierExt;
            let host = checked.url.domain()?;
            let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
            let config = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .ok()?
                .with_platform_verifier()
                .ok()?
                .with_no_client_auth();
            let server_name = rustls::pki_types::ServerName::try_from(host.to_owned()).ok()?;
            let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::new(config));
            for address in &checked.addresses {
                if let Ok(stream) = tokio::net::TcpStream::connect(*address).await
                    && connector.connect(server_name.clone(), stream).await.is_ok()
                {
                    return Some(());
                }
            }
            None
        };
        match tokio::time::timeout(Duration::from_secs(10), handshake).await {
            Ok(Some(())) => "tls_verified",
            _ => "tls_failed",
        }
    }
}

#[derive(Clone)]
pub struct CheckedDestination {
    url: reqwest::Url,
    addresses: Vec<SocketAddr>,
}
impl ResolvedDestination for CheckedDestination {}

use luminovia_auth::pinned;

impl DestinationResolver for Resolver {
    type Destination = CheckedDestination;
    type Error = ();
    async fn resolve(&mut self, alias: &str) -> Result<Resolution<Self::Destination>, Self::Error> {
        let Some(url) = self.destinations.get(alias) else {
            return Ok(Resolution::AddressDenied);
        };
        let host = url.domain().ok_or(())?;
        let lookup =
            tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((host, 443)))
                .await;
        let Ok(Ok(answers)) = lookup else {
            return Ok(Resolution::DnsUnavailable);
        };
        Ok(destination(url, answers))
    }
}

fn destination(
    url: &reqwest::Url,
    answers: impl Iterator<Item = SocketAddr>,
) -> Resolution<CheckedDestination> {
    match pinned::select_all(answers) {
        Ok(addresses) => Resolution::Resolved(CheckedDestination {
            url: url.clone(),
            addresses,
        }),
        Err(pinned::Error::Unavailable) => Resolution::DnsUnavailable,
        Err(pinned::Error::Denied) => Resolution::AddressDenied,
    }
}

fn receipt(status: u16) -> SendResult {
    match status {
        200..=299 => SendResult::Delivered,
        408 | 429 | 500..=599 => SendResult::Retry,
        _ => SendResult::Failed,
    }
}

const MAX_CLIENTS: usize = 64;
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

    fn allow_at(&self, now_ms: u64) -> bool {
        use std::sync::atomic::Ordering;
        let open_until = self.open_until_ms.load(Ordering::Acquire);
        if open_until == 0 {
            return true;
        }
        if now_ms < open_until {
            return false;
        }
        // Admit one half-open probe while holding other callers off for one cooldown window.
        let probe_until = now_ms.saturating_add(self.cooldown_ms);
        self.open_until_ms
            .compare_exchange(open_until, probe_until, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    fn allow(&self) -> bool {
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

fn permanent_rustls_error(error: &rustls::Error) -> bool {
    matches!(
        error,
        rustls::Error::InvalidCertificate(_)
            | rustls::Error::InvalidCertRevocationList(_)
            | rustls::Error::NoCertificatesPresented
            | rustls::Error::UnsupportedNameType
    )
}

fn is_permanent_tls_error(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut current: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(err) = current {
        if let Some(tls) = err.downcast_ref::<rustls::Error>() {
            return permanent_rustls_error(tls);
        }
        if let Some(io_err) = err.downcast_ref::<std::io::Error>()
            && let Some(inner) = io_err.get_ref()
            && let Some(tls) = inner.downcast_ref::<rustls::Error>()
        {
            return permanent_rustls_error(tls);
        }
        current = err.source();
    }
    false
}

#[derive(Default)]
pub struct Sender {
    clients: BTreeMap<(String, SocketAddr), reqwest::Client>,
    breakers: BTreeMap<String, CircuitBreaker>,
}

impl Sender {
    fn get_or_build(&mut self, host: &str, address: SocketAddr) -> Result<reqwest::Client, ()> {
        let key = (host.to_owned(), address);
        if let Some(client) = self.clients.get(&key) {
            return Ok(client.clone());
        }
        if self.clients.len() >= MAX_CLIENTS {
            self.clients.clear();
        }
        let client = reqwest::Client::builder()
            .tls_backend_rustls()
            .no_proxy()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(10))
            .resolve(host, address)
            .build()
            .map_err(|_| ())?;
        self.clients.insert(key, client.clone());
        Ok(client)
    }

    fn breaker(&mut self, host: &str) -> &CircuitBreaker {
        if !self.breakers.contains_key(host) && self.breakers.len() >= MAX_CLIENTS {
            self.breakers.clear();
        }
        self.breakers
            .entry(host.to_owned())
            .or_insert_with(|| CircuitBreaker::new(BREAKER_THRESHOLD, BREAKER_COOLDOWN))
    }
}

impl EventSender<CheckedDestination> for Sender {
    type Error = ();
    async fn send(
        &mut self,
        destination: &CheckedDestination,
        envelope: SignedEnvelope,
    ) -> Result<SendResult, Self::Error> {
        let host = destination.url.host_str().ok_or(())?.to_owned();
        if !self.breaker(&host).allow() {
            return Ok(SendResult::Retry);
        }
        let Some((last_idx, _)) = destination.addresses.iter().enumerate().next_back() else {
            return Ok(SendResult::Retry);
        };
        for (idx, address) in destination.addresses.iter().enumerate() {
            let client = self.get_or_build(&host, *address)?;
            let response = client
                .post(destination.url.clone())
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .header("X-Luminovia-Event-Id", &envelope.event_id)
                .header("X-Luminovia-Timestamp", &envelope.timestamp)
                .header("X-Luminovia-Signature", &envelope.signature)
                .body(envelope.body.clone())
                .send()
                .await;
            match response {
                Ok(r) => {
                    let status = r.status().as_u16();
                    if matches!(status, 408 | 500..=599) {
                        self.breaker(&host).record_failure();
                    } else {
                        self.breaker(&host).record_success();
                    }
                    return Ok(receipt(status));
                }
                Err(error) if is_permanent_tls_error(&error) => return Ok(SendResult::Failed),
                Err(error) if error.is_connect() && idx < last_idx => continue,
                Err(_) => {
                    self.breaker(&host).record_failure();
                    return Ok(SendResult::Retry);
                }
            }
        }
        self.breaker(&host).record_failure();
        Ok(SendResult::Retry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALIAS: &str = "a1111111-1111-4111-8111-111111111111/orders";
    const URL: &str = "https://receiver.example.org/events";

    #[tokio::test]
    async fn only_configured_company_aliases_can_reach_an_https_receiver() {
        let config = |alias: &str, target: &str| {
            Resolver::new(BTreeMap::from([(alias.into(), target.into())]))
        };
        let mut resolver = config(ALIAS, URL).unwrap();
        assert_eq!(resolver.check("unknown").await, "unknown_destination");
        assert!(config("orders", URL).is_err());
        for target in [
            "http://receiver.example.org/events",
            "https://receiver.example.org:8443/events",
            "https://user:pass@receiver.example.org/events",
            "https://receiver.example.org/events?secret=1",
            "https://receiver.example.org/events#other",
            "https://192.168.1.1/events",
            "https://[::1]/events",
            "https://localhost/events",
        ] {
            assert!(config(ALIAS, target).is_err());
        }
    }

    #[test]
    fn mixed_dns_answers_are_denied_before_the_tls_probe_or_send() {
        let url = reqwest::Url::parse(URL).unwrap();
        let public = "8.8.8.8:443".parse().unwrap();
        let local = "[::1]:443".parse().unwrap();
        assert!(matches!(
            destination(&url, std::iter::empty()),
            Resolution::DnsUnavailable
        ));
        for addresses in [[local, public], [public, local]] {
            assert!(matches!(
                destination(&url, addresses.into_iter()),
                Resolution::AddressDenied
            ));
        }
        let Resolution::Resolved(pin) = destination(&url, [public].into_iter()) else {
            panic!()
        };
        assert_eq!(pin.url.as_str(), URL);
        assert_eq!(pin.addresses, vec![public]);
    }

    #[test]
    fn redirects_and_permanent_rejections_do_not_retry() {
        for status in [200, 201, 204, 299] {
            assert_eq!(receipt(status), SendResult::Delivered);
        }
        for status in [301, 302, 307, 308, 400, 401, 403, 404, 410, 422] {
            assert_eq!(receipt(status), SendResult::Failed);
        }
        for status in [408, 429, 500, 502, 503, 504] {
            assert_eq!(receipt(status), SendResult::Retry);
        }
    }

    #[test]
    fn sender_reuses_and_bounds_pinned_clients() {
        let mut sender = Sender::default();
        let addr: SocketAddr = "8.8.8.8:443".parse().unwrap();
        assert!(sender.get_or_build("receiver.example.org", addr).is_ok());
        assert!(sender.get_or_build("receiver.example.org", addr).is_ok());
        assert_eq!(sender.clients.len(), 1);
        for i in 0..MAX_CLIENTS {
            let next = SocketAddr::from(([8, 8, 8, (i as u8).wrapping_add(1)], 443));
            assert!(sender.get_or_build("receiver.example.org", next).is_ok());
        }
        assert!(sender.clients.len() <= MAX_CLIENTS);
    }

    #[test]
    fn permanent_tls_errors_are_terminal_and_transient_errors_retry() {
        let cert_err = rustls::Error::InvalidCertificate(rustls::CertificateError::Expired);
        assert!(is_permanent_tls_error(&cert_err));
        let wrapped = std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            rustls::Error::NoCertificatesPresented,
        );
        assert!(is_permanent_tls_error(&wrapped));
        let revoked = std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            rustls::Error::UnsupportedNameType,
        );
        assert!(is_permanent_tls_error(&revoked));
        let transient = std::io::Error::new(std::io::ErrorKind::TimedOut, "timeout");
        assert!(!is_permanent_tls_error(&transient));
        assert!(!is_permanent_tls_error(&rustls::Error::DecryptError));
    }

    #[test]
    fn circuit_breaker_opens_half_opens_and_resets() {
        let breaker = CircuitBreaker::new(2, Duration::from_secs(60));
        assert!(breaker.allow_at(1));
        breaker.record_failure_at(10);
        assert!(breaker.allow_at(11));
        breaker.record_failure_at(20);
        assert!(!breaker.allow_at(21));
        assert!(!breaker.allow_at(60_019));
        // Cooldown elapsed: admit exactly one half-open probe.
        assert!(breaker.allow_at(60_020));
        assert!(!breaker.allow_at(60_021));
        // Failed probe stays open for another cooldown window.
        breaker.record_failure_at(60_025);
        assert!(!breaker.allow_at(120_024));
        // Half-open probe succeeds and closes the breaker.
        assert!(breaker.allow_at(120_025));
        breaker.record_success();
        assert!(breaker.allow_at(120_026));
        assert!(breaker.allow_at(120_027));
    }
}
