//! Explicit public-ingress mode. Receive only signed file metadata, the public
//! browser key and the full DNS answer set. No access to operator credentials.
mod bytes;
mod capabilities;
mod evidence;
mod headers;
pub(super) use evidence::run as offline;
mod network;
mod paths;
use reqwest::header::{ACCEPT_ENCODING, LOCATION};
use serde::Deserialize;
use std::{io::Read, net::IpAddr, sync::Arc};

const RESTRICTED: [&str; 2] = ["/backend/auth/v1/admin/users", "/backend/storage/v1/bucket"];
const CAPABILITIES: &str = "/backend/rest/v1/rpc/installation_capabilities";
const CALLBACK: &str = "/auth/callback?academy-acceptance=1";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    host: String,
    addresses: Vec<String>,
    probes: Vec<paths::Probe>,
    installation_id: String,
    edition: String,
    standard: bool,
    tls: String,
    key: String,
}

fn publishable(key: &str) -> bool {
    if key.len() > 2048 {
        return false;
    }
    let part = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
    };
    if let Some(raw) = key.strip_prefix("sb_publishable_") {
        return (16..=128).contains(&raw.len()) && part(raw);
    }
    let Some(raw) = key.strip_prefix("eyJ") else {
        return false;
    };
    let mut parts = raw.split('.');
    (0..3).all(|_| parts.next().is_some_and(part)) && parts.next().is_none()
}
impl Plan {
    fn validate(&self) -> Result<Vec<IpAddr>, &'static str> {
        let host = &self.host;
        let origin = reqwest::Url::parse(&format!("https://{host}")).map_err(|_| "target")?;
        let id = self
            .installation_id
            .parse::<luminovia_backend::identifiers::UserId>()
            .map_err(|_| "target")?;
        if origin.domain() != Some(host.as_str())
            || host.len() > 253
            || !host.contains('.')
            || host.split('.').any(|s| {
                s.is_empty()
                    || s.len() > 63
                    || s.starts_with('-')
                    || s.ends_with('-')
                    || !s
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            })
            || matches!(
                host.as_str(),
                "cms.luminovia.org" | "portal.luminovia.org" | "lms.luminovia.org"
            )
            || id.to_string() != self.installation_id
            || !matches!(
                self.edition.as_str(),
                "customer-managed" | "customer-self-hosted"
            )
            || !matches!(self.tls.as_str(), "acme" | "operator-terminated")
            || !publishable(&self.key)
        {
            return Err("target");
        }
        paths::validate(&self.probes)?;
        network::addresses(&self.addresses)
    }
    fn redirect(&self, status: u16, location: Option<&str>) -> Result<(), &'static str> {
        if status != 308 || location != Some(format!("https://{}{CALLBACK}", self.host).as_str()) {
            return Err("redirect");
        }
        Ok(())
    }
    async fn check(&self, ip: IpAddr) -> Result<(), &'static str> {
        let client = network::client(&self.host, ip)?;
        let get = |url: String| client.get(url).header(ACCEPT_ENCODING, "identity");
        let origin = format!("https://{}", self.host);
        if self.tls == "acme" {
            let r = get(format!("http://{}{CALLBACK}", self.host))
                .send()
                .await
                .map_err(|_| "transport")?;
            let mut locations = r.headers().get_all(LOCATION).iter();
            self.redirect(
                r.status().as_u16(),
                locations.next().and_then(|v| v.to_str().ok()),
            )?;
            if locations.next().is_some() {
                return Err("redirect");
            }
            headers::bounded(r).await?;
        }
        for p in &self.probes {
            let r = get(format!("{origin}{}", p.path))
                .send()
                .await
                .map_err(|_| "transport")?;
            if r.status() != 200 {
                return Err("signed_bytes");
            }
            bytes::check(r, p).await?;
        }
        let r = get(format!("{origin}{CAPABILITIES}"))
            .header("apikey", &self.key)
            .send()
            .await
            .map_err(|_| "transport")?;
        capabilities::check(r, &self.installation_id, &self.edition, self.standard).await?;
        for path in RESTRICTED {
            let r = get(format!("{origin}{path}"))
                .send()
                .await
                .map_err(|_| "transport")?;
            if r.status() != 404 {
                return Err("restricted_route");
            }
            headers::bounded(r).await?;
        }
        Ok(())
    }
}
pub(super) async fn run() -> Result<usize, &'static str> {
    const MAX: u64 = 128 * 1024;
    let mut input = Vec::new();
    std::io::stdin()
        .lock()
        .take(MAX + 1)
        .read_to_end(&mut input)
        .map_err(|_| "target")?;
    if input.len() as u64 > MAX {
        return Err("target");
    }
    let plan: Arc<Plan> = Arc::new(serde_json::from_slice(&input).map_err(|_| "target")?);
    let ips = plan.validate()?;
    let count = ips.len();
    let mut checks = tokio::task::JoinSet::new();
    for ip in ips {
        let plan = plan.clone();
        checks.spawn(async move { plan.check(ip).await });
    }
    while let Some(done) = checks.join_next().await {
        done.map_err(|_| "transport")??;
    }
    Ok(count)
}
