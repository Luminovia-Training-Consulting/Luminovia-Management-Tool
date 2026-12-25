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
            let stream = tokio::net::TcpStream::connect(checked.address).await.ok()?;
            tokio_rustls::TlsConnector::from(std::sync::Arc::new(config))
                .connect(server_name, stream)
                .await
                .ok()?;
            Some(())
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
    address: SocketAddr,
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
    match pinned::select(answers) {
        Ok(address) => Resolution::Resolved(CheckedDestination {
            url: url.clone(),
            address,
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

#[derive(Default)]
pub struct Sender {
    clients: BTreeMap<(String, SocketAddr), reqwest::Client>,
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
}

impl EventSender<CheckedDestination> for Sender {
    type Error = ();
    async fn send(
        &mut self,
        destination: &CheckedDestination,
        envelope: SignedEnvelope,
    ) -> Result<SendResult, Self::Error> {
        let host = destination.url.host_str().ok_or(())?;
        let client = self.get_or_build(host, destination.address)?;
        let response = client
            .post(destination.url.clone())
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header("X-Luminovia-Event-Id", &envelope.event_id)
            .header("X-Luminovia-Timestamp", &envelope.timestamp)
            .header("X-Luminovia-Signature", &envelope.signature)
            .body(envelope.body)
            .send()
            .await;
        Ok(response.map_or(SendResult::Retry, |r| receipt(r.status().as_u16())))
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
        assert_eq!(pin.address, public);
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
}
