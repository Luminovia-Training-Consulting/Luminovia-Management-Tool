use serde_json::{Value, json};

pub(super) fn evaluate(input: &Value) -> Option<Value> {
    // A retired monitor may still send false. No caller can opt out of
    // verifying the operator's quota states or supply historical SQL facts.
    if input.get("legacy_facts").is_some_and(|flag| flag != false) {
        return None;
    }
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
        let native = c.get("native_inventory")?.as_object()?;
        let ledger_state = native.get("ledger")?;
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
        // A null native ledger means the installed sources must match
        // the release-specific inventory. Native quota evidence remains mandatory.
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
                if (s == "verified"
                    && complete
                    && c["migration_ledger"]["sha256"]
                        .as_str()
                        .is_some_and(luminovia_backend::upload_policy::canonical_sha256))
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
            if native.get(field)?.as_str()? != state {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn release() -> Value {
        let expected = json!({
            "installation_id": "9b225490-5319-4b8c-b551-e5ce93a2fafe",
            "edition": "customer-managed",
            "release_commit": "a".repeat(40)
        });
        let ledger = json!({"count":785, "last_version":"20261214120000", "sha256":"b".repeat(64)});
        let mut current = expected.clone();
        current["licence_status"] = json!("active");
        current["course_access_status"] = json!("active");
        current["migration_ledger"] = ledger.clone();
        current["native_inventory"] =
            json!({"ledger":null,"seats":"available","storage":"at_capacity"});
        current["quota_usage"] = json!({"occupied_seats":2,"used_storage_bytes":5000});
        json!({
            "expected": expected, "expected_ledger": ledger,
            "licence_status":"active", "current":current,
            "limits":{"seat_count":3,"storage_bytes":5000,"api_requests_per_minute":60}
        })
    }

    #[test]
    fn release_specific_report_checks_exact_ledger_and_native_limits() {
        let mut input = release();
        let report = evaluate(&input).unwrap();
        assert_eq!(report["database"]["state"], "verified");
        assert_eq!(report["quotas"]["seats"]["state"], "available");
        assert_eq!(report["quotas"]["storage"]["state"], "at_capacity");
        assert!(
            report["database"]["migration_ledger"]
                .get("sha256")
                .is_none()
        );
        input["expected_ledger"]["sha256"] = json!("c".repeat(64));
        assert_eq!(
            evaluate(&input).unwrap()["database"]["state"],
            "ledger_mismatch"
        );
        input.as_object_mut().unwrap().remove("expected_ledger");
        assert!(evaluate(&input).is_none());
        input["current"]["native_inventory"]["ledger"] = json!("verified");
        assert_eq!(evaluate(&input).unwrap()["database"]["state"], "verified");
        input["current"]["migration_ledger"]["sha256"] = Value::Null;
        assert!(evaluate(&input).is_none());
    }

    #[test]
    fn missing_native_facts_and_legacy_opt_out_are_rejected() {
        for field in ["ledger", "seats", "storage"] {
            let mut input = release();
            input["current"]["native_inventory"]
                .as_object_mut()
                .unwrap()
                .remove(field);
            assert!(evaluate(&input).is_none());
        }
        let mut input = release();
        input["legacy_facts"] = json!(true);
        assert!(evaluate(&input).is_none());
        input["current"]
            .as_object_mut()
            .unwrap()
            .remove("native_inventory");
        assert!(evaluate(&input).is_none());
        input.as_object_mut().unwrap().remove("legacy_facts");
        assert!(evaluate(&input).is_none());
        input["current"] = Value::Null;
        assert_eq!(
            evaluate(&input).unwrap()["database"]["state"],
            "unavailable"
        );
    }

    #[test]
    fn both_ledger_modes_reject_tampered_quota_states_and_counts() {
        for ledger in [Value::Null, json!("verified")] {
            let mut input = release();
            input["current"]["native_inventory"]["ledger"] = ledger;
            for (path, bad) in [
                ("/current/native_inventory/seats", json!("over_capacity")),
                ("/current/native_inventory/storage", json!("available")),
                ("/current/quota_usage/occupied_seats", json!(3)),
                ("/current/quota_usage/used_storage_bytes", json!(4999)),
                ("/limits/seat_count", json!(1)),
                ("/limits/storage_bytes", json!(5001)),
            ] {
                let mut changed = input.clone();
                *changed.pointer_mut(path).unwrap() = bad;
                assert!(evaluate(&changed).is_none(), "{path}");
            }
        }
    }
}
