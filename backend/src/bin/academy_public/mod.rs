//! Explicit public-ingress mode. Receive only signed file metadata, the public
//! browser key and the full DNS answer set. No access to operator credentials.
mod bytes {
    use reqwest::Response;
    use sha2::{Digest, Sha256};

    pub(super) async fn check(
        mut response: Response,
        probe: &super::paths::Probe,
    ) -> Result<(), &'static str> {
        let size = probe.size;
        if response
            .content_length()
            .is_some_and(|length| length > size)
        {
            return Err("response_size");
        }
        let mut total = 0u64;
        let mut hash = Sha256::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "transport")? {
            total = total
                .checked_add(chunk.len() as u64)
                .ok_or("response_size")?;
            if total > size {
                return Err("response_size");
            }
            hash.update(&chunk);
        }
        probe.verify(
            response.status().as_u16(),
            total,
            &luminovia_backend::hex::encode_lower(&hash.finalize()),
            response.headers(),
        )
    }
    impl super::paths::Probe {
        pub(super) fn verify(
            &self,
            status: u16,
            total: u64,
            digest: &str,
            headers: &reqwest::header::HeaderMap,
        ) -> Result<(), &'static str> {
            if status != 200 || total != self.size || digest != self.digest {
                return Err("signed_bytes");
            }
            if self.uncached() && !super::headers::directive(headers, "no-store") {
                return Err("shell_cache");
            }
            Ok(())
        }
    }
}
mod capabilities {
    use serde::{Deserialize, Deserializer};

    // Named fields reject duplicates, missing keys and unexpected capability flags.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Capabilities {
        installation_id: String,
        edition: String,
        licence_status: String,
        customer_ready: bool,
        lms_available: bool,
        marketplace_available: bool,
        company_premium_switch_available: bool,
        #[serde(default, deserialize_with = "standard_flag")]
        academy_standard_only: Option<bool>,
    }

    // A prepared installation has no marker until course access is bound to
    // this release. An explicit null or false is never a valid marker.
    fn standard_flag<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
        bool::deserialize(d).map(Some)
    }
    pub(super) async fn check(
        response: reqwest::Response,
        id: &str,
        edition: &str,
        standard: bool,
    ) -> Result<(), &'static str> {
        http(response.status().as_u16(), response.headers())?;
        let bytes = super::headers::bounded(response).await?;
        identity(&bytes, id, edition, standard)
    }
    pub(super) fn http(
        status: u16,
        headers: &reqwest::header::HeaderMap,
    ) -> Result<(), &'static str> {
        if status != 200
            || !["private", "no-store"]
                .iter()
                .all(|v| super::headers::directive(headers, v))
        {
            return Err("capabilities_http");
        }
        Ok(())
    }
    pub(super) fn identity(
        bytes: &[u8],
        id: &str,
        edition: &str,
        standard: bool,
    ) -> Result<(), &'static str> {
        if !bytes.trim_ascii_start().starts_with(b"{") {
            return Err("capabilities_identity");
        }
        let c: Capabilities = serde_json::from_slice(bytes).map_err(|_| "capabilities_identity")?;
        if c.installation_id != id
            || c.edition != edition
            || c.licence_status != "active"
            || c.customer_ready
            || c.lms_available
            || c.marketplace_available
            || c.company_premium_switch_available
            || c.academy_standard_only
                .is_some_and(|flag| !standard || !flag)
        {
            return Err("capabilities_identity");
        }
        Ok(())
    }
}
mod evidence {
    //! Offline transport adapter. Validate every destination before describing
    //! the requests. Only response metadata and bounded capabilities cross back.
    use super::{CALLBACK, CAPABILITIES, Plan, RESTRICTED, capabilities};
    use reqwest::header::{CACHE_CONTROL, HeaderMap};
    use serde::Deserialize;
    use serde_json::{Value, json};
    use std::io::Read;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Evidence {
        status: u16,
        location: Option<String>,
        cache: Option<String>,
        digest: Option<String>,
        size: u64,
        body: Option<String>,
    }

    impl Evidence {
        fn headers(&self) -> Result<HeaderMap, &'static str> {
            let mut h = HeaderMap::new();
            if let Some(cache) = &self.cache {
                h.insert(CACHE_CONTROL, cache.parse().map_err(|_| "transport")?);
            }
            Ok(h)
        }
    }

    fn verify(plan: &Plan, rows: Vec<Evidence>) -> Result<(), &'static str> {
        let mut iter = rows.into_iter();
        let mut next = || iter.next().ok_or("transport");
        if plan.tls == "acme" {
            let r = next()?;
            plan.redirect(r.status, r.location.as_deref())?;
        }
        for p in &plan.probes {
            let r = next()?;
            p.verify(
                r.status,
                r.size,
                r.digest.as_deref().ok_or("signed_bytes")?,
                &r.headers()?,
            )?;
        }
        let r = next()?;
        capabilities::http(r.status, &r.headers()?)?;
        let body = r.body.ok_or("capabilities_identity")?;
        if body.len() > 8192 {
            return Err("response_size");
        }
        capabilities::identity(
            body.as_bytes(),
            &plan.installation_id,
            &plan.edition,
            plan.standard,
        )?;
        for _ in RESTRICTED {
            if next()?.status != 404 {
                return Err("restricted_route");
            }
        }
        if iter.next().is_some() {
            return Err("transport");
        }
        Ok(())
    }

    pub(crate) fn run() -> Result<Value, &'static str> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            plan: Plan,
            responses: Option<Vec<Vec<Evidence>>>,
        }
        let mut buf = Vec::new();
        std::io::stdin()
            .take(524289)
            .read_to_end(&mut buf)
            .map_err(|_| "target")?;
        if buf.len() > 524288 {
            return Err("target");
        }
        let Request { plan, responses } = serde_json::from_slice(&buf).map_err(|_| "target")?;
        let count = plan.validate()?.len();
        if let Some(rows) = responses {
            if rows.len() != count {
                return Err("addresses");
            }
            for address in rows {
                verify(&plan, address)?;
            }
            return Ok(json!({"checked":count}));
        }
        let mut requests = Vec::new();
        if plan.tls == "acme" {
            requests.push(json!({"path":CALLBACK,"secure":false,"limit":8192}));
        }
        for p in &plan.probes {
            requests.push(json!({"path":p.path,"limit":p.size,"hash":true}));
        }
        requests.push(json!({"path":CAPABILITIES,"limit":8192,"capabilities":true}));
        for path in RESTRICTED {
            requests.push(json!({"path":path,"limit":8192}));
        }
        Ok(json!({"requests":requests}))
    }
}
mod headers {
    use reqwest::header::HeaderMap;

    const RESPONSE_LIMIT: usize = 8192;

    pub(super) fn directive(headers: &HeaderMap, expected: &str) -> bool {
        headers
            .get_all(reqwest::header::CACHE_CONTROL)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .any(|value| value.trim().eq_ignore_ascii_case(expected))
    }

    pub(super) async fn bounded(mut response: reqwest::Response) -> Result<Vec<u8>, &'static str> {
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "transport")? {
            if body.len().saturating_add(chunk.len()) > RESPONSE_LIMIT {
                return Err("response_size");
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }
}
pub(super) use evidence::run as offline;
mod network;
mod paths {
    use serde::Deserialize;
    use std::collections::HashSet;
    const SHELL: [&str; 3] = ["/", "/auth/callback", "/auth/password"];
    const FRESH: [&str; 3] = ["/index.html", "/manifest.webmanifest?package=1", "/sw.js"];
    const DOWNLOAD: [&str; 5] = [
        "/api/client.ts",
        "/api/client.py",
        "/api/browser-sbom.cdx.json",
        "/api/dependency-licenses.txt",
        "/api/workflows.json",
    ];
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    pub(super) struct Probe {
        pub(super) path: String,
        pub(super) size: u64,
        pub(super) digest: String,
    }
    impl Probe {
        pub(super) fn uncached(&self) -> bool {
            FRESH.contains(&self.path.as_str()) || DOWNLOAD.contains(&self.path.as_str())
        }
    }
    pub(super) fn validate(probes: &[Probe]) -> Result<(), &'static str> {
        let mut paths = HashSet::new();
        let mut assets = 0;
        let index = probes
            .iter()
            .find(|p| p.path == "/index.html")
            .ok_or("entry_assets")?;
        for p in probes {
            let path = p.path.as_str();
            if !paths.insert(path) || !luminovia_backend::upload_policy::canonical_sha256(&p.digest)
            {
                return Err("entry_assets");
            }
            if SHELL.contains(&path) {
                if index.digest != p.digest || index.size != p.size {
                    return Err("signed_bytes");
                }
            } else if !p.uncached() && path != "/api/openapi.json" {
                let asset = path.strip_prefix("/assets/").ok_or("entry_assets")?;
                if asset.len() > 2048
                    || asset.split('/').any(|part| matches!(part, "" | "." | ".."))
                    || !asset
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"/-_.~".contains(&c))
                {
                    return Err("entry_assets");
                }
                assets += 1;
            }
        }
        if !(1..=16).contains(&assets)
            || !SHELL
                .into_iter()
                .chain(FRESH)
                .chain(["/api/openapi.json"])
                .all(|path| paths.contains(path))
        {
            return Err("entry_assets");
        }
        Ok(())
    }
}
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
