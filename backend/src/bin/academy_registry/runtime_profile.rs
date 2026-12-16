//! An operator may attest a native installation for a short observation window.
//! Keep the existing runtime handoff domain and the licence wire format intact.
use super::{Value, canonical_sha256, installation, json, signature};
use std::time::{SystemTime, UNIX_EPOCH};

const DOMAIN: &str = "Luminovia Academy Native Runtime v1\n";
const WINDOW: u64 = 900;

fn payload(value: &Value) -> Option<String> {
    let id = value["installation_id"].as_str()?;
    let revision = value["release_commit"].as_str()?;
    let edition = value["edition"].as_str()?;
    let licence = value["licence_sha256"].as_str()?;
    let observed = value["observed_at"].as_u64()?;
    if !installation(id)
        || !matches!(edition, "customer-managed" | "customer-self-hosted")
        || revision.len() != 40
        || !revision
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        || !canonical_sha256(licence)
        || observed == 0
        || observed > 9_007_199_254_740_991
    {
        return None;
    }
    // Require explicit evidence for every handoff. Unknown inventory, the
    // transitional owner combinations and extra unreviewed fields fail closed.
    let approved = json!({
        "installation_id":id,"edition":edition,"release_commit":revision,
        "licence_sha256":licence,"observed_at":observed,
        "owners":{"schemaVersion":5,"deliveryOwner":"native-delivery-v1",
            "functionOwner":"native-functions-v1","relayOwner":"native-relay-v1",
            "composeOwner":"native-compose-v1"},
        "profile":{"nativeFunctionsRecorded":true,"nativeRelayRecorded":true,"nativeComposeRecorded":true,
            "inventory":{"edgeInputs":0,"legacyDeliveryWorkers":0,"pythonRelay":false}},
        "probes":{"rust_api":"healthy","file_validation":"format-only"}
    });
    if value != &approved {
        return None;
    }
    serde_json::to_string(&approved).ok()
}

pub(crate) fn prepare(input: &Value) -> Option<Value> {
    let wire = payload(input.get("profile")?)?;
    Some(json!({"wire":wire}))
}

fn verified(input: &Value, now: u64) -> Option<bool> {
    let Some(evidence) = input.get("native_profile") else {
        return Some(false);
    };
    let envelope = evidence.get("envelope")?.as_object()?;
    if envelope.len() != 2 {
        return None;
    }
    let wire = envelope.get("wire")?.as_str()?;
    if wire.len() > 4096 {
        return None;
    }
    signature::check(
        evidence.get("public_key")?.as_str()?,
        envelope.get("signature")?.as_str()?,
        format!("{DOMAIN}{wire}").as_bytes(),
    )?;
    let value: Value = serde_json::from_str(wire).ok()?;
    let expected = input.get("expected")?;
    if payload(&value)? != wire
        || now.checked_sub(value["observed_at"].as_u64()?)? > WINDOW
        || value.get("licence_sha256")? != input.get("licence_digest")?
        || ["installation_id", "edition", "release_commit"]
            .into_iter()
            .any(|key| value.get(key) != expected.get(key))
    {
        return None;
    }
    if let Some(context) = input.get("context") {
        let project = format!(
            "academy-{}",
            value["installation_id"].as_str()?.replace('-', "")
        );
        if context["project"] != project {
            return None;
        }
    }
    Some(true)
}

pub(crate) fn native(input: &Value) -> Option<bool> {
    verified(
        input,
        SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs(),
    )
}

pub(super) fn plan(input: &Value) -> Option<Value> {
    native(input)?.then(
        || json!({"schemaVersion":5,"functions":false,"notification-mail":false,"native":true}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use ed25519_dalek::{Signer, SigningKey, pkcs8::EncodePublicKey};
    fn sample() -> Value {
        json!({"installation_id":"9b225490-5319-4b8c-b551-e5ce93a2fafe","edition":"customer-managed",
            "release_commit":"a".repeat(40),"licence_sha256":"b".repeat(64),"observed_at":1234567,
            "owners":{"schemaVersion":5,"deliveryOwner":"native-delivery-v1","functionOwner":"native-functions-v1",
            "relayOwner":"native-relay-v1","composeOwner":"native-compose-v1"},
            "profile":{"nativeFunctionsRecorded":true,"nativeRelayRecorded":true,"nativeComposeRecorded":true,
                "inventory":{"edgeInputs":0,"legacyDeliveryWorkers":0,"pythonRelay":false}},
            "probes":{"rust_api":"healthy","file_validation":"format-only"}})
    }
    #[test]
    fn no_partial_owner_or_unknown_inventory() {
        for pointer in [
            "/owners/schemaVersion",
            "/owners/functionOwner",
            "/profile/inventory",
            "/profile/nativeRelayRecorded",
            "/probes/rust_api",
            "/probes/file_validation",
        ] {
            let mut value = sample();
            *value.pointer_mut(pointer).unwrap() = Value::Null;
            assert!(payload(&value).is_none());
        }
        let mut value = sample();
        value["profile"]["inventory"]["edgeInputs"] = json!(1);
        assert!(payload(&value).is_none());
        assert_eq!(verified(&json!({}), 1234567), Some(false));
        assert_eq!(verified(&json!({"native_profile":true}), 1234567), None);
    }
    #[test]
    fn signed_scope_cannot_move_to_another_project_edition_or_release() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let public =
            URL_SAFE_NO_PAD.encode(key.verifying_key().to_public_key_der().unwrap().as_bytes());
        for edition in ["customer-self-hosted", "customer-managed"] {
            let mut facts = sample();
            facts["edition"] = json!(edition);
            let wire = payload(&facts).unwrap();
            let signature =
                URL_SAFE_NO_PAD.encode(key.sign(format!("{DOMAIN}{wire}").as_bytes()).to_bytes());
            let request = json!({"native_profile":{"envelope":{"signature":signature,"wire":wire},"public_key":public},
                "expected":facts,"licence_digest":facts["licence_sha256"],"context":{"project":"academy-9b22549053194b8cb551e5ce93a2fafe"}});
            assert_eq!(verified(&request, 1234567 + WINDOW), Some(true));
            assert_eq!(verified(&request, 1234567 + WINDOW + 1), None);
            assert_eq!(verified(&request, 1234566), None);
            for pointer in [
                "/native_profile/envelope/signature",
                "/native_profile/envelope/wire",
                "/context/project",
                "/expected/edition",
                "/expected/release_commit",
                "/expected/installation_id",
                "/licence_digest",
            ] {
                let mut bad = request.clone();
                *bad.pointer_mut(pointer).unwrap() = json!("wrong");
                assert_eq!(verified(&bad, 1234567), None);
            }
        }
    }
}
