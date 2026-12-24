use super::{Result, commit};
use jiff::Timestamp;
use serde_json::{Value, json};

const CRITICAL: &[&str] = &[
    "operator_recovery_required",
    "waiting_for_migration_review",
    "update_failed",
];

fn str_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}
fn timestamp(value: &Value) -> Option<Timestamp> {
    value.as_str()?.parse().ok()
}
fn iso(value: Timestamp) -> String {
    value.to_string()
}

fn release_state(installed: &Value, candidate: &Value, updater: &Value) -> &'static str {
    if updater
        .get("manualRecoveryRequired")
        .and_then(Value::as_bool)
        == Some(true)
    {
        return "operator_recovery_required";
    }
    if str_at(installed, "failureCode") == Some("installation_release_mismatch") {
        return "installed_release_drift";
    }
    let status = str_at(candidate, "status");
    if status == Some("failed_release_suppressed") {
        if str_at(candidate, "commit").is_some()
            && str_at(candidate, "commit") == str_at(updater, "failedCommit")
            && str_at(updater, "failureCode") == Some("migration_requires_operator_review")
        {
            return "waiting_for_migration_review";
        }
        return "update_failed";
    }
    let installed_commit = str_at(installed, "commit");
    if str_at(installed, "status") != Some("installed") || installed_commit.is_none() {
        return "installation_unverified";
    }
    if str_at(candidate, "commit").is_none() {
        return "release_check_unavailable";
    }
    if status == Some("current") && str_at(candidate, "commit") != installed_commit {
        return "installation_unverified";
    }
    match status {
        Some("current") => "current",
        Some("candidate") => "waiting_for_install",
        Some("waiting_for_main_release") => "waiting_for_release",
        _ => "release_check_unavailable",
    }
}

pub(super) fn observe(
    previous: &Value,
    journal: &Value,
    installed: &Value,
    candidate: &Value,
    checks: Value,
    fenced: bool,
    now: Timestamp,
) -> Result<Value> {
    let installed_commit = if str_at(installed, "status") == Some("installed") {
        commit(installed.get("commit").and_then(Value::as_str))
    } else {
        None
    };
    let mut release = release_state(installed, candidate, journal);
    let checks = if fenced {
        json!({"frontend":"not_checked","auth":"not_checked","rest":"not_checked"})
    } else {
        checks
    };
    if fenced && release != "operator_recovery_required" {
        release = "maintenance";
    }
    if !fenced && str_at(&checks, "frontend") == Some("drift") {
        release = "installed_release_drift";
    }
    let mut kind: Option<&str> = match release {
        "waiting_for_install" | "waiting_for_release" => Some("deployment_behind"),
        "operator_recovery_required"
        | "update_failed"
        | "installed_release_drift"
        | "installation_unverified"
        | "release_check_unavailable"
        | "waiting_for_migration_review" => Some(release),
        _ => None,
    };
    if !fenced && str_at(&checks, "frontend") == Some("unreachable") {
        kind = Some("frontend_unreachable");
    } else if !fenced && str_at(&checks, "auth") == Some("unreachable") {
        kind = Some("auth_unreachable");
    } else if !fenced && str_at(&checks, "rest") == Some("unreachable") {
        kind = Some("rest_unreachable");
    } else if !fenced
        && ["frontend", "auth", "rest"]
            .iter()
            .any(|key| str_at(&checks, key) == Some("unverified"))
        && kind.is_none()
    {
        kind = Some("health_unverified");
    }
    let desired = commit(candidate.get("commit").and_then(Value::as_str));
    let target = if matches!(kind, Some("waiting_for_migration_review" | "update_failed")) {
        desired
    } else {
        None
    };
    let key = format!(
        "{}:{}:{}",
        kind.unwrap_or("-"),
        target.unwrap_or("-"),
        installed_commit.unwrap_or("-")
    );
    let incident = if let Some(kind) = kind {
        let old = previous
            .get("incident")
            .filter(|v| v.is_object())
            .filter(|v| str_at(v, "key") == Some(key.as_str()));
        if let Some(old) = old {
            let count = old
                .get("count")
                .and_then(Value::as_u64)
                .ok_or("monitor_state_invalid")?;
            if str_at(old, "kind") != Some(kind)
                || timestamp(&old["firstSeen"]).is_none()
                || !matches!(
                    old.get("notification"),
                    Some(Value::Null | Value::String(_))
                )
            {
                return Err("monitor_state_invalid");
            }
            let mut retained = old.clone();
            retained["count"] = json!(count.saturating_add(1).min(1000));
            Some(retained)
        } else {
            Some(json!({"key":key,"kind":kind,"firstSeen":iso(now),"count":1,"notification":null}))
        }
    } else {
        None
    };
    let last = journal.get("lastSuccessAt").and_then(timestamp).map(iso);
    let recoveries = previous
        .get("lastRecovery")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let Some(recovery_map) = recoveries.as_object() else {
        return Err("monitor_state_invalid");
    };
    if recovery_map
        .iter()
        .any(|(service, attempt)| service != "api-gw" || !attempt.is_object())
    {
        return Err("monitor_state_invalid");
    }
    Ok(json!({
        "checkedAt":iso(now),"status":release,"installedCommit":installed_commit,
        "desiredCommit":desired,"lastFailedCommit":commit(journal.get("failedCommit").and_then(Value::as_str)),
        "lastSuccessfulInstallAt":last,"health":checks,"incident":incident,"lastRecovery":recoveries
    }))
}

pub(super) fn alert(state: &Value, now: Timestamp) -> Result<bool> {
    let Some(incident) = state.get("incident").filter(|v| !v.is_null()) else {
        return Ok(false);
    };
    let kind = str_at(incident, "kind").ok_or("monitor_state_invalid")?;
    if kind == "deployment_behind" {
        let first = timestamp(incident.get("firstSeen").ok_or("monitor_state_invalid")?)
            .ok_or("monitor_state_invalid")?;
        return Ok(now.as_nanosecond() - first.as_nanosecond() >= 2 * 60 * 60 * 1_000_000_000);
    }
    if CRITICAL.contains(&kind) {
        return Ok(true);
    }
    let count = incident
        .get("count")
        .and_then(Value::as_u64)
        .ok_or("monitor_state_invalid")?;
    Ok(count >= 3)
}
