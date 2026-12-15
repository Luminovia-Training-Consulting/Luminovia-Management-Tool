use serde_json::{Value, json};

fn matches_approval(draft: &Value, licence: &Value, request: &Value) -> bool {
    draft.pointer("/draft/request_id") == request.get("draft_request_id")
        && licence.pointer("/request/action_id") == request.get("licence_action_id")
        && licence.pointer("/request/draft_request_id") == request.get("draft_request_id")
        && licence.get("installation_id") == draft.get("installation_id")
        && licence.pointer("/request/release_commit")
            == draft.pointer("/draft/licence/release_commit")
        && licence.pointer("/request/agreement_reference") == request.get("agreement_reference")
}

/// Produce the receipt fields that can be recorded after artifact and licence checks.
pub(super) fn plan(
    draft: &Value,
    request: &Value,
    licence: &Value,
    artifacts: &Value,
) -> Option<Value> {
    if !matches_approval(draft, licence, request)
        || artifacts.get("licence_exported").and_then(Value::as_bool) != Some(true)
        || artifacts.get("licence_state").and_then(Value::as_str) != Some("active")
    {
        return None;
    }
    let handoff_sha256 = artifacts.get("handoff_sha256")?.as_str()?;
    if !luminovia_backend::upload_policy::canonical_sha256(handoff_sha256) {
        return None;
    }
    let licence_sha256 = licence.get("licence_sha256")?.as_str()?;
    Some(json!({"handoff_sha256": handoff_sha256, "licence_sha256": licence_sha256}))
}

/// Validate a recorded fulfilment against its approved draft and licence action.
pub(super) fn valid(draft: &Value, receipt: &Value, licence: &Value) -> bool {
    let Some(request) = receipt.get("request") else {
        return false;
    };
    let millis = |v: &Value| {
        let s = v.as_str()?;
        let normalized;
        let s = if s.len() == 17 && s.ends_with('Z') {
            normalized = format!("{}:00Z", s.strip_suffix('Z')?);
            &normalized
        } else {
            s
        };
        let t =
            time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok()?;
        Some(t.unix_timestamp_nanos().div_euclid(1_000_000))
    };
    let Some(confirmed) = millis(&receipt["confirmed_at"]) else {
        return false;
    };
    matches_approval(draft, licence, request)
        && receipt.get("licence_sha256") == licence.get("licence_sha256")
        && [
            &draft["approved_at"],
            &licence["recorded_at"],
            &licence["request"]["starts_at"],
        ]
        .iter()
        .all(|v| millis(v).is_some_and(|start| start <= confirmed))
        && millis(&licence["request"]["expires_at"]).is_some_and(|end| confirmed < end)
}
