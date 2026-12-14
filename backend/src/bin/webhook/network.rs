use std::{
    collections::BTreeMap,
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use luminovia_backend::company_webhook_round::{
    DestinationResolver, EventSender, Resolution, ResolvedDestination, SendResult, SignedEnvelope,
};

pub struct Resolver {
    destinations: BTreeMap<String, String>,
}

impl Resolver {
    pub fn new(destinations: BTreeMap<String, String>) -> Result<Self, ()> {
        if destinations.len() > 100 {
            return Err(());
        }
        for (alias, value) in &destinations {
            if alias.len() > 80
                || value.len() > 2048
                || value.chars().any(char::is_whitespace)
                || value.contains('\\')
            {
                return Err(());
            }
            let url = reqwest::Url::parse(value).map_err(|_| ())?;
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
        }
        Ok(Self { destinations })
    }
}

#[derive(Clone)]
pub struct CheckedDestination {
    url: reqwest::Url,
    address: SocketAddr,
}
impl ResolvedDestination for CheckedDestination {}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let [x, y, z, _] = a.octets();
            !(x == 0
                || x == 10
                || x == 127
                || (x == 100 && (64..=127).contains(&y))
                || (x == 169 && y == 254)
                || (x == 172 && (16..=31).contains(&y))
                || (x == 192
                    && (y == 168 || (y == 0 && matches!(z, 0 | 2)) || (y == 88 && z == 99)))
                || (x == 198 && (y == 18 || y == 19 || (y == 51 && z == 100)))
                || (x == 203 && y == 0 && z == 113)
                || x >= 224)
        }
        IpAddr::V6(a) => {
            let s = a.segments();
            (s[0] & 0xe000) == 0x2000
                && s[0] != 0x2002
                && !(s[0] == 0x2001 && (s[1] == 0x0db8 || s[1] == 0 || s[1] == 0x0002))
        }
    }
}

impl DestinationResolver for Resolver {
    type Destination = CheckedDestination;
    type Error = ();
    async fn resolve(&mut self, alias: &str) -> Result<Resolution<Self::Destination>, Self::Error> {
        let Some(value) = self.destinations.get(alias) else {
            return Ok(Resolution::AddressDenied);
        };
        let url = reqwest::Url::parse(value).map_err(|_| ())?;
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
            url,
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
