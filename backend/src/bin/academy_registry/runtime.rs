//! Re-encode the schema in the original signing order. Reject duplicate
//! fields, alternate encodings and trailing bytes before trusting the target.
use super::{Digest, Sha256, Value, json};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u8,
    target: Target,
    signature: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Target {
    installation_id: String,
    edition: String,
    portal_origin: String,
    runtime_directory: String,
    source_revision: String,
}

// Match the handoff contract (RFC UUID versions 1-8 plus nil and max).
// Serialize the typed target so the signing order never depends on map order.
fn canonical_target(t: &Target) -> Option<String> {
    if !super::installation(&t.installation_id)
        || !matches!(
            t.edition.as_str(),
            "customer-managed" | "customer-self-hosted"
        )
        || t.portal_origin.encode_utf16().count() > 261
        || t.runtime_directory.encode_utf16().count() > 240
        || t.source_revision.len() != 40
        || !t
            .source_revision
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return None;
    }
    serde_json::to_string(t).ok()
}

pub(super) fn prepare(mut input: Value) -> Option<Value> {
    let t: Target = serde_json::from_value(input.get_mut("target")?.take()).ok()?;
    Some(json!({"wire":canonical_target(&t)?}))
}

pub(super) fn verify(input: &Value) -> Option<Value> {
    let wire = input["wire"].as_str()?;
    if wire.len() > 16384 {
        return None;
    }
    let envelope: Envelope = serde_json::from_str(wire).ok()?;
    let t = &envelope.target;
    let target = canonical_target(t)?;
    if envelope.version != 1 || wire.strip_suffix('\n')? != serde_json::to_string(&envelope).ok()? {
        return None;
    }
    let contents = format!("Luminovia Academy Runtime Handoff v1\n{}", target);
    super::signature::check(
        input["public_key"].as_str()?,
        &envelope.signature,
        contents.as_bytes(),
    )?;
    Some(
        json!({"wire":target, "sha256":luminovia_backend::hex::encode_lower(&Sha256::digest(contents.as_bytes()))}),
    )
}
