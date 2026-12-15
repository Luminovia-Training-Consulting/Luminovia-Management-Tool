use crate::academy_operator::planned_terms;
use serde_json::{Value, json};

// The caller projects parsed v1/v2 requests, including their original wire
// spelling. Trials may be replayed but cannot be created through this command.
pub(super) fn plan(
    receipt: &Value,
    r: &Value,
    previous: Option<&Value>,
    historical: bool,
) -> Option<Value> {
    let v1 = match r.get("version")?.as_u64()? {
        1 => true,
        2 => false,
        _ => return None,
    };
    let action = r.get("action")?.as_str()?;
    let trial = historical && v1;
    let adopting = action == "adopt-licensed" || trial && action == "adopt-trial";
    let issuing = action == "initial-licensed" || trial && action == "initial-trial";
    let approved = receipt.pointer("/draft/licence")?;
    let package = match r.get("lms_package") {
        None => "premium",
        Some(s) if !v1 && matches!(s.as_str(), Some("standard" | "premium")) => s.as_str()?,
        _ => return None,
    };
    if receipt.pointer("/draft/request_id")? != r.get("draft_request_id")?
        || r.get("action_id")? == r.get("draft_request_id")?
        || adopting == r.get("existing_licence_sha256")?.is_null()
    {
        return None;
    }
    if let Some(prev) = previous {
        // Both timestamps have the same validated UTC millisecond spelling.
        if (!historical && v1 && prev["tier"] == "trial")
            || !(action == "renew" || trial && action == "convert-trial" && prev["tier"] == "trial")
            || r.get("preceding_licence_sha256")? != prev.get("licence_sha256")?
            || r["issued_at"].as_str()? <= prev["request"]["issued_at"].as_str()?
            || r["expires_at"].as_str()? <= prev["request"]["expires_at"].as_str()?
            || (prev["request"]["lms_package"] == "standard" && r.get("lms_package").is_none())
        {
            return None;
        }
    } else if !r.get("preceding_licence_sha256")?.is_null()
        || !(issuing || adopting)
        || (issuing
            && (r["release_commit"] != approved["release_commit"]
                || r["limits"] != approved["limits"]))
        || approved.get("lms_package").is_some_and(|s| s != package)
    {
        return None;
    }
    let tier = match action {
        "renew" if v1 => previous?.get("tier")?.as_str()?,
        "initial-trial" | "adopt-trial" => "trial",
        _ => "licensed",
    };
    let module = if package == "standard" {
        "lms-standard"
    } else {
        "lms"
    };
    let terms = planned_terms(json!({
        "installation_id":receipt["installation_id"],"edition":receipt["draft"]["target"]["edition"],
        "release_commit":r["release_commit"],"issued_at":r["issued_at"],"starts_at":r["starts_at"],
        "expires_at":r["expires_at"],"grace_until":r["grace_until"],"modules":[module],"limits":r["limits"]
    }))?;
    Some(json!({"terms":terms,"tier":tier}))
}
