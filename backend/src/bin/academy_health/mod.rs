//! Offline Academy monitor. No database or Docker credentials enter this process.
mod inventory;
mod mail;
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

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use ed25519_dalek::{Signer, SigningKey, pkcs8::EncodePublicKey};
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn native_fixture() -> Value {
        let expected = json!({"installation_id":"9b225490-5319-4b8c-b551-e5ce93a2fafe","edition":"customer-managed","release_commit":"a".repeat(40)});
        let mut profile = expected.clone();
        profile["observed_at"] = json!(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs()
        );
        profile["licence_sha256"] = json!("b".repeat(64));
        profile["owners"] = json!({"schemaVersion":5,"deliveryOwner":"native-delivery-v1","functionOwner":"native-functions-v1","relayOwner":"native-relay-v1","composeOwner":"native-compose-v1"});
        profile["profile"] = json!({"nativeFunctionsRecorded":true,"nativeRelayRecorded":true,"nativeComposeRecorded":true,
                "inventory":{"edgeInputs":0,"legacyDeliveryWorkers":0,"pythonRelay":false}});
        profile["probes"] = json!({"rust_api":"healthy","file_validation":"format-only"});
        let wire = crate::academy_registry::runtime_profile::prepare(&json!({"profile":profile}))
            .unwrap()["wire"]
            .as_str()
            .unwrap()
            .to_owned();
        let key = SigningKey::from_bytes(&[8; 32]);
        let public =
            URL_SAFE_NO_PAD.encode(key.verifying_key().to_public_key_der().unwrap().as_bytes());
        let signature = URL_SAFE_NO_PAD.encode(
            key.sign(format!("Luminovia Academy Native Runtime v1\n{wire}").as_bytes())
                .to_bytes(),
        );
        json!({"expected":expected,"licence_digest":profile["licence_sha256"],"native_profile":{"public_key":public,"envelope":{"signature":signature,"wire":wire}},
            "expectIngress":false,"context":{"project":"academy-9b22549053194b8cb551e5ce93a2fafe"},"records":[],
            "topology":"recognised","legacy_facts":false,"staged_licence":"matched","licence_status":"active","database":{"state":"verified","course_access":"active"},
            "quotas":{"seats":{"state":"available"},"storage":{"state":"available"}},"backup":{"state":"fresh"},
            "services":{"db":"healthy","auth":"healthy","rest":"healthy","realtime":"healthy","storage":"healthy","api-gw":"healthy","mail-relay":"healthy"}})
    }
    #[test]
    fn native_health_still_requires_all_core_services() {
        let mut input = native_fixture();
        let topology = topology::evaluate(&input).unwrap();
        assert_eq!(topology["runtime_schema"], 5);
        assert!(topology["services"].get("functions").is_none());
        assert_eq!(topology["services"]["db"], "missing");
        assert_eq!(policy::evaluate(&input).unwrap()["status"], "healthy");
        for name in ["functions", "notification-mail"] {
            let mut bad = input.clone();
            bad["records"] = json!([{"service":name}]);
            bad["services"][name] = json!("healthy");
            assert!(topology::evaluate(&bad).is_none());
            assert!(policy::evaluate(&bad).is_none());
        }
        input["services"]["storage"] = json!("missing");
        assert_eq!(policy::evaluate(&input).unwrap()["status"], "degraded");
        input["services"]["storage"] = json!("healthy");
        input.as_object_mut().unwrap().remove("native_profile");
        assert_eq!(
            topology::evaluate(&input).unwrap()["services"]["functions"],
            "missing"
        );
        assert_eq!(policy::evaluate(&input).unwrap()["status"], "degraded");
        input["services"]["functions"] = json!("healthy");
        assert_eq!(policy::evaluate(&input).unwrap()["status"], "healthy");
    }
}
