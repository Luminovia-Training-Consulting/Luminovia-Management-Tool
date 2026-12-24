use super::{Value, canonical_sha256, json};

fn summary(draft: &Value, record: &Value) -> Option<Value> {
    let mut out = json!({
        "request_id": draft.pointer("/draft/request_id")?,
        "installation_id": draft.get("installation_id")?,
        "purpose": draft.pointer("/draft/purpose")?,
        "approved_release": draft.pointer("/draft/licence/release_commit")?,
        "licence_action_id": record.pointer("/request/licence_action_id")?,
        "handoff_sha256": record.get("handoff_sha256")?,
        "licence_sha256": record.get("licence_sha256")?,
    });
    if let Some(at) = record.get("confirmed_at") {
        out["status"] = json!("handover-confirmed");
        out["confirmed_at"] = at.clone();
    } else {
        out["status"] = json!("handover-review");
        out["approval"] = json!(format!(
            "CONFIRM {}",
            record.get("approval_sha256")?.as_str()?
        ));
    }
    Some(out)
}

pub(super) fn plan(input: &Value) -> Option<Value> {
    let draft = input.get("draft")?;
    match input.get("operation")?.as_str()? {
        "summary" => return summary(draft, input.get("record")?),
        "status" => {}
        _ => return None,
    }
    let approved = draft.pointer("/draft/licence/release_commit")?.as_str()?;
    let artifacts = input.get("artifacts")?;
    let handoff = match artifacts.get("handoff_sha256") {
        None | Some(Value::Null) => false,
        Some(hash) if canonical_sha256(hash.as_str()?) => true,
        _ => return None,
    };
    let current = match input.get("licence")? {
        Value::Null => Value::Null,
        row => json!({
            "action_id": row.pointer("/request/action_id")?,
            "release_commit": row.pointer("/request/release_commit")?.as_str()?,
            "tier": row.get("tier")?,
            "state": artifacts.get("licence_state")?.as_str()?,
            "exported": artifacts.get("licence_exported")?.as_bool()?,
        }),
    };
    let confirmed = match input.get("confirmed")? {
        Value::Null => Value::Null,
        receipt => summary(draft, receipt)?,
    };
    let status = if !confirmed.is_null() {
        "handover-confirmed"
    } else if handoff
        && current["exported"] == true
        && current["state"] == "active"
        && current["release_commit"] == approved
    {
        "ready-for-handover"
    } else if !current.is_null() || handoff {
        "preparing-handover"
    } else {
        "draft-approved"
    };
    Some(json!({
        "status": status,
        "request_id": draft.pointer("/draft/request_id")?,
        "installation_id": draft.get("installation_id")?,
        "purpose": draft.pointer("/draft/purpose")?,
        "edition": draft.pointer("/draft/target/edition")?,
        "approved_release": approved,
        "handoff_exported": handoff,
        "current_licence": current,
        "handover": confirmed,
    }))
}
