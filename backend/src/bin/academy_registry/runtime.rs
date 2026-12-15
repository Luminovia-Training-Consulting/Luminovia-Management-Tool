//! Re-encode the schema in the original signing order. Reject duplicate
//! fields, alternate encodings and trailing bytes before trusting the target.
use super::{Digest, Sha256, Value, json};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::{Signature, VerifyingKey, pkcs8::DecodePublicKey};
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

pub(super) fn verify(input: &Value) -> Option<Value> {
    let wire = input["wire"].as_str()?;
    if wire.len() > 16384 {
        return None;
    }
    let envelope: Envelope = serde_json::from_str(wire).ok()?;
    let t = &envelope.target;
    let id = t
        .installation_id
        .parse::<luminovia_backend::identifiers::UserId>()
        .ok()?;
    let signature_bytes = URL_SAFE_NO_PAD.decode(&envelope.signature).ok()?;
    // Node's legacy verifier also round-trips base64url before accepting it;
    // reject alternate encodings even if the decoder accepts them.
    if envelope.version != 1
        || envelope.signature.len() != 86
        || !envelope.signature.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        || URL_SAFE_NO_PAD.encode(&signature_bytes) != envelope.signature
        || id.to_string() != t.installation_id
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
        || wire.strip_suffix('\n')? != serde_json::to_string(&envelope).ok()?
    {
        return None;
    }
    let encoded = input["public_key"].as_str()?;
    if encoded.len() > 128 {
        return None;
    }
    let key = VerifyingKey::from_public_key_der(&URL_SAFE_NO_PAD.decode(encoded).ok()?).ok()?;
    let signature = Signature::from_slice(&signature_bytes).ok()?;
    let contents = format!(
        "Luminovia Academy Runtime Handoff v1\n{}",
        serde_json::to_string(t).ok()?
    );
    key.verify_strict(contents.as_bytes(), &signature).ok()?;
    Some(json!({"sha256":format!("{:x}",Sha256::digest(contents.as_bytes()))}))
}
