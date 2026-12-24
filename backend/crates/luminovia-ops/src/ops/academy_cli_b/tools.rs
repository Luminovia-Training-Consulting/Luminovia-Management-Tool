//! Ports of `academy-operator-bin.mjs`, `native-maintenance.mjs`,
//! `extract-git-archive.mjs`, `academy-registry-operator.mjs`,
//! `academy-mail-profile.mjs`, and `academy-target.mjs`.

pub use super::mail_target::{
    is_lower_commit, run_academy_mail_profile_cli, run_academy_target_cli,
    validate_expected_binding,
};
use super::{
    CliError, read_bounded_stdin, repo_root, require_academy_operator, run_clean_cmd,
    same_canonical_path,
};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::time::Duration;
use tokio::process::Command;

const MAX_REGISTRY_BYTES: usize = 8 * 1024 * 1024;

fn cargo_build_env() -> Vec<(String, String)> {
    let mut env = vec![
        ("CARGO_PROFILE_DEV_DEBUG".to_owned(), "0".to_owned()),
        ("CARGO_INCREMENTAL".to_owned(), "0".to_owned()),
        (
            "CARGO_BUILD_JOBS".to_owned(),
            std::env::var("CARGO_BUILD_JOBS").unwrap_or_else(|_| "3".to_owned()),
        ),
    ];
    for key in [
        "PATH",
        "HOME",
        "CARGO_HOME",
        "CARGO_TARGET_DIR",
        "RUSTUP_HOME",
        "RUSTUP_TOOLCHAIN",
        "TMPDIR",
        "USERPROFILE",
        "SystemRoot",
        "TEMP",
        "TMP",
    ] {
        if let Ok(val) = std::env::var(key) {
            env.push((key.to_owned(), val));
        }
    }
    env
}

/// Build an offline Rust binary or example from `backend/` using the locked crate.
pub async fn build_offline_rust_tool(kind: &str, name: &str) -> Result<PathBuf, CliError> {
    if !matches!(kind, "--bin" | "--example")
        || name.len() < 2
        || !name.as_bytes()[0].is_ascii_lowercase()
        || !name
            .bytes()
            .skip(1)
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
    {
        return Err(CliError::new("academy_native_operator_required"));
    }
    let backend = repo_root()?.join("backend");
    let env_owned = cargo_build_env();
    let env_refs: Vec<(&str, &str)> = env_owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let (status, stdout, _stderr) = run_clean_cmd(
        Path::new("cargo"),
        &[
            "build",
            "--locked",
            "--offline",
            "--message-format=json",
            "--features",
            "finance-db",
            kind,
            name,
        ],
        Some(&backend),
        &env_refs,
        None,
        300_000,
    )
    .await
    .map_err(|_| CliError::new("academy_native_operator_required"))?;
    if status != 0 {
        return Err(CliError::new("academy_native_operator_required"));
    }
    let text =
        String::from_utf8(stdout).map_err(|_| CliError::new("academy_native_operator_required"))?;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(row) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if row.get("reason").and_then(Value::as_str) == Some("compiler-artifact")
            && row
                .get("target")
                .and_then(|t| t.get("name"))
                .and_then(Value::as_str)
                == Some(name)
            && let Some(exe) = row.get("executable").and_then(Value::as_str)
        {
            let path = PathBuf::from(exe);
            require_academy_operator(&path)?;
            return Ok(path);
        }
    }
    Err(CliError::new("academy_native_operator_required"))
}

/// Resolve the trusted `luminovia-academy` operator executable.
pub async fn resolve_academy_operator() -> Result<PathBuf, CliError> {
    let configured = std::env::var("PORTAL_ACADEMY_OPERATOR_BIN").ok();
    let mode = std::env::var("PORTAL_RUST_STORAGE_ONLY").unwrap_or_else(|_| "0".to_owned());
    if mode != "0" && mode != "1" {
        return Err(CliError::new("academy_native_operator_required"));
    }
    if configured.is_some() || mode == "1" {
        let path = PathBuf::from(configured.unwrap_or_default());
        require_academy_operator(&path)?;
        return Ok(path);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        #[cfg(windows)]
        let candidate = dir.join("luminovia-academy.exe");
        #[cfg(not(windows))]
        let candidate = dir.join("luminovia-academy");
        if candidate.is_file() && require_academy_operator(&candidate).is_ok() {
            return Ok(candidate);
        }
    }
    build_offline_rust_tool("--bin", "luminovia-academy").await
}

/// Resolve the `luminovia-maintenance` binary path.
pub async fn resolve_maintenance_binary() -> Result<PathBuf, CliError> {
    if let Ok(configured) = std::env::var("LUMINOVIA_MAINTENANCE_BINARY") {
        let path = PathBuf::from(&configured);
        if !path.is_absolute() || !same_canonical_path(&path) {
            return Err(CliError::new("invalid maintenance binary path"));
        }
        return Ok(path);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        #[cfg(windows)]
        let candidate = dir.join("luminovia-maintenance.exe");
        #[cfg(not(windows))]
        let candidate = dir.join("luminovia-maintenance");
        if candidate.is_file() && same_canonical_path(&candidate) {
            return Ok(candidate);
        }
    }
    build_offline_rust_tool("--bin", "luminovia-maintenance")
        .await
        .map_err(|_| CliError::new("academy_migration_planner_required"))
}

/// Run an explicit read-only `luminovia-maintenance` planner subcommand with clean env.
pub async fn academy_plan(command: &str, facts: &Value) -> Result<Value, CliError> {
    if !matches!(
        command,
        "--describe-academy-runtime"
            | "--plan-academy-staging"
            | "--academy-capacity"
            | "--academy-host"
            | "--academy-target"
            | "--academy-rate"
            | "--academy-exchange"
            | "--academy-ingress"
    ) {
        return Err(CliError::new("academy_plan_invalid"));
    }
    let limit = match command {
        "--academy-ingress" | "--academy-host" => 2 * 1024 * 1024,
        "--academy-rate" => 32_768,
        _ => 16_384,
    };
    let input = serde_json::to_string(facts).map_err(|_| CliError::new("academy_plan_invalid"))?;
    if input.is_empty() || input.len() > limit {
        return Err(CliError::new("academy_plan_invalid"));
    }
    let binary = resolve_maintenance_binary()
        .await
        .map_err(|e| CliError::new(e.code))?;
    let (status, stdout, stderr) = run_clean_cmd(
        &binary,
        &[command],
        None,
        &[],
        Some(input.as_bytes()),
        60_000,
    )
    .await
    .map_err(|_| CliError::new("academy_plan_invalid"))?;
    if status != 0 {
        let err_str = String::from_utf8_lossy(&stderr);
        let reason = err_str.trim().lines().next_back().unwrap_or("");
        if is_academy_plan_reason(reason) {
            return Err(CliError::new(reason));
        }
        return Err(CliError::new("academy_plan_invalid"));
    }
    serde_json::from_slice(&stdout).map_err(|_| CliError::new("academy_plan_invalid"))
}

/// Invoke `luminovia-maintenance` directly (inheriting clean/host environment as needed).
pub async fn invoke_maintenance(args: &[&str]) -> Result<(i32, Vec<u8>, Vec<u8>), CliError> {
    let binary = resolve_maintenance_binary().await?;
    let env_owned: Vec<(String, String)> = std::env::vars().collect();
    let env_refs: Vec<(&str, &str)> = env_owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    run_clean_cmd(&binary, args, None, &env_refs, None, 120_000).await
}

fn is_academy_plan_reason(reason: &str) -> bool {
    let Some(rest) = reason.strip_prefix("academy_") else {
        return false;
    };
    let Some((prefix, suffix)) = rest.split_once('_') else {
        return false;
    };
    matches!(
        prefix,
        "runtime" | "staging" | "install" | "database" | "ingress"
    ) && !suffix.is_empty()
        && suffix.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}

/// Extract a verified Git revision into an owned directory via streaming `git archive | tar`.
pub async fn extract_git_archive(
    repository: &Path,
    revision: &str,
    destination: &Path,
) -> Result<(), CliError> {
    if revision.is_empty()
        || revision.starts_with('-')
        || revision.bytes().any(|b| b.is_ascii_control() || b == b' ')
    {
        return Err(CliError::new(
            "Could not archive the selected Git revision.",
        ));
    }
    let mut archive = Command::new("git")
        .args(["archive", "--format=tar", revision])
        .current_dir(repository)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| CliError::new("Could not archive the selected Git revision."))?;
    #[cfg(unix)]
    let tar_flags = "-ixf";
    #[cfg(not(unix))]
    let tar_flags = "-xf";
    let mut extract = Command::new("tar")
        .arg(tar_flags)
        .arg("-")
        .arg("-C")
        .arg(destination)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| CliError::new("Could not extract the selected Git revision."))?;

    let mut archive_out = archive
        .stdout
        .take()
        .ok_or_else(|| CliError::new("Could not archive the selected Git revision."))?;
    let mut extract_in = extract
        .stdin
        .take()
        .ok_or_else(|| CliError::new("Could not extract the selected Git revision."))?;

    let work = async {
        let copy_fut = async {
            let res = tokio::io::copy(&mut archive_out, &mut extract_in).await;
            drop(extract_in);
            drop(archive_out);
            res.map_err(|_| CliError::new("Could not extract the selected Git revision."))
        };
        let archive_fut = async {
            let st = archive
                .wait()
                .await
                .map_err(|_| CliError::new("Could not archive the selected Git revision."))?;
            if !st.success() {
                return Err(CliError::new(
                    "Could not archive the selected Git revision.",
                ));
            }
            Ok(())
        };
        let extract_fut = async {
            let st = extract
                .wait()
                .await
                .map_err(|_| CliError::new("Could not extract the selected Git revision."))?;
            if !st.success() {
                return Err(CliError::new(
                    "Could not extract the selected Git revision.",
                ));
            }
            Ok(())
        };
        tokio::try_join!(copy_fut, archive_fut, extract_fut)?;
        Ok::<(), CliError>(())
    };

    match tokio::time::timeout(Duration::from_secs(30), work).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(err)) => {
            let _ = archive.kill().await;
            let _ = extract.kill().await;
            Err(err)
        }
        Err(_) => {
            let _ = archive.kill().await;
            let _ = extract.kill().await;
            Err(CliError::new(
                "Could not extract the selected Git revision.",
            ))
        }
    }
}

/// Forward a bounded private registry decision to `luminovia-academy --registry-plan`.
pub async fn decide_registry(
    action: &str,
    fields: &Map<String, Value>,
    licence_key: Option<&str>,
) -> Result<Value, CliError> {
    let invalid = || {
        CliError::new(
            "Academy registry decision rejected. Check the approved terms, receipt chain and operator version.",
        )
    };
    let binary = resolve_academy_operator().await.map_err(|_| invalid())?;
    let mut payload = Map::with_capacity(fields.len() + 1);
    payload.insert("action".to_owned(), Value::String(action.to_owned()));
    for (k, v) in fields {
        payload.insert(k.clone(), v.clone());
    }
    let input = serde_json::to_vec(&Value::Object(payload)).map_err(|_| invalid())?;
    if input.len() > MAX_REGISTRY_BYTES {
        return Err(invalid());
    }
    let env: Vec<(&str, &str)> = licence_key
        .map(|k| vec![("PORTAL_ACADEMY_VERIFY_KEY", k)])
        .unwrap_or_default();
    let (status, stdout, _stderr) = run_clean_cmd(
        &binary,
        &["--registry-plan"],
        None,
        &env,
        Some(&input),
        15_000,
    )
    .await
    .map_err(|_| invalid())?;
    if status != 0 {
        return Err(invalid());
    }
    serde_json::from_slice(&stdout).map_err(|_| invalid())
}

// ---------------------------------------------------------------------------
// CLI entrypoints for luminovia-ops
// ---------------------------------------------------------------------------

pub async fn run_academy_operator_bin(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --academy-operator-bin");
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprintln!("academy_native_operator_required");
        return ExitCode::FAILURE;
    }
    match resolve_academy_operator().await {
        Ok(path) => {
            println!("{}", path.display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

pub async fn run_academy_rust_tool(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --academy-rust-tool <--bin|--example> <name>");
        return ExitCode::SUCCESS;
    }
    let [kind, name] = args else {
        eprintln!("academy_native_operator_required");
        return ExitCode::FAILURE;
    };
    match build_offline_rust_tool(kind, name).await {
        Ok(path) => {
            println!("{}", path.display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

pub async fn run_academy_maintenance_bin(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --academy-maintenance-bin");
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprintln!("academy_migration_planner_required");
        return ExitCode::FAILURE;
    }
    match resolve_maintenance_binary().await {
        Ok(path) => {
            println!("{}", path.display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

pub async fn run_academy_plan_cli(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --academy-plan <command>");
        return ExitCode::SUCCESS;
    }
    let [command] = args else {
        eprintln!("academy_plan_invalid");
        return ExitCode::FAILURE;
    };
    let result: Result<Value, CliError> = async {
        let bytes = read_bounded_stdin(2 * 1024 * 1024)?;
        let facts: Value =
            serde_json::from_slice(&bytes).map_err(|_| CliError::new("academy_plan_invalid"))?;
        academy_plan(command, &facts).await
    }
    .await;
    match result {
        Ok(val) => {
            println!("{val}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

pub async fn run_extract_git_archive(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --extract-git-archive <repository> <revision> <destination>"
        );
        return ExitCode::SUCCESS;
    }
    let [repo, revision, dest] = args else {
        eprintln!(
            "Usage: luminovia-ops --extract-git-archive <repository> <revision> <destination>"
        );
        return ExitCode::FAILURE;
    };
    match extract_git_archive(Path::new(repo), revision, Path::new(dest)).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

pub async fn run_academy_registry_decide(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --academy-registry-decide <action>");
        return ExitCode::SUCCESS;
    }
    let [action] = args else {
        eprintln!("Academy registry decision rejected.");
        return ExitCode::FAILURE;
    };
    let result: Result<Value, CliError> = async {
        let bytes = read_bounded_stdin(MAX_REGISTRY_BYTES)?;
        let mut req: Map<String, Value> = serde_json::from_slice(&bytes)
            .map_err(|_| CliError::new("Academy registry decision rejected."))?;
        let key = req
            .remove("licence_key")
            .and_then(|v| v.as_str().map(str::to_owned));
        let fields = match req.remove("fields") {
            Some(Value::Object(map)) => map,
            None => req,
            _ => return Err(CliError::new("Academy registry decision rejected.")),
        };
        decide_registry(action, &fields, key.as_deref()).await
    }
    .await;
    match result {
        Ok(val) => {
            println!("{val}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
