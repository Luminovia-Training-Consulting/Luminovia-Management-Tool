use super::{ROOT, Result};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use std::{fs, path::Path};

const LOCK: &str = "/run/lock/luminovia-maintenance.lock";
const REBOOT_PENDING: &str = "/run/luminovia-reboot-pending";
const COOLDOWN: SignedDuration = SignedDuration::from_hours(6);

pub(super) fn fenced(root: &Path, journal: &Value) -> bool {
    [root.join("www/maintenance.enabled"), REBOOT_PENDING.into()].iter().any(|path|
        !matches!(fs::symlink_metadata(path),Err(e) if e.kind()==std::io::ErrorKind::NotFound))
        || journal.get("manualRecoveryRequired") == Some(&Value::Bool(true))
}

fn str_at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    let mut at = v;
    for key in path {
        at = at.get(*key)?;
    }
    at.as_str()
}

pub(super) async fn recover(
    root: &Path,
    directory: &Path,
    state: &mut Value,
    now: Timestamp,
) -> Result<()> {
    if root != Path::new(ROOT)
        || state.get("installedCommit").is_none_or(Value::is_null)
        || !matches!(
            state.get("status").and_then(Value::as_str),
            Some("current" | "waiting_for_install" | "waiting_for_release")
        )
        || !auth_gateway_unreachable(state.get("health").unwrap_or(&Value::Null))
    {
        return Ok(());
    }

    let incident = format!(
        "{}:{}",
        str_at(state, &["incident", "key"]).ok_or("monitor_state_invalid")?,
        str_at(state, &["incident", "firstSeen"]).ok_or("monitor_state_invalid")?
    );
    let previous = state.pointer("/lastRecovery/api-gw");
    if let Some(previous) = previous.filter(|v| !v.is_null()) {
        if previous.get("incident").and_then(Value::as_str) == Some(&incident) {
            return Ok(());
        }
        if let Some(at) = previous.get("at").and_then(Value::as_str) {
            let at = at
                .parse::<Timestamp>()
                .map_err(|_| "monitor_state_invalid")?;
            if now - at < COOLDOWN {
                return Ok(());
            }
        } else {
            return Err("monitor_state_invalid");
        }
    }

    let Some(_lock) = super::files::lock(Path::new(LOCK), false)? else {
        return Ok(());
    };
    let Ok((journal, Ok(current))) = super::installed::snapshot(root) else {
        return Ok(());
    };
    if fenced(root, &journal) {
        return Ok(());
    }
    if current.get("status").and_then(Value::as_str) != Some("installed")
        || current.get("commit") != state.get("installedCommit")
    {
        return Ok(());
    }
    let current_health =
        super::health::health(root, state.get("installedCommit").and_then(Value::as_str)).await;
    if !auth_gateway_unreachable(&current_health) {
        return Ok(());
    }
    let Some(target) = super::commands::unhealthy_gateway().await else {
        return Ok(());
    };

    // A reboot fence can appear while the updater or HTTPS checks run.
    let Ok((latest, Ok(release))) = super::installed::snapshot(root) else {
        return Ok(());
    };
    if fenced(root, &latest) || release != current || latest != journal {
        return Ok(());
    }
    state["lastRecovery"]["api-gw"] = json!({
        "at": now.to_string(), "incident": incident, "result": "requested"
    });
    super::files::write(directory, state)?;
    if !super::commands::restart(&target).await {
        state["lastRecovery"]["api-gw"]["result"] = json!("restart_failed");
        super::files::write(directory, state)?;
    }
    Ok(())
}

fn auth_gateway_unreachable(checks: &Value) -> bool {
    checks.get("frontend").and_then(Value::as_str) == Some("ok")
        && checks.get("auth").and_then(Value::as_str) == Some("unreachable")
}
