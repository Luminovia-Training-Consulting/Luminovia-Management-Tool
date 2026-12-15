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
pub(super) fn http(status: u16, headers: &reqwest::header::HeaderMap) -> Result<(), &'static str> {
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
