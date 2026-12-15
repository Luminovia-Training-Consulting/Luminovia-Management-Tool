//! Only a public SPKI key and canonical, unpadded base64url signature
//! cross the operator boundary. Each caller defines its own signing domain.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::{Signature, VerifyingKey, pkcs8::DecodePublicKey};
use serde_json::Value;

pub(super) fn check(encoded: &str, signature: &str, message: &[u8]) -> Option<()> {
    if signature.len() != 86 || encoded.len() > 128 {
        return None;
    }
    let sig = URL_SAFE_NO_PAD.decode(signature).ok()?;
    let key = URL_SAFE_NO_PAD.decode(encoded).ok()?;
    if URL_SAFE_NO_PAD.encode(&sig) != signature || URL_SAFE_NO_PAD.encode(&key) != encoded {
        return None;
    }
    let key = VerifyingKey::from_public_key_der(&key).ok()?;
    key.verify_strict(message, &Signature::from_slice(&sig).ok()?)
        .ok()
}

pub(super) fn release(input: &Value) -> Option<()> {
    let manifest = input["manifest_sha256"].as_str()?;
    let licence = input["licence_sha256"].as_str()?;
    if !super::canonical_sha256(manifest) || !super::canonical_sha256(licence) {
        return None;
    }
    let message = format!("Luminovia Academy Browser Release v1\n{manifest}\n{licence}");
    check(
        input["public_key"].as_str()?,
        input["signature"].as_str()?,
        message.as_bytes(),
    )
}
