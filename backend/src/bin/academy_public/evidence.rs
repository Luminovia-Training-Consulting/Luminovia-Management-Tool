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
