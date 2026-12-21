//! Manages the isolated test run's owned built-PWA preview on 127.0.0.1:4273.
//!
//! Ported from `scripts/runtime-test-preview.mjs`.

use super::local_ops::{clean_environment, private_directory, private_write, read_env_file};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

const PREVIEW_PORT: u16 = 4273;
const READY_URL: &str = "http://127.0.0.1:4273/login";

#[derive(Debug, Clone, Deserialize, Serialize)]
struct PreviewPidRecord {
    pid: u32,
    started: String,
}

fn vite_bin(root: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        root.join("frontend/node_modules/.bin/vite.cmd")
    }
    #[cfg(not(windows))]
    {
        root.join("frontend/node_modules/.bin/vite")
    }
}

#[cfg(target_os = "linux")]
fn proc_start_time(pid: u32) -> Option<String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after_comm = stat.rsplit(") ").next()?;
    after_comm.split(' ').nth(19).map(str::to_owned)
}

#[cfg(not(target_os = "linux"))]
fn proc_start_time(_pid: u32) -> Option<String> {
    Some("0".to_owned())
}

async fn wait_for_preview_http(url: &str, timeout: Duration) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|e| format!("failed to create HTTP client: {e}"))?;
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(resp) = client.get(url).send().await
            && resp.status().as_u16() == 200
            && Instant::now() < deadline
        {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err(format!("Local service did not become ready at {url}."))
}

pub async fn start_test_preview(root: &Path) -> Result<(), String> {
    if std::env::var("PORTAL_TEST_MODE").ok().as_deref() != Some("1") {
        return Err("This preview helper is only for isolated tests.".to_owned());
    }
    let runtime_dir = root.join(".local");
    private_directory(&runtime_dir)?;

    let probe = TcpListener::bind((Ipv4Addr::LOCALHOST, PREVIEW_PORT)).map_err(|_| {
        "Isolated preview port 4273 is occupied; unrelated processes are preserved.".to_owned()
    })?;
    drop(probe);

    let log_path = runtime_dir.join("test-preview.log");
    #[cfg(unix)]
    let log_file = {
        use std::os::unix::fs::OpenOptionsExt;
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&log_path)
            .map_err(|e| format!("failed to open {}: {e}", log_path.display()))?
    };
    #[cfg(not(unix))]
    let log_file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&log_path)
        .map_err(|e| format!("failed to open {}: {e}", log_path.display()))?;
    let log_err = log_file
        .try_clone()
        .map_err(|e| format!("failed to clone preview log handle: {e}"))?;

    let mut env_map: std::collections::BTreeMap<String, String> =
        clean_environment().into_iter().collect();
    for (k, v) in read_env_file(&root.join(".env.local")) {
        env_map.insert(k, v);
    }
    if !env_map.contains_key("NUXT_PUBLIC_SUPABASE_URL")
        && let Some(url) = env_map.get("VITE_SUPABASE_URL").cloned()
    {
        env_map.insert("NUXT_PUBLIC_SUPABASE_URL".to_owned(), url);
    }
    if !env_map.contains_key("NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY")
        && let Some(key) = env_map.get("VITE_SUPABASE_PUBLISHABLE_KEY").cloned()
    {
        env_map.insert("NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".to_owned(), key);
    }
    env_map.insert("PORTAL_TEST_MODE".to_owned(), "1".to_owned());

    let vite = vite_bin(root);
    let mut cmd = Command::new(&vite);
    cmd.args([
        "preview",
        "--outDir",
        ".output/public",
        "--host",
        "127.0.0.1",
        "--port",
        "4273",
        "--strictPort",
    ])
    .current_dir(root.join("frontend"))
    .env_clear()
    .envs(env_map)
    .stdin(Stdio::null())
    .stdout(Stdio::from(log_file))
    .stderr(Stdio::from(log_err));

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    let child = cmd
        .spawn()
        .map_err(|e| format!("failed to launch vite preview: {e}"))?;
    let pid = child.id();
    let started = proc_start_time(pid).unwrap_or_default();
    let pid_file = runtime_dir.join("test-preview.pid");
    let json_record = serde_json::to_string(&PreviewPidRecord { pid, started })
        .map_err(|e| format!("failed to serialize preview pid record: {e}"))?;
    private_write(&pid_file, &json_record)?;
    drop(child);

    wait_for_preview_http(READY_URL, Duration::from_secs(45)).await
}

pub fn stop_test_preview(root: &Path) -> Result<(), String> {
    if std::env::var("PORTAL_TEST_MODE").ok().as_deref() != Some("1") {
        return Err("This preview helper is only for isolated tests.".to_owned());
    }
    let pid_file = root.join(".local/test-preview.pid");
    let Ok(raw) = fs::read_to_string(&pid_file) else {
        return Ok(());
    };
    let Ok(record) = serde_json::from_str::<PreviewPidRecord>(&raw) else {
        return Ok(());
    };
    #[cfg(target_os = "linux")]
    {
        let Ok(cmdline_bytes) = fs::read(format!("/proc/{}/cmdline", record.pid)) else {
            return Ok(());
        };
        let cmdline = String::from_utf8_lossy(&cmdline_bytes);
        let actual_start = proc_start_time(record.pid).unwrap_or_default();
        let vite_str = root
            .join("frontend/node_modules/.bin/vite")
            .to_string_lossy()
            .into_owned();
        if actual_start == record.started
            && (cmdline.contains(&vite_str) || cmdline.contains("vite"))
            && cmdline.contains("4273")
            && let Ok(pid_i32) = i32::try_from(record.pid)
            && let Some(pid) = rustix::process::Pid::from_raw(pid_i32)
        {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = record;
    }
    Ok(())
}

/// CLI entrypoint for `--runtime-test-preview`.
pub async fn run_runtime_test_preview(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --runtime-test-preview <start|stop>");
        return ExitCode::SUCCESS;
    }
    let [action] = args else {
        eprintln!("Usage: luminovia-ops --runtime-test-preview <start|stop>");
        return ExitCode::FAILURE;
    };
    let Ok(root) = std::env::current_dir() else {
        eprintln!("failed to determine current working directory");
        return ExitCode::FAILURE;
    };
    let result = match action.as_str() {
        "start" => start_test_preview(&root).await,
        _ => stop_test_preview(&root),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn refuses_without_test_mode() {
        if std::env::var("PORTAL_TEST_MODE").ok().as_deref() == Some("1") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let err = start_test_preview(dir.path()).await.unwrap_err();
        assert!(err.contains("isolated tests"));
        let err = stop_test_preview(dir.path()).unwrap_err();
        assert!(err.contains("isolated tests"));
    }
}
