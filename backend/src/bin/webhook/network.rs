use std::{collections::BTreeMap, net::SocketAddr, time::Duration};

use luminovia_backend::company_webhook_round::{
    DestinationResolver, EventSender, Resolution, ResolvedDestination, SendResult, SignedEnvelope,
};

pub struct Resolver {
    destinations: BTreeMap<String, reqwest::Url>,
}

impl Resolver {
    pub fn new(destinations: BTreeMap<String, String>) -> Result<Self, ()> {
        if destinations.len() > 100 {
            return Err(());
        }
        let mut parsed = BTreeMap::new();
        for (alias, value) in destinations {
            if !luminovia_backend::company_webhook_queue::valid_alias(&alias)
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
            let host = checked.url.domain()?;
            let tls = native_tls::TlsConnector::new().ok()?;
            let stream = tokio::net::TcpStream::connect(checked.address).await.ok()?;
            tokio_native_tls::TlsConnector::from(tls)
                .connect(host, stream)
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

#[path = "../common/outbound.rs"]
mod outbound;
use outbound::public;

impl DestinationResolver for Resolver {
    type Destination = CheckedDestination;
    type Error = ();
    async fn resolve(&mut self, alias: &str) -> Result<Resolution<Self::Destination>, Self::Error> {
        let Some(url) = self.destinations.get(alias) else {
            return Ok(Resolution::AddressDenied);
        };
        let host = url.host_str().ok_or(())?.to_owned();
        let lookup = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::net::lookup_host((host.as_str(), 443)),
        )
        .await;
        let addresses: Vec<_> = match lookup {
            Err(_) | Ok(Err(_)) => return Ok(Resolution::DnsUnavailable),
            Ok(Ok(iter)) => iter.collect(),
        };
        if addresses.is_empty() {
            return Ok(Resolution::DnsUnavailable);
        }
        if addresses.iter().any(|a| !public(a.ip())) {
            return Ok(Resolution::AddressDenied);
        }
        Ok(Resolution::Resolved(CheckedDestination {
            url: url.clone(),
            address: addresses[0],
        }))
    }
}

pub struct Sender;
impl EventSender<CheckedDestination> for Sender {
    type Error = ();
    async fn send(
        &mut self,
        destination: &CheckedDestination,
        envelope: SignedEnvelope,
    ) -> Result<SendResult, Self::Error> {
        let host = destination.url.host_str().ok_or(())?;
        let client = reqwest::Client::builder()
            .use_native_tls()
            .no_proxy()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(10))
            .resolve(host, destination.address)
            .build()
            .map_err(|_| ())?;
        let response = client
            .post(destination.url.clone())
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header("X-Luminovia-Event-Id", &envelope.event_id)
            .header("X-Luminovia-Timestamp", &envelope.timestamp)
            .header("X-Luminovia-Signature", &envelope.signature)
            .body(envelope.body)
            .send()
            .await;
        match response {
            Err(_) => Ok(SendResult::Retry),
            Ok(r) if r.status().is_success() => Ok(SendResult::Delivered),
            Ok(r)
                if r.status().as_u16() == 408
                    || r.status().as_u16() == 429
                    || r.status().is_server_error() =>
            {
                Ok(SendResult::Retry)
            }
            Ok(_) => Ok(SendResult::Failed),
        }
    }
}
