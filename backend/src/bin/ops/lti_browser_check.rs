//! Isolated LTI browser fixture with ephemeral RSA-2048 signing key.
//!
//! Ported from `scripts/lti-browser-check.mjs`.

use super::local_ops::{assert_local_docker, clean_environment, private_directory, private_write};
use super::runtime_test_exec::{copy_dir_filtered, link_node_modules, run_command};
use super::runtime_test_lock::allocate_test_service_ports;
use super::runtime_test_snapshot::{
    assert_local_qa_memory, local_qa_temp_root, runtime_snapshot_source,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use luminovia_backend::hex::random_hex;
use rsa::{
    BoxedUint, Generate, PrivateKey,
    traits::{PrivateKeyParts, PublicKeyParts},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use tokio::sync::watch;

const CHECK_TIMEOUT: Duration = Duration::from_secs(360);

fn program_name(name: &str) -> PathBuf {
    #[cfg(windows)]
    if matches!(name, "npm" | "npx") {
        return PathBuf::from(format!("{name}.cmd"));
    }
    PathBuf::from(name)
}

fn tool_bin(root: &Path, name: &str) -> PathBuf {
    #[cfg(windows)]
    let path = root.join("node_modules/.bin").join(format!("{name}.cmd"));
    #[cfg(not(windows))]
    let path = root.join("node_modules/.bin").join(name);
    if path.exists() {
        path
    } else {
        PathBuf::from(name)
    }
}

/// Generates a synthetic 2048-bit RSA private JWK for the isolated LTI browser check.
pub fn generate_lti_rsa_jwk() -> Result<Value, String> {
    let key = PrivateKey::try_generate().map_err(|e| format!("failed to generate RSA key: {e}"))?;
    let encode = |value: &BoxedUint| URL_SAFE_NO_PAD.encode(value.to_be_bytes_trimmed_vartime());
    let dp = key
        .dp()
        .ok_or_else(|| "generated RSA key missing dp".to_owned())?;
    let dq = key
        .dq()
        .ok_or_else(|| "generated RSA key missing dq".to_owned())?;
    let qinv = key
        .qinv()
        .ok_or_else(|| "generated RSA key missing qi".to_owned())?
        .retrieve();
    let primes = key.primes();
    if primes.len() < 2 {
        return Err("generated RSA key missing primes".to_owned());
    }
    Ok(json!({
        "kty": "RSA",
        "kid": "lti-local-browser-fixture",
        "n": URL_SAFE_NO_PAD.encode(key.n_bytes()),
        "e": URL_SAFE_NO_PAD.encode(key.e_bytes()),
        "d": encode(key.d()),
        "p": encode(primes[0].as_ref()),
        "q": encode(primes[1].as_ref()),
        "dp": encode(dp),
        "dq": encode(dq),
        "qi": encode(&qinv),
    }))
}

pub fn rewrite_lti_supabase_config(
    raw: &str,
    project: &str,
    browser_port: u16,
) -> Result<String, String> {
    let mut out = Vec::new();
    let mut replaced_project = false;
    for line in raw
        .replace(":5173", &format!(":{browser_port}"))
        .split('\n')
    {
        if !replaced_project
            && let Some(after) = line.strip_prefix("project_id")
            && after.trim_start().starts_with('=')
        {
            out.push(format!("project_id = \"{project}\""));
            replaced_project = true;
            continue;
        }
        out.push(line.to_owned());
    }
    allocate_test_service_ports(&out.join("\n")).map_err(|e| e.to_string())
}

/// CLI entrypoint for `--lti-browser-check`.
pub async fn run_lti_browser_check(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --lti-browser-check");
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprintln!("Usage: luminovia-ops --lti-browser-check");
        return ExitCode::FAILURE;
    }
    match run_lti_browser_check_impl().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn run_lti_browser_check_impl() -> Result<(), String> {
    assert_local_qa_memory(3)?;
    let docker = assert_local_docker(false)?;
    let root = std::env::current_dir().map_err(|e| format!("cwd error: {e}"))?;
    let run_id = random_hex(4).map_err(|e| format!("random id error: {e}"))?;
    let project = format!("luminovia-portal-test-{run_id}");
    let temp_root = local_qa_temp_root()?;
    let fixture = tempfile::Builder::new()
        .prefix("luminovia-lti-browser-")
        .tempdir_in(&temp_root)
        .map_err(|e| format!("failed to create LTI temp dir: {e}"))?;
    let cwd = fixture.path().join("source");

    let mut env: BTreeMap<String, String> = clean_environment().into_iter().collect();
    env.insert("DOCKER_HOST".into(), docker);
    env.insert("PORTAL_TEST_MODE".into(), "1".into());
    env.remove("DOCKER_CONTEXT");

    let (cancel_tx, cancel_rx) = watch::channel(false);
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        let _ = cancel_tx.send(true);
    });

    let mut started = false;
    let mut failure: Option<String> = None;

    let body_res: Result<(), String> = async {
        copy_dir_filtered(&root, &cwd, &|p| runtime_snapshot_source(p, &root))?;
        link_node_modules(&root.join("node_modules"), &cwd.join("node_modules"))?;

        let reserved = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|e| format!("failed to reserve browser port: {e}"))?;
        let browser_port = reserved
            .local_addr()
            .map_err(|e| format!("failed to read reserved browser port: {e}"))?
            .port();
        let config_path = cwd.join("supabase/config.toml");
        let raw_cfg = fs::read_to_string(&config_path)
            .map_err(|e| format!("failed to read {}: {e}", config_path.display()))?;
        let rewritten = rewrite_lti_supabase_config(&raw_cfg, &project, browser_port)?;
        fs::write(&config_path, rewritten)
            .map_err(|e| format!("failed to write {}: {e}", config_path.display()))?;
        drop(reserved);

        let lti_key = generate_lti_rsa_jwk()?;
        let priv_dir = cwd.join(".local");
        private_directory(&priv_dir)?;
        private_write(
            &priv_dir.join("lti.env"),
            &format!(
                "LTI_PLATFORM_ISSUER=https://lti-fixture-portal.example.invalid\nLTI_PLATFORM_RSA_PRIVATE_JWK={lti_key}\n"
            ),
        )?;

        started = true;
        let cli_mjs = cwd.join("scripts/runtime-cli.mjs");
        if cli_mjs.exists() {
            run_command(
                &program_name("node"),
                &["scripts/runtime-cli.mjs".into(), "start".into()],
                &cwd,
                &env,
                CHECK_TIMEOUT,
                false,
                Some(cancel_rx.clone()),
            )
            .await?;
        } else {
            run_command(
                &cwd.join("portal"),
                &["start".into()],
                &cwd,
                &env,
                CHECK_TIMEOUT,
                false,
                Some(cancel_rx.clone()),
            )
            .await?;
        }

        let ops_exe = std::env::current_exe().map_err(|e| format!("current_exe error: {e}"))?;
        let mut seed_env = env.clone();
        seed_env.insert("PORTAL_DB_CONTAINER".into(), format!("supabase_db_{project}"));
        run_command(
            &ops_exe,
            &["--local-seed".into()],
            &cwd,
            &seed_env,
            CHECK_TIMEOUT,
            false,
            Some(cancel_rx.clone()),
        )
        .await?;

        let mut pw_env = env.clone();
        pw_env.insert("PORTAL_LTI_BROWSER_FIXTURE".into(), "1".into());
        pw_env.insert(
            "E2E_BASE_URL".into(),
            format!("http://127.0.0.1:{browser_port}"),
        );
        run_command(
            &tool_bin(&root, "playwright"),
            &[
                "test".into(),
                "--config".into(),
                "tests/frontend-checks/lti-browser-playwright.config.ts".into(),
            ],
            &cwd,
            &pw_env,
            CHECK_TIMEOUT,
            false,
            Some(cancel_rx.clone()),
        )
        .await?;
        Ok(())
    }
    .await;

    if let Err(err) = body_res {
        failure = Some(err);
    }

    if started {
        let cli_mjs = cwd.join("scripts/runtime-cli.mjs");
        let stop_res = if cli_mjs.exists() {
            run_command(
                &program_name("node"),
                &["scripts/runtime-cli.mjs".into(), "stop".into()],
                &cwd,
                &env,
                CHECK_TIMEOUT,
                false,
                None,
            )
            .await
        } else {
            run_command(
                &cwd.join("portal"),
                &["stop".into()],
                &cwd,
                &env,
                CHECK_TIMEOUT,
                false,
                None,
            )
            .await
        };
        if let Err(e) = stop_res {
            failure.get_or_insert(e);
        }
        if let Err(e) = run_command(
            &tool_bin(&root, "supabase"),
            &[
                "stop".into(),
                "--project-id".into(),
                project.clone(),
                "--no-backup".into(),
            ],
            &cwd,
            &env,
            CHECK_TIMEOUT,
            false,
            None,
        )
        .await
        {
            eprintln!("Unable to remove the isolated LTI fixture project: {project}");
            failure.get_or_insert(e);
        }
    }

    drop(fixture);
    if let Some(err) = failure {
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_lti_rsa_2048_jwk() {
        let jwk = generate_lti_rsa_jwk().unwrap();
        assert_eq!(jwk["kty"], "RSA");
        assert_eq!(jwk["kid"], "lti-local-browser-fixture");
        for field in ["n", "e", "d", "p", "q", "dp", "dq", "qi"] {
            assert!(
                jwk[field].as_str().is_some_and(|s| !s.is_empty()),
                "missing {field}"
            );
        }
    }

    #[test]
    fn rewrites_lti_config_with_ephemeral_ports() {
        let raw = "project_id = \"luminovia-portal\"\n[api]\nport = 54321\n[auth]\nsite_url = \"http://127.0.0.1:5173\"\n";
        let out =
            rewrite_lti_supabase_config(raw, "luminovia-portal-test-aabbccdd", 59999).unwrap();
        assert!(out.contains("luminovia-portal-test-aabbccdd"));
        assert!(out.contains("http://127.0.0.1:59999"));
        assert!(!out.contains("port = 54321"));
    }
}
