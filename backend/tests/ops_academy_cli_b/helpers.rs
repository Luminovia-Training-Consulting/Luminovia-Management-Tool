//! Shared helpers for `ops_academy_cli_b` integration tests.

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn backend_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn build_rust_bin(kind: &str, name: &str) -> PathBuf {
    if kind == "--bin" {
        match name {
            "luminovia-ops" => return PathBuf::from(env!("CARGO_BIN_EXE_luminovia-ops")),
            "luminovia-academy" => return PathBuf::from(env!("CARGO_BIN_EXE_luminovia-academy")),
            "luminovia-maintenance" => {
                return PathBuf::from(env!("CARGO_BIN_EXE_luminovia-maintenance"));
            }
            _ => {}
        }
    }
    static BUILD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = BUILD_LOCK.lock().expect("build lock");
    let output = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "--offline",
            "--message-format=json",
            "--features",
            "finance-db,calendar-api",
            kind,
            name,
        ])
        .current_dir(backend_dir())
        .env("CARGO_PROFILE_DEV_DEBUG", "0")
        .env("CARGO_INCREMENTAL", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("cargo build must run");
    assert!(
        output.status.success(),
        "cargo build {kind} {name} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("utf8 cargo output");
    for line in stdout.lines() {
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if val["reason"].as_str() == Some("compiler-artifact")
            && val["target"]["name"].as_str() == Some(name)
            && let Some(exe) = val["executable"].as_str()
        {
            return PathBuf::from(exe);
        }
    }
    panic!("missing executable artifact for {name}");
}

pub fn run_bin(
    bin: &Path,
    args: &[&str],
    stdin_bytes: &[u8],
    env: &[(&str, &str)],
) -> (i32, String, String) {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("spawn binary");
    if let Some(mut pipe) = child.stdin.take() {
        pipe.write_all(stdin_bytes).expect("write stdin");
    }
    let out = child.wait_with_output().expect("wait binary");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

pub fn parse_env_text(raw: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let unquoted = if v.len() >= 2
                && ((v.starts_with('"') && v.ends_with('"'))
                    || (v.starts_with('\'') && v.ends_with('\'')))
            {
                &v[1..v.len() - 1]
            } else {
                v
            };
            map.insert(k.to_owned(), unquoted.to_owned());
        }
    }
    map
}

pub fn academy_doc(base: &str, edition: &str, installation_id: &str) -> Value {
    let mut doc = crate::qa::contracts::ContractValidator::academy()
        .document()
        .clone();
    doc["info"]["title"] = json!("Fictional Academy API");
    doc["servers"] = json!([{ "url": base }]);
    doc["x-portal-installation"] = json!({
        "installation_id": installation_id,
        "edition": edition,
        "customer_ready": false,
    });
    doc
}
