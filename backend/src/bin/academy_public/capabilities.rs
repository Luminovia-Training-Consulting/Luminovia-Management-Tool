use serde::Deserialize;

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
}
pub(super) async fn check(
    response: reqwest::Response,
    id: &str,
    edition: &str,
) -> Result<(), &'static str> {
    if response.status() != 200
        || !["private", "no-store"]
            .iter()
            .all(|v| super::headers::directive(response.headers(), v))
    {
        return Err("capabilities_http");
    }
    let bytes = super::headers::bounded(response).await?;
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return Err("capabilities_identity");
    }
    let c: Capabilities = serde_json::from_slice(&bytes).map_err(|_| "capabilities_identity")?;
    if c.installation_id != id
        || c.edition != edition
        || c.licence_status != "active"
        || c.customer_ready
        || c.lms_available
        || c.marketplace_available
        || c.company_premium_switch_available
    {
        return Err("capabilities_identity");
    }
    Ok(())
}
