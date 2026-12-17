//! Fixed-host read-only release evidence. No downloads or update mutations.
mod candidate;
mod commands;
mod decision;
mod files;
mod github;
mod health;
mod installed;
mod notify;
mod recovery;
pub(crate) mod unit;

use jiff::Timestamp;
use serde_json::{Value, json};
use std::{ffi::OsString, path::Path};
const PREFIX: &str = "cms-dev-";
const ROOT: &str = "/opt/luminovia-portal";
type Result<T> = std::result::Result<T, &'static str>;

fn commit(value: Option<&str>) -> Option<&str> {
    value.filter(|v| {
        v.len() == 40
            && v.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

async fn execute(args: &[OsString]) -> Result<Value> {
    let (status, recover) = match args {
        [mode] if mode == "--status" => (true, false),
        [mode] if mode == "--once" => (false, false),
        [mode, flag] if mode == "--once" && flag == "--recover-stateless" => (false, true),
        _ => return Err("invalid_monitor_arguments"),
    };
    let root = Path::new(ROOT);
    let directory = root.join("private/deployment-monitor");
    files::prepare(&directory, !status)?;
    let path = directory.join("status.json");
    if status {
        return files::read(&path, false);
    }
    let Some(_guard) = files::lock(&directory.join("monitor.lock"), true)? else {
        return Ok(json!({"status":"monitor_busy"}));
    };
    let previous = files::read(&path, true)?;
    let snapshot = installed::snapshot(root);
    let absent = json!({});
    let (journal, local) = match &snapshot {
        Ok((journal, local)) => (journal, local.clone()),
        Err("installation_update_running") => return Ok(json!({"status":"maintenance"})),
        Err(code) => (&absent, Err(*code)),
    };
    let fenced = recovery::fenced(root, journal);
    let installed = local.unwrap_or_else(|code| json!({"status":"unavailable","failureCode":code}));
    let (candidate, checks) = if fenced {
        (json!({}), Value::Null)
    } else {
        let sha = commit(installed["commit"].as_str());
        let (candidate, checks) =
            tokio::join!(candidate::candidate(journal), health::health(root, sha));
        // A deployment may have started while the external probes were in
        // flight. Preserve the previous incident rather than acting on mixed evidence.
        if recovery::fenced(root, journal) || installed::snapshot(root) != snapshot {
            return Ok(json!({"status":"maintenance"}));
        }
        (
            candidate.unwrap_or_else(|code| json!({"status":"unavailable","failureCode":code})),
            checks,
        )
    };
    let now = Timestamp::now();
    let mut state = decision::observe(
        &previous, journal, &installed, &candidate, checks, fenced, now,
    )?;
    if recover
        && state["incident"]["kind"] == "auth_unreachable"
        && state["incident"]["count"].as_u64().unwrap_or(0) >= 2
    {
        recovery::recover(root, &directory, &mut state, now).await?;
    }
    if decision::alert(&state, now)? && state["incident"]["notification"].is_null() {
        // A crash during SMTP must not cause another delivery attempt.
        state["incident"]["notification"] = json!("claimed");
        files::write(&directory, &state)?;
        let delivery = notify::notify(&directory, &state).await;
        state["incident"]["notification"] = json!(delivery);
        eprintln!(
            "{}",
            json!({"event":"deployment_alert","incident":state["incident"]["kind"],"delivery":delivery})
        );
    }
    files::write(&directory, &state)?;
    Ok(state)
}

pub(crate) async fn run(args: &[OsString]) -> Result<()> {
    print_result(execute(args).await)
}

pub(crate) async fn release_status(args: &[OsString]) -> Result<()> {
    let root = Path::new(ROOT);
    let result = match args {
        [mode] if mode == "--installed" => {
            installed::snapshot(root).and_then(|(_, release)| release)
        }
        [mode] if mode == "--check" => {
            let before = installed::snapshot(root);
            let result = match &before {
                Ok((journal, _)) => candidate::candidate(journal).await,
                Err("installation_not_initialized") => candidate::candidate(&json!({})).await,
                Err(code) => Err(*code),
            };
            if installed::snapshot(root) != before {
                Err("installation_update_running")
            } else {
                result
            }
        }
        _ => Err("invalid_release_status_arguments"),
    };
    print_result(result)
}

fn print_result(result: Result<Value>) -> Result<()> {
    match result {
        Ok(value) => {
            println!("{value}");
            Ok(())
        }
        Err(code) => {
            println!("{}", json!({"status":"failed","failureCode":code}));
            Err(code)
        }
    }
}
