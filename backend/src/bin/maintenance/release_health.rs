//! Offline health gate for a staged release. No network access, API keys,
//! container logs, environment variables or operator-supplied service lists.
use super::health_policy::{internal_rest_ready, public_jwks};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    io::{self, Read},
};

const INVALID: &str = "invalid release health evidence";
const MAX: u64 = 13 * 1024 * 1024;
const REQUIRED: [&str; 8] = [
    "/luminovia-supabase-auth-1",
    "/luminovia-supabase-rest-1",
    "/luminovia-supabase-realtime-1",
    "/luminovia-supabase-storage-1",
    "/luminovia-supabase-api-gw-1",
    "/luminovia-supabase-db-1",
    "/luminovia-supabase-mailpit-1",
    "/luminovia-portal-web-1",
];
const EDGE: &str = "/luminovia-supabase-functions-1";
const RELAY: &str = "/luminovia-supabase-mail-relay-1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    edge: bool,
    relay: bool,
    containers: Vec<Container>,
    jwks: String,
    capabilities: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Container {
    name: String,
    running: bool,
    paused: bool,
    oom: bool,
    restarting: bool,
    health: String,
}

fn assess(evidence: Evidence) -> &'static str {
    let mut expected = BTreeSet::from(REQUIRED);
    if evidence.edge {
        expected.insert(EDGE);
    }
    if evidence.relay {
        expected.insert(RELAY);
    }
    for state in evidence.containers {
        if !expected.remove(state.name.as_str())
            || !state.running
            || state.paused
            || state.oom
            || state.restarting
            || !(state.health == "healthy"
                || (state.name == "/luminovia-portal-web-1" && state.health.is_empty()))
        {
            return "runtime_container_health_failed";
        }
    }
    if !expected.is_empty() {
        return "runtime_container_health_failed";
    }
    if !public_jwks(evidence.jwks.as_bytes()) {
        return "private_signing_material_in_public_jwks";
    }
    if !internal_rest_ready(evidence.capabilities.as_bytes()) {
        return "public_rest_health_failed";
    }
    "native-health-v1"
}

pub(crate) fn run() -> Result<(), &'static str> {
    let mut bytes = Vec::new();
    io::stdin()
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() as u64 > MAX {
        return Err(INVALID);
    }
    let evidence = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    println!("{}", assess(evidence));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn healthy(edge: bool, relay: bool) -> Evidence {
        let containers = REQUIRED
            .into_iter()
            .chain(edge.then_some(EDGE))
            .chain(relay.then_some(RELAY))
            .map(|name| Container {
                name: name.into(),
                running: true,
                paused: false,
                oom: false,
                restarting: false,
                health: if name.contains("portal-web") {
                    String::new()
                } else {
                    "healthy".into()
                },
            })
            .collect();
        Evidence {
            edge,
            relay,
            containers,
            jwks: r#"{"keys":[{"kty":"EC"}]}"#.into(),
            capabilities: r#"{"edition":"internal","licence_status":"not-required"}"#.into(),
        }
    }
    #[test]
    fn exact_container_contract_per_profile() {
        for edge in [false, true] {
            for relay in [false, true] {
                assert_eq!(assess(healthy(edge, relay)), "native-health-v1");
                let mut missing = healthy(edge, relay);
                missing.containers.pop();
                assert_eq!(assess(missing), "runtime_container_health_failed");
                let mut duplicate = healthy(edge, relay);
                duplicate.containers[0].name = REQUIRED[1].into();
                assert_eq!(assess(duplicate), "runtime_container_health_failed");
            }
        }
    }
    #[test]
    fn rejects_bad_state_and_responses() {
        for i in 0..6 {
            let mut probe = healthy(false, false);
            let first = &mut probe.containers[0];
            match i {
                0 => first.paused = true,
                1 => first.oom = true,
                2 => first.restarting = true,
                3 => first.running = false,
                4 => first.health.clear(),
                _ => probe.containers[7].health = "unhealthy".into(),
            }
            assert_eq!(assess(probe), "runtime_container_health_failed");
        }
        let mut probe = healthy(false, false);
        probe.jwks = r#"{"keys":[{"kty":"RSA","d":"private"}]}"#.into();
        assert_eq!(assess(probe), "private_signing_material_in_public_jwks");
        let mut probe = healthy(false, false);
        probe.capabilities = "{}".into();
        assert_eq!(assess(probe), "public_rest_health_failed");
    }
}
