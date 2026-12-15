use serde_json::{Value, json};

pub(super) fn evaluate(input: &Value) -> Option<Value> {
    let limits = input.get("limits")?;
    let expected = input.get("expected")?;
    let current = input.get("current").filter(|v| !v.is_null());
    let mut quotas = json!({
        "seats": {"state":"unavailable","used":null,"limit":limits.get("seat_count")?.as_u64()?},
        "storage": {"state":"unavailable","used":null,"limit":limits.get("storage_bytes")?.as_u64()?},
        "api_requests_per_minute": limits.get("api_requests_per_minute")?
    });
    let mut database =
        json!({"state":"unavailable", "migration_ledger":null, "course_access":null});
    if input["target_mismatch"] == true {
        database["state"] = json!("target_mismatch");
    } else if let Some(c) = current {
        let license = c.get("licence_status")?.as_str()?;
        let license = if license == "scheduled" {
            "not-yet-valid"
        } else {
            license
        };
        if c.get("installation_id")? != expected.get("installation_id")?
            || c.get("edition")? != expected.get("edition")?
            || c.get("release_commit")? != expected.get("release_commit")?
            || license != input.get("licence_status")?.as_str()?
        {
            database["state"] = json!("target_mismatch");
            return Some(json!({"database":database,"quotas":quotas}));
        }
        let ledger = c.get("migration_ledger").filter(|v| !v.is_null());
        let complete = ledger
            .and_then(|l| l.get("count").and_then(Value::as_u64))
            .is_some_and(|n| n > 0)
            && ledger
                .and_then(|l| l.get("last_version").and_then(Value::as_str))
                .is_some_and(|s| s.len() == 14 && s.bytes().all(|b| b.is_ascii_digit()));
        let native = c.get("native_inventory")?.as_object()?;
        let state = match native.get("ledger")? {
            Value::Null => {
                let exp = input.get("expected_ledger")?;
                if !complete {
                    "missing_ledger"
                } else if ["count", "last_version", "sha256"]
                    .iter()
                    .all(|field| c["migration_ledger"][*field] == exp[*field])
                    && exp["sha256"]
                        .as_str()
                        .is_some_and(luminovia_backend::upload_policy::canonical_sha256)
                {
                    "verified"
                } else {
                    "ledger_mismatch"
                }
            }
            Value::String(s)
                if (s == "verified" && complete)
                    || matches!(s.as_str(), "missing_ledger" | "ledger_mismatch") =>
            {
                s.as_str()
            }
            _ => return None,
        };
        let usage = c.get("quota_usage")?;
        for (field, key) in [
            ("seats", "occupied_seats"),
            ("storage", "used_storage_bytes"),
        ] {
            let state = native.get(field)?.as_str()?;
            if !matches!(state, "available" | "at_capacity" | "over_capacity") {
                return None;
            }
            quotas[field]["state"] = json!(state);
            quotas[field]["used"] = json!(usage.get(key)?.as_u64()?);
        }
        let access = c
            .get("course_access_status")
            .and_then(Value::as_str)
            .filter(|s| *s == "active" || *s == "grace");
        database = json!({"state":state,"migration_ledger":if complete {json!({"count":ledger?.get("count")?,"last_version":ledger?.get("last_version")?})} else {Value::Null},"course_access":access});
    }
    Some(json!({"database":database,"quotas":quotas}))
}
