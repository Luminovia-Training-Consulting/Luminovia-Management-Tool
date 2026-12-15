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
    // A missing legacy field differs from a present but malformed digest.
    // Older monitors supply the already classified staged_licence.
    if let Some(raw) = input.get("licence_digest") {
        let expected = raw.as_str()?;
        if !luminovia_backend::upload_policy::canonical_sha256(expected)
            || input.get("staged_licence").is_some()
        {
            return None;
        }
        let status = match input.get("staged_digest") {
            None => "legacy_metadata",
            Some(digest) if digest == expected => "matched",
            _ => "target_mismatch",
        };
        input["staged_licence"] = Value::from(status);
    }
    let mut result = inventory::evaluate(&input)?;
    input["database"] = result["database"].take();
    input["quotas"] = result["quotas"].take();
    let mut report = policy::evaluate(&input)?;
    report["staged_licence"] = input["staged_licence"].take();
    report["database"] = input["database"].take();
    report["quotas"] = input["quotas"].take();
    Some(report)
}
