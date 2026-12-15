//! Offline Academy monitor. No database or Docker credentials enter this process.
mod inventory;
mod policy;
mod topology;

use serde_json::Value;
use std::io::{self, Read};

pub(super) fn run(topology_only: bool) -> Option<Value> {
    const LIMIT: u64 = 2 * 1024 * 1024;
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    let mut input: Value = serde_json::from_slice(&bytes).ok()?;
    if topology_only {
        return topology::evaluate(&input);
    }
    let mut result = inventory::evaluate(&input)?;
    input["database"] = result["database"].take();
    input["quotas"] = result["quotas"].take();
    let mut report = policy::evaluate(&input)?;
    report["database"] = input["database"].take();
    report["quotas"] = input["quotas"].take();
    Some(report)
}
