//! Bind the packaged Caddyfile to the portal contract from the isolated
//! backend checkout. Activation additionally checks the full API registry.
#[path = "../../../../../backend/crates/luminovia-domain/src/storage_gateway.rs"]
mod storage_gateway;

use serde_json::Value;
use std::io;

const PORTAL: &str = include_str!("../../../../../backend/src/contracts/portal.json");

// The hosted reset rebuilds the legacy database. Native web containers
// use the fixed 404 handler even if the storage flag is missing at startup.
pub(super) fn native_web(source: &str) -> io::Result<String> {
    const LEGACY: &str = "      PORTAL_CADDY_RESET_PROFILE: cms_hosted_reset";
    const NATIVE: &str = "      PORTAL_CADDY_RESET_PROFILE: portal_no_reset";
    if source.matches("PORTAL_CADDY_RESET_PROFILE").count() != 1
        || !source.lines().any(|line| line == LEGACY)
        || source.matches("cms_hosted_reset").count() != 1
        || source.contains(['\r', '\0'])
        || !source.ends_with('\n')
    {
        return Err(io::Error::other("unexpected hosted reset configuration"));
    }
    Ok(source.replacen(LEGACY, NATIVE, 1))
}

pub(super) fn verify(raw: &str) -> io::Result<()> {
    let groups = storage_gateway::parse(raw).map_err(io::Error::other)?;
    let routes = storage_gateway::function_routes(&groups).map_err(io::Error::other)?;
    let names = super::retirement::function_names();
    if !routes.keys().eq(names.iter()) {
        return Err(io::Error::other(
            "native function routes differ from the Edge retirement inventory",
        ));
    }
    let posts = storage_gateway::posts(&groups);
    let contract: Value = serde_json::from_str(PORTAL)?;
    for table in [
        "portalHttpMethods",
        "portalHttpActions",
        "portalHttpPutTargets",
        "portalHttpPutVersions",
    ] {
        let aliases = contract[table]
            .as_object()
            .ok_or_else(|| io::Error::other("invalid portal contract"))?;
        for name in aliases.keys() {
            if !posts.contains(format!("/rest/v1/rpc/{name}").as_str()) {
                return Err(io::Error::other(format!(
                    "missing Rust POST handler for portal API {name}"
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const GATEWAY: &str = include_str!("../../../../../deploy/hostinger/Caddyfile");

    #[test]
    fn native_web_uses_the_disabled_reset_handler() {
        let base = include_str!("../../../../../deploy/hostinger/compose.yml");
        let web = native_web(base).unwrap();
        assert!(web.contains("PORTAL_CADDY_RESET_PROFILE: portal_no_reset"));
        assert!(!web.contains("cms_hosted_reset"));
        assert_eq!(web.replace("portal_no_reset", "cms_hosted_reset"), base);
        assert!(native_web(&web).is_err());
        assert!(
            native_web(&format!(
                "{base}      PORTAL_CADDY_RESET_PROFILE: duplicate\n"
            ))
            .is_err()
        );
        assert!(native_web(&base.replace("cms_hosted_reset", "other")).is_err());
    }

    #[test]
    fn production_gateway_covers_native_entry_points_and_portal_contract() {
        verify(GATEWAY).unwrap();
        let groups = storage_gateway::parse(GATEWAY).unwrap();
        let families = storage_gateway::function_routes(&groups).unwrap();
        for name in [
            "accounts",
            "calendar-feed",
            "company-integration",
            "course-documents",
            "files",
            "human-login",
            "human-recovery",
            "invite-lecturer",
            "learning-lti",
            "mail-admin",
            "portal-api",
            "website-enquiries",
        ] {
            assert!(families.contains_key(name), "{name}");
        }
        assert_eq!(families.len(), 12);
    }

    #[test]
    fn missing_calendar_route_or_recovery_policy_stops_packaging() {
        for original in ["/functions/v1/calendar-feed", "email_recovery_required"] {
            let modified = GATEWAY.replace(original, "not-configured");
            assert_ne!(modified, GATEWAY);
            assert!(verify(&modified).is_err(), "{original}");
        }
    }
}
