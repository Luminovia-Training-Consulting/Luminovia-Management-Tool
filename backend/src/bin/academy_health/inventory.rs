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
            .is_some_and(|n| n > 0 && n <= 9_007_199_254_740_991)
            && ledger
                .and_then(|l| l.get("last_version").and_then(Value::as_str))
                .is_some_and(|s| s.len() == 14 && s.bytes().all(|b| b.is_ascii_digit()));
        // A release-specific inventory must supply the expected ledger.
        // Never reinterpret a malformed native receipt as historical facts.
        let legacy = input["legacy_facts"] == true;
        let ledger_state = if legacy {
            if c.get("native_inventory").is_some() {
                return None;
            }
            &Value::Null
        } else {
            c.get("native_inventory")?.get("ledger")?
        };
        let state = match ledger_state {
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
            let used = usage.get(key)?.as_i64()?;
            let limit = quotas[field]["limit"].as_i64()?;
            if !(0..=9_007_199_254_740_991).contains(&used) || limit <= 0 {
                return None;
            }
            let state = crate::academy_operator::quota_state(used, limit);
            if !legacy && c["native_inventory"][field] != state {
                return None;
            }
            quotas[field]["state"] = json!(state);
            quotas[field]["used"] = json!(used);
        }
        let access = c
            .get("course_access_status")
            .and_then(Value::as_str)
            .filter(|s| *s == "active" || *s == "grace");
        database = json!({"state":state,"migration_ledger":if complete {json!({"count":ledger?.get("count")?,"last_version":ledger?.get("last_version")?})} else {Value::Null},"course_access":access});
    }
    Some(json!({"database":database,"quotas":quotas}))
}
