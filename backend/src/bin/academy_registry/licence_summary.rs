use serde_json::{Value, json};

/// Keep the customer CLI summary projection in the verified registry operator.
/// The caller supplies only the receipt fields already held in its private registry.
pub(super) fn plan(input: &Value) -> Option<Value> {
    let mut result = Vec::new();
    for receipt in input["entries"].as_array()? {
        let request = &receipt["request"];
        let mut summary = json!({
            "action_id": request["action_id"],
            "draft_request_id": request["draft_request_id"],
            "action": request["action"],
            "tier": receipt["tier"],
            "installation_id": receipt["installation_id"],
            "release_commit": request["release_commit"],
            "limits": request["limits"],
            "issued_at": request["issued_at"],
            "starts_at": request["starts_at"],
            "expires_at": request["expires_at"],
            "grace_until": request["grace_until"],
            "approval": format!("ISSUE {}", receipt["approval_sha256"].as_str()?),
        });
        if let Some(recorded_at) = receipt["recorded_at"].as_str() {
            summary["recorded_at"] = json!(recorded_at);
            summary["licence_sha256"] = receipt.get("licence_sha256")?.clone();
        }
        result.push(summary);
    }
    Some(Value::Array(result))
}
