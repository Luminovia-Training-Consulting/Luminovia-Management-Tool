//! Offline private registry decisions. The caller retains its registry lock
//! and signing keys. No paths, subprocesses or database access here.
pub(super) mod archive;
mod archive_writer;
mod browser_inventory;
mod browser_sbom;
mod browser_secrets;
mod browser_shell;
mod catalogue;
mod catalogue_digest;
mod catalogue_history;
mod client_path;
mod client_templates;
pub(super) mod clients;
mod drafts;
mod fulfilment;
mod history;
mod licence_summary;
mod ordered;
mod readiness;
mod runtime;
pub(crate) mod runtime_profile;
pub(super) mod sbom_build;
mod sbom_components;
mod sbom_packages;
mod sbom_trace;
mod sbom_workbox;
mod signature;
mod transition;
use luminovia_backend::upload_policy::canonical_sha256;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{self, Read};

fn installation(id: &str) -> bool {
    if !luminovia_backend::identifiers::canonical_uuid(id) {
        return false;
    }
    let bytes = id.as_bytes();
    matches!(
        id,
        "00000000-0000-0000-0000-000000000000" | "ffffffff-ffff-ffff-ffff-ffffffffffff"
    ) || (matches!(bytes[14], b'1'..=b'8') && matches!(bytes[19], b'8' | b'9' | b'a' | b'b'))
}

fn approval(draft: &Value, domain: &str, wire: &str) -> Option<Value> {
    let parent = draft["approval_sha256"].as_str()?;
    if !canonical_sha256(parent) {
        return None;
    }
    let mut sha = Sha256::new();
    sha.update(format!(
        "Luminovia Academy {domain} Approval v1\n{parent}\n"
    ));
    sha.update(wire.as_bytes());
    Some(json!(luminovia_backend::hex::encode_lower(&sha.finalize())))
}

fn handoff(draft: &Value, wire: &str, plan: &Value) -> Option<Value> {
    let handoff = plan["handoff_sha256"].as_str()?;
    let licence = plan["licence_sha256"].as_str()?;
    if !canonical_sha256(handoff) || !canonical_sha256(licence) {
        return None;
    }
    let payload = format!(
        r#"{{"request":{wire},"handoff_sha256":"{handoff}","licence_sha256":"{licence}"}}"#
    );
    approval(draft, "Fulfilment", &payload)
}

fn licence(
    draft: &Value,
    wire: &str,
    request: &Value,
    previous: Option<&Value>,
    historical: bool,
) -> Option<Value> {
    let mut plan = transition::plan(draft, request, previous, historical)?;
    plan["approval_sha256"] = approval(draft, "Licence", wire)?;
    Some(plan)
}

fn evaluate(input: Value) -> Option<Value> {
    let mode = input["action"].as_str()?;
    match mode {
        "browser-manifest" => return browser_inventory::plan(&input),
        "browser-release" => return Some(json!({"verified":signature::release(&input).is_some()})),
        "handover-artifacts" => return fulfilment::artifacts(&input),
        "runtime-profile-target" => return runtime_profile::prepare(&input),
        "runtime-profile" => return runtime_profile::plan(&input),
        "runtime" => return runtime::verify(&input),
        "runtime-target" => return runtime::prepare(input),
        "drafts" | "draft-plan" | "verify-drafts" => return drafts::plan(&input),
        "licence-review" | "licence-history" | "licence-export" | "handover-state" => {
            return history::evaluate(&input);
        }
        "readiness" => return readiness::plan(&input),
        _ => {}
    }
    let draft = input.get("draft")?;
    let wire = input["wire"].as_str()?;
    let request: Value = serde_json::from_str(wire).ok()?;
    match mode {
        "licence" => licence(
            draft,
            wire,
            &request,
            input.get("previous").filter(|p| !p.is_null()),
            false,
        ),
        "fulfilment" => {
            let mut plan = fulfilment::plan(
                draft,
                &request,
                input.get("licence")?,
                input.get("artifacts")?,
            )?;
            plan["approval_sha256"] = handoff(draft, wire, &plan)?;
            Some(plan)
        }
        _ => None,
    }
}

pub(super) fn run() -> Option<Value> {
    // Allow escaping of serialized requests within the 4 MiB registry.
    const MAX: u64 = 8 * 1024 * 1024;
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX {
        return None;
    }
    evaluate(serde_json::from_slice(&bytes).ok()?)
}
