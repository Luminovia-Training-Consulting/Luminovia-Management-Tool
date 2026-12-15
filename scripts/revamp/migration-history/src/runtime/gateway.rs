//! Bind the packaged Caddyfile to the portal contract from the isolated
//! backend checkout. Activation additionally checks the full API registry.
#[path = "../../../../../backend/src/bin/common/storage_gateway.rs"]
mod storage_gateway;

use serde_json::Value;
use std::io;

const PORTAL: &str = include_str!("../../../../../backend/src/contracts/portal.json");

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
