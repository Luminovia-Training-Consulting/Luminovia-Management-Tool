//! Public HTTPS checks, `luminovia-ops` execution, and Rust integration test invocation.

use super::process::{ChildCommand, inspect_owned_container, run_child};
use crate::maintenance::daily_updates::runner::repo_root;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CandidateTestTarget {
    pub(crate) name: String,
    pub(crate) threads: usize,
    pub(crate) timeout_ms: u64,
}

pub(crate) fn build_candidate_child_env(
    base_env: &BTreeMap<String, String>,
    fixture_env: &BTreeMap<String, String>,
    scratch: &Path,
    project: &str,
) -> BTreeMap<String, String> {
    let mut out = base_env.clone();
    for (k, v) in fixture_env {
        out.insert(k.clone(), v.clone());
    }
    out.insert("PORTAL_TEST_MODE".to_owned(), "1".to_owned());
    out.insert(
        "PORTAL_TEST_ROOT".to_owned(),
        scratch.to_string_lossy().into_owned(),
    );
    out.insert("PORTAL_CANDIDATE_OWNER".to_owned(), project.to_owned());
    out.insert(
        "PORTAL_DB_CONTAINER".to_owned(),
        format!("supabase_db_{project}"),
    );
    out.insert(
        "SSL_CERT_FILE".to_owned(),
        scratch
            .join("certs/cert.pem")
            .to_string_lossy()
            .into_owned(),
    );
    out
}

pub(crate) fn verify_jwks_payload(jwks: &Value) -> Result<(), String> {
    let keys = jwks
        .get("keys")
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty())
        .ok_or_else(|| "Candidate JWKS returned no public keys.".to_owned())?;
    for key in keys {
        let obj = key
            .as_object()
            .ok_or_else(|| "Candidate JWKS entry is not an object.".to_owned())?;
        let kty = obj.get("kty").and_then(Value::as_str).unwrap_or("");
        if !matches!(kty, "EC" | "RSA" | "OKP") {
            return Err("Candidate JWKS contains unsupported key type.".to_owned());
        }
        if ["d", "k", "p", "q"]
            .iter()
            .any(|priv_k| obj.contains_key(*priv_k))
        {
            return Err("Candidate JWKS must not expose private key fields.".to_owned());
        }
    }
    Ok(())
}

pub(super) async fn verify_public_https_boundaries(
    origin: &str,
    publishable_key: &str,
    service_role_key: &str,
    cert_path: &Path,
) -> Result<(), String> {
    let pem = fs::read(cert_path).map_err(|e| {
        format!(
            "Failed to read candidate certificate {}: {e}",
            cert_path.display()
        )
    })?;
    let cert = reqwest::Certificate::from_pem(&pem)
        .map_err(|e| format!("Invalid candidate certificate PEM: {e}"))?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .add_root_certificate(cert)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("Failed to build candidate HTTPS client: {e}"))?;

    let index_resp = client
        .get(format!("{origin}/"))
        .send()
        .await
        .map_err(|e| format!("Candidate HTTPS root probe failed: {e}"))?;
    if index_resp.status().as_u16() != 200 {
        return Err(format!(
            "Candidate root page returned HTTP {}",
            index_resp.status()
        ));
    }

    let admin_resp = client
        .get(format!("{origin}/backend/auth/v1/admin/users"))
        .send()
        .await
        .map_err(|e| format!("Candidate admin boundary probe failed: {e}"))?;
    if admin_resp.status().as_u16() != 404 {
        return Err(format!(
            "Candidate auth admin boundary returned HTTP {} instead of 404",
            admin_resp.status()
        ));
    }

    let jwks_resp = client
        .get(format!("{origin}/backend/auth/v1/.well-known/jwks.json"))
        .header("apikey", publishable_key)
        .send()
        .await
        .map_err(|e| format!("Candidate JWKS probe failed: {e}"))?;
    if jwks_resp.status().as_u16() != 200 {
        return Err(format!(
            "Candidate JWKS returned HTTP {}",
            jwks_resp.status()
        ));
    }
    let jwks: Value = jwks_resp
        .json()
        .await
        .map_err(|e| format!("Invalid candidate JWKS JSON: {e}"))?;
    verify_jwks_payload(&jwks)?;

    let mut schema_ready = false;
    for _ in 0..50 {
        let rest_resp = client
            .get(format!(
                "{origin}/backend/rest/v1/profiles?select=id&limit=1"
            ))
            .header("apikey", service_role_key)
            .header("Authorization", format!("Bearer {service_role_key}"))
            .send()
            .await;
        if let Ok(resp) = rest_resp
            && resp.status().as_u16() == 200
        {
            schema_ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    if !schema_ready {
        return Err("Candidate REST schema did not finish loading.".to_owned());
    }
    Ok(())
}

pub(crate) fn parse_artifact_executable_from_cargo_json(
    stdout: &str,
    target_name: &str,
) -> Result<PathBuf, String> {
    let mut found: Option<PathBuf> = None;
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            continue;
        }
        let Ok(row) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if row.get("reason").and_then(Value::as_str) == Some("compiler-artifact")
            && row.pointer("/target/name").and_then(Value::as_str) == Some(target_name)
            && let Some(exe) = row.get("executable").and_then(Value::as_str)
            && !exe.is_empty()
        {
            found = Some(PathBuf::from(exe));
        }
    }
    found.ok_or_else(|| format!("Cargo did not emit executable for target {target_name}."))
}

fn validate_override_binary(raw: &str, label: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(raw);
    if !path.is_absolute() {
        return Err(format!("{label} must be an absolute path."));
    }
    let meta = fs::symlink_metadata(&path).map_err(|e| format!("Failed to stat {label}: {e}"))?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(format!("{label} must be a regular non-symlink binary."));
    }
    Ok(path)
}

fn cargo_declares_test_target(cargo_toml: &str, target: &str) -> bool {
    let mut in_test_section = false;
    for raw_line in cargo_toml.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            in_test_section = line == "[[test]]";
            continue;
        }
        if in_test_section
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "name"
            && v.trim().trim_matches('"') == target
        {
            return true;
        }
    }
    false
}

fn is_valid_target_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

fn target_env_override_keys(target: &str) -> (String, String) {
    let upper = target.to_ascii_uppercase().replace('-', "_");
    (
        format!("PORTAL_CANDIDATE_{upper}_TEST_BIN"),
        format!("PORTAL_{upper}_TEST_BIN"),
    )
}

fn target_threads_and_timeout(target: &str) -> (usize, u64) {
    match target {
        "db" => (4, 2_700_000),
        "api" => (1, 1_800_000),
        _ => (1, 300_000),
    }
}

pub(crate) fn discover_candidate_test_targets(
    candidate_root: &Path,
    env_override: Option<&str>,
    full_env: &BTreeMap<String, String>,
) -> Result<Vec<CandidateTestTarget>, String> {
    if let Some(raw) = env_override.filter(|s| !s.trim().is_empty()) {
        let mut out = Vec::new();
        for item in raw.split(',') {
            let name = item.trim();
            if !is_valid_target_name(name) {
                return Err(format!("Invalid candidate test target name: {name}"));
            }
            let (threads, timeout_ms) = target_threads_and_timeout(name);
            out.push(CandidateTestTarget {
                name: name.to_owned(),
                threads,
                timeout_ms,
            });
        }
        return Ok(out);
    }

    let backend_dir = candidate_root.join("backend");
    let cargo_toml = fs::read_to_string(backend_dir.join("Cargo.toml")).unwrap_or_default();
    let mut targets = Vec::new();
    for name in ["db", "api", "qa_smoke"] {
        let (k1, k2) = target_env_override_keys(name);
        let has_override = full_env.get(&k1).is_some_and(|s| !s.is_empty())
            || full_env.get(&k2).is_some_and(|s| !s.is_empty())
            || std::env::var_os(&k1).is_some_and(|s| !s.is_empty())
            || std::env::var_os(&k2).is_some_and(|s| !s.is_empty());
        let has_file = backend_dir.join(format!("tests/{name}.rs")).is_file()
            || backend_dir.join(format!("tests/{name}/main.rs")).is_file()
            || cargo_declares_test_target(&cargo_toml, name);
        if has_override || has_file {
            let (threads, timeout_ms) = target_threads_and_timeout(name);
            targets.push(CandidateTestTarget {
                name: name.to_owned(),
                threads,
                timeout_ms,
            });
        }
    }
    Ok(targets)
}

pub(super) async fn resolve_ops_binary(
    candidate_root: &Path,
    environment: &BTreeMap<String, String>,
    secrets: &[String],
) -> Result<PathBuf, String> {
    if let Some(configured) = std::env::var("PORTAL_OPS_BIN")
        .ok()
        .filter(|s| !s.is_empty())
    {
        return validate_override_binary(&configured, "PORTAL_OPS_BIN");
    }
    let same_checkout = fs::canonicalize(repo_root()).ok() == fs::canonicalize(candidate_root).ok();
    if same_checkout
        && let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        #[cfg(windows)]
        let sibling = dir.join("luminovia-ops.exe");
        #[cfg(not(windows))]
        let sibling = dir.join("luminovia-ops");
        if sibling.is_file() {
            return Ok(sibling);
        }
    }
    let manifest = candidate_root.join("backend/Cargo.toml");
    let out = run_child(ChildCommand {
        file: "cargo",
        args: &[
            "build".to_owned(),
            "--locked".to_owned(),
            "--manifest-path".to_owned(),
            manifest.to_string_lossy().into_owned(),
            "--features".to_owned(),
            "finance-db".to_owned(),
            "--bin".to_owned(),
            "luminovia-ops".to_owned(),
            "--message-format=json".to_owned(),
        ],
        cwd: candidate_root,
        env_map: environment,
        input: None,
        timeout_ms: 600_000,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await?;
    parse_artifact_executable_from_cargo_json(&out, "luminovia-ops")
}

async fn resolve_test_binary(
    candidate_root: &Path,
    target: &str,
    environment: &BTreeMap<String, String>,
    secrets: &[String],
) -> Result<PathBuf, String> {
    let (k1, k2) = target_env_override_keys(target);
    for key in [k1, k2] {
        if let Some(raw) = std::env::var(&key).ok().filter(|s| !s.is_empty()) {
            return validate_override_binary(&raw, &key);
        }
    }
    let manifest = candidate_root.join("backend/Cargo.toml");
    let out = run_child(ChildCommand {
        file: "cargo",
        args: &[
            "test".to_owned(),
            "--locked".to_owned(),
            "--manifest-path".to_owned(),
            manifest.to_string_lossy().into_owned(),
            "--features".to_owned(),
            "finance-db,calendar-api".to_owned(),
            "--test".to_owned(),
            target.to_owned(),
            "--no-run".to_owned(),
            "--message-format=json".to_owned(),
        ],
        cwd: candidate_root,
        env_map: environment,
        input: None,
        timeout_ms: 600_000,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await?;
    parse_artifact_executable_from_cargo_json(&out, target)
}

pub(crate) fn candidate_template_name(project: &str) -> Result<String, String> {
    let suffix = if project.len() >= 8 {
        let tail = &project[project.len() - 8..];
        if tail
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            Some(tail.to_owned())
        } else {
            None
        }
    } else {
        None
    };
    let suffix = match suffix {
        Some(value) => value,
        None => {
            let mut rand = [0u8; 4];
            getrandom::fill(&mut rand).map_err(|e| e.to_string())?;
            rand.iter().map(|b| format!("{b:02x}")).collect()
        }
    };
    Ok(format!("portal_test_template_{suffix}"))
}

async fn run_ops_args(
    ops_bin: &Path,
    args: &[String],
    cwd: &Path,
    child_env: &BTreeMap<String, String>,
    secrets: &[String],
    timeout_ms: u64,
) -> Result<(), String> {
    let exe_str = ops_bin.to_string_lossy().into_owned();
    let _ = run_child(ChildCommand {
        file: &exe_str,
        args,
        cwd,
        env_map: child_env,
        input: None,
        timeout_ms,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await?;
    Ok(())
}

pub(super) async fn run_ops_subcommand(
    ops_bin: &Path,
    flag: &str,
    scratch: &Path,
    child_env: &BTreeMap<String, String>,
    secrets: &[String],
    timeout_ms: u64,
) -> Result<(), String> {
    run_ops_args(
        ops_bin,
        &[flag.to_owned()],
        scratch,
        child_env,
        secrets,
        timeout_ms,
    )
    .await
}

pub(super) async fn run_candidate_rust_suites(
    candidate_root: &Path,
    scratch: &Path,
    project: &str,
    ops_bin: &Path,
    clean_env: &BTreeMap<String, String>,
    child_env: &BTreeMap<String, String>,
    secrets: &[String],
) -> Result<usize, String> {
    let db_name = format!("supabase_db_{project}");
    let mut executed = 0usize;

    for op_flag in ["--local-api-check"] {
        inspect_owned_container(project, &db_name, scratch, clean_env, secrets).await?;
        run_ops_subcommand(ops_bin, op_flag, scratch, child_env, secrets, 240_000).await?;
        println!("PASS candidate luminovia-ops {op_flag}");
        executed += 1;
    }

    let targets_override = std::env::var("PORTAL_CANDIDATE_TEST_TARGETS").ok();
    let targets =
        discover_candidate_test_targets(candidate_root, targets_override.as_deref(), clean_env)?;
    let needs_template = targets.iter().any(|t| t.name == "db");
    let mut suite_env = child_env.clone();
    if needs_template {
        let template_name = candidate_template_name(project)?;
        suite_env.insert("PORTAL_TEST_DB_TEMPLATE".to_owned(), template_name);
        inspect_owned_container(project, &db_name, scratch, clean_env, secrets).await?;
        run_ops_args(
            ops_bin,
            &["--prepare-database-template".to_owned()],
            candidate_root,
            &suite_env,
            secrets,
            660_000,
        )
        .await?;
        println!("PASS candidate luminovia-ops --prepare-database-template");
    }

    let loop_result = async {
        for target in targets {
            inspect_owned_container(project, &db_name, scratch, clean_env, secrets).await?;
            let bin = resolve_test_binary(candidate_root, &target.name, clean_env, secrets).await?;
            let bin_str = bin.to_string_lossy().into_owned();
            let _ = run_child(ChildCommand {
                file: &bin_str,
                args: &[format!("--test-threads={}", target.threads)],
                cwd: scratch,
                env_map: &suite_env,
                input: None,
                timeout_ms: target.timeout_ms,
                include_stderr: false,
                journal: false,
                secrets,
            })
            .await?;
            println!("PASS candidate rust test target {}", target.name);
            executed += 1;
        }
        Ok::<usize, String>(executed)
    }
    .await;

    if needs_template {
        let _ = run_ops_args(
            ops_bin,
            &[
                "--prepare-database-template".to_owned(),
                "--drop".to_owned(),
            ],
            candidate_root,
            &suite_env,
            secrets,
            120_000,
        )
        .await;
    }

    loop_result
}
