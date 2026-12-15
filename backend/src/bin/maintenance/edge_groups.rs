//! Only remove adapters whose ingress and worker handoff is already approved.
//! The installed controller independently pins each sorted path group.
#[path = "../common/delivery_inputs.rs"]
mod delivery_inputs;
#[path = "../common/edge_inputs.rs"]
mod edge_inputs;
use delivery_inputs::DELIVERY;
use edge_inputs::GROUPS;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
};

const INVALID: &str = "invalid_edge_handoff";

pub(crate) fn run() -> Result<(), &'static str> {
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() > 4096 {
        return Err(INVALID);
    }
    let flags: Vec<&str> = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    let enabled: BTreeSet<_> = flags.iter().copied().collect();
    let has = |key: &str| enabled.contains(key);
    if enabled.len() != flags.len()
        || has("lti_full") && !has("lti")
        || has("branding") && !has("documents")
        || has("direct_accounts") && !(has("portal") && has("invite"))
        || has("relay") && !(has("delivery") && has("no_edge"))
        || has("no_edge") && !has("all_edge_handlers_native")
        || has("all_edge_handlers_native") && !GROUPS.iter().all(|(k, _)| *k == "no_edge" || has(k))
    {
        return Err(INVALID);
    }
    let groups: BTreeMap<_, _> = GROUPS
        .iter()
        .chain(DELIVERY)
        .copied()
        .filter(|(k, _)| has(k))
        .collect();
    if groups.len() != enabled.len() {
        return Err(INVALID);
    }
    serde_json::to_writer(io::stdout().lock(), &groups).map_err(|_| INVALID)
}
