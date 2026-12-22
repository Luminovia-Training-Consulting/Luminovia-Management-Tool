use super::{Digest, Sha256, Value, fulfilment, handoff, json, licence, licence_summary};
use std::collections::{HashMap, HashSet};

/// Check the full chain before returning even a single requested entry.
/// Candidate requests retain their serialized spelling for approval digests.
/// On replay the predecessor is the entry before the original issuance.
pub(super) fn evaluate(input: &Value) -> Option<Value> {
    let mut drafts = HashMap::new();
    for draft in input["drafts"].as_array()? {
        if drafts
            .insert(draft["draft"]["request_id"].as_str()?, draft)
            .is_some()
        {
            return None;
        }
    }
    let review = match input["action"].as_str()? {
        "licence-review" => Some(input["wire"].as_str()?),
        _ => None,
    };
    let timeline = match input["action"].as_str()? {
        "licence-history" => Some(input["draft_id"].as_str()?),
        _ => None,
    };
    let candidate = review.map(serde_json::from_str::<Value>).transpose().ok()?;
    let mut latest = HashMap::new();
    let mut actions = HashMap::new();
    let mut current = None;
    let handover = if input["action"] == "handover-state" {
        Some(input["draft_id"].as_str()?)
    } else {
        None
    };
    let mut result = Vec::new();
    let mut previous = None;
    let mut existing = None;
    let mut conflict = false;
    let rows = input["licences"].as_array()?;
    for (index, row) in rows.iter().enumerate() {
        let wire = row["request"].as_str()?;
        let request: Value = serde_json::from_str(wire).ok()?;
        let key = request["draft_request_id"].as_str()?;
        let draft = *drafts.get(key)?;
        let plan = licence(draft, wire, &request, latest.get(key), true)?;
        if actions
            .insert(request["action_id"].as_str()?.to_owned(), index)
            .is_some()
            || draft["installation_id"] != row["installation_id"]
            || row["tier"] != plan["tier"]
            || row["approval_sha256"] != plan["approval_sha256"]
            || row["licence_sha256"]
                != luminovia_backend::hex::encode_lower(&Sha256::digest(
                    row["envelope"].as_str()?.as_bytes(),
                ))
            || (!request["existing_licence_sha256"].is_null()
                && request["existing_licence_sha256"] != row["licence_sha256"])
        {
            return None;
        }
        let entry =
            json!({"request":request,"tier":row["tier"],"licence_sha256":row["licence_sha256"]});
        if let Some(next) = &candidate {
            if next["action_id"] == request["action_id"] {
                conflict = next != &request || review != Some(wire);
                existing = Some(index);
            } else if existing.is_none() && next["draft_request_id"] == request["draft_request_id"]
            {
                previous = Some((index, entry.clone(), plan));
            }
        } else if let Some(target) = timeline {
            if key == target {
                result.push(licence_summary::project(row, &request)?);
            }
        } else if handover == Some(key) {
            current = Some((index, plan));
        }
        latest.insert(key.to_owned(), entry);
    }
    if input["action"] == "licence-export" {
        return Some(json!({"index":actions.get(input["action_id"].as_str()?)}));
    }
    if let Some(target) = handover {
        let mut unique = HashSet::new();
        let mut confirmed = None;
        for (index, entry) in input["fulfilments"].as_array()?.iter().enumerate() {
            let receipt = &entry["receipt"];
            let wire = entry["wire"].as_str()?;
            let request: Value = serde_json::from_str(wire).ok()?;
            let id = request["draft_request_id"].as_str()?;
            let draft = drafts.get(id)?;
            let action = actions.get(request["licence_action_id"].as_str()?)?;
            let row = rows.get(*action)?;
            let original: Value = serde_json::from_str(row["request"].as_str()?).ok()?;
            let linked = json!({"request":original,"installation_id":row["installation_id"],
                "licence_sha256":row["licence_sha256"],"recorded_at":row["recorded_at"]});
            if !unique.insert(id.to_owned())
                || receipt["request"] != request
                || !fulfilment::valid(draft, receipt, &linked)
                || handoff(draft, wire, receipt)? != receipt["approval_sha256"]
            {
                return None;
            }
            if id == target {
                confirmed = Some(index);
            }
        }
        if !drafts.contains_key(target) {
            return Some(Value::Null);
        }
        return Some(json!({"confirmed_index":confirmed,
            "licence_index":current.as_ref().map(|(i,_)|i),
            "plan":current.as_ref().map(|(_,plan)|plan)}));
    }
    if conflict {
        return Some(json!({"conflict":true}));
    }
    if let Some(next) = candidate {
        let Some(draft) = drafts.get(next["draft_request_id"].as_str()?) else {
            return Some(json!({"missing_draft":true}));
        };
        let plan = licence(
            draft,
            review?,
            &next,
            previous.as_ref().map(|(_, entry, _)| entry),
            false,
        )?;
        let mut receipt = json!({"installation_id":draft["installation_id"],"tier":plan["tier"],"approval_sha256":plan["approval_sha256"]});
        if let Some(index) = existing {
            receipt = rows.get(index)?.clone();
            if receipt["approval_sha256"] != plan["approval_sha256"] {
                return None;
            }
        }
        let summary = licence_summary::project(&receipt, &next)?;
        return Some(json!({"conflict":false,"existing_index":existing,
            "previous_index":previous.as_ref().map(|(i,_,_)|i),
            "previous_plan":previous.as_ref().map(|(_,_,plan)|plan),
            "plan":plan,"summary":summary}));
    }
    if timeline.is_some_and(|id| !drafts.contains_key(id)) {
        return Some(Value::Null);
    }
    Some(Value::Array(result))
}
