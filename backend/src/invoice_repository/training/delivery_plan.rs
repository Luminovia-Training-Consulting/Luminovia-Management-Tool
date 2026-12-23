//! Structured defaults and per-session exceptions share one revision. Patch
//! only the named sessions, including when overrides are temporarily disabled.
mod dao;
use super::{
    BTreeMap, Deserialize, PgConnection, ReadError, Value,
    delivery_view::delivery,
    json, parse_uuid_bytes,
    readiness::delivery::{complete, effective, secure_url},
    venues,
};
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveTrainingDeliveryInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Edit {
    p_course_run_id: String,
    p_expected_revision: i32,
    p_payload: Plan,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_admin_override: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TrainingDeliveryPlan"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan {
    pub defaults: Value,
    pub overrides_enabled: bool,
    pub overrides: BTreeMap<String, Value>,
}
pub(in crate::invoice_repository) fn resolve(
    mut input: Value,
    prior: &Value,
    base: bool,
    locations: &[Value],
) -> Result<Value> {
    let obj = input.as_object_mut().ok_or(BAD)?;
    if (base || obj.contains_key("mode"))
        && !matches!(
            obj.get("mode").and_then(Value::as_str),
            Some("online" | "onsite" | "hybrid")
        )
    {
        return Err(BAD);
    }
    for (name, value) in obj.iter() {
        if !matches!(
            name.as_str(),
            "mode"
                | "venue_id"
                | "meeting_platform"
                | "meeting_url"
                | "meeting_id"
                | "meeting_access"
                | "teaching_instructions"
        ) {
            return Err(BAD);
        }
        if value.is_null() {
            continue;
        }
        let s = value.as_str().ok_or(BAD)?;
        if s.contains('\0') || s.chars().count() > 2000 {
            return Err(BAD);
        }
        match name.as_str() {
            "meeting_platform" if !matches!(s, "teams" | "zoom" | "meet" | "webex" | "other") => {
                return Err(BAD);
            }
            "meeting_url" if !s.is_empty() && !secure_url(s) => return Err(BAD),
            _ => {}
        }
    }
    if let Some(key) = obj.get("venue_id") {
        let snapshot = if key.is_null() || key == "" {
            Value::Null
        } else {
            let id = key.as_str().ok_or(BAD)?;
            parse_uuid_bytes(id).map_err(|_| BAD)?;
            if prior["venue_id"] == *key && prior["venue"].is_object() {
                prior["venue"].clone()
            } else {
                let location = locations
                    .iter()
                    .find(|row| {
                        row["archived_at"].is_null()
                            && row["id"]
                                .as_str()
                                .is_some_and(|s| s.eq_ignore_ascii_case(id))
                    })
                    .ok_or(BAD)?;
                location["details"].clone()
            }
        };
        obj.insert("venue".to_owned(), snapshot);
    }
    Ok(input)
}
pub(super) async fn save(db: &mut PgConnection, req: Edit) -> Result<Value> {
    apply_with_override(
        db,
        &req.p_course_run_id,
        req.p_expected_revision,
        req.p_payload,
        false,
        req.p_admin_override,
    )
    .await?;
    delivery(db, &req.p_course_run_id).await
}
pub(in crate::invoice_repository) async fn apply(
    db: &mut PgConnection,
    id: &str,
    expected: i32,
    plan: Plan,
    will_publish: bool,
) -> Result<()> {
    apply_with_override(db, id, expected, plan, will_publish, false).await
}
async fn apply_with_override(
    db: &mut PgConnection,
    id: &str,
    expected: i32,
    plan: Plan,
    will_publish: bool,
    admin_override: bool,
) -> Result<()> {
    parse_uuid_bytes(id).map_err(|_| BAD)?;
    if expected < 0 || plan.overrides.len() > 60 {
        return Err(BAD);
    }
    let (before, published, company) = super::delivery_view::for_plan(db, id).await?;
    let check = will_publish || published;
    if admin_override && before["can_admin_override"] != true {
        return Err(ReadError::Denied);
    }
    let can_edit = before["can_edit"] == true || admin_override;
    if !can_edit || before["revision"] != expected {
        return Err(ReadError::Conflict);
    }
    let needs_locations = plan
        .overrides
        .values()
        .chain([&plan.defaults])
        .any(|config| config["venue_id"].is_string());
    let locations = if needs_locations && let Some(org) = before["organisation_id"].as_str() {
        venues::locations(db, org).await?
    } else {
        Vec::new()
    };
    let defaults = resolve(plan.defaults, &before["defaults"], true, &locations)?;
    let mut pending = BTreeMap::new();
    for (key, value) in plan.overrides {
        parse_uuid_bytes(&key).map_err(|_| BAD)?;
        if pending.insert(key.to_ascii_lowercase(), value).is_some() {
            return Err(BAD);
        }
    }
    let mut changes = dao::Changes::default();
    for s in before["sessions"].as_array().ok_or(ReadError::Invalid)? {
        let key = s["id"].as_str().ok_or(ReadError::Invalid)?;
        let prior = &s["override"];
        let current = match pending.remove(key) {
            None => {
                if prior.is_null() {
                    None
                } else {
                    Some(prior.to_string())
                }
            }
            Some(v) if v.is_null() || v == json!({}) => {
                changes.resets.push(key);
                None
            }
            Some(v) => {
                let text = resolve(v, prior, false, &locations)?.to_string();
                if prior.is_null() {
                    changes.inserts.push((key, text.clone()));
                } else {
                    changes.updates.push((key, text.clone()));
                }
                Some(text)
            }
        };
        if check
            && !complete(&effective(
                &defaults,
                current.as_deref(),
                plan.overrides_enabled,
                company,
            )?)
        {
            return Err(BAD);
        }
    }
    if !pending.is_empty() {
        return Err(ReadError::Denied);
    }
    changes
        .save(
            db,
            id,
            expected,
            expected.checked_add(1).ok_or(BAD)?,
            defaults.to_string(),
            plan.overrides_enabled,
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_admin_override_defaults_false_and_accepts_true() {
        let default_edit: Edit = serde_json::from_value(json!({
            "p_course_run_id": "00000000-0000-0000-0000-000000000001",
            "p_expected_revision": 0,
            "p_payload": { "defaults": {}, "overrides_enabled": false, "overrides": {} }
        }))
        .unwrap();
        assert!(!default_edit.p_admin_override);
        let override_edit: Edit = serde_json::from_value(json!({
            "p_course_run_id": "00000000-0000-0000-0000-000000000001",
            "p_expected_revision": 0,
            "p_payload": { "defaults": {}, "overrides_enabled": false, "overrides": {} },
            "p_admin_override": true
        }))
        .unwrap();
        assert!(override_edit.p_admin_override);
    }
}
