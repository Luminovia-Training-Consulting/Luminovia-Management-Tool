//! Fixed-host CMS observation. The installed controller remains the sole
//! authority for release eligibility. Never install a release from this path.
mod commands;
mod decision;
mod files;
mod health;
mod notify;
mod recovery;

use jiff::Timestamp;
use serde_json::{Value, json};
use std::{ffi::OsString, path::Path};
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
    let journal = files::read(&root.join("private/updates/state.json"), true)?;
    let fenced = recovery::fenced(root, &journal);
    let installed = commands::updater(root, "--installed").await?;
    let (candidate, checks) = if fenced {
        (json!({}), Value::Null)
    } else {
        let sha =
            commit(installed["commit"].as_str()).filter(|_| installed["status"] == "installed");
        let (candidate, checks) = tokio::join!(
            commands::updater(root, "--check"),
            health::health(root, sha)
        );
        (candidate?, checks)
    };
    let now = Timestamp::now();
    let mut state = decision::observe(
        &previous, &journal, &installed, &candidate, checks, fenced, now,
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
    match execute(args).await {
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
