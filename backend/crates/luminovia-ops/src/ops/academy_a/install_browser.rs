//! Materialize a freshly authorized browser release for the dedicated Caddy runtime.
//!
//! Ported from `scripts/academy-install-browser.mjs`.

use super::AcademyError;
use super::check_public::{SignedRelease, plan_academy_staging};
use super::common::{
    academy_mail_overlay, academy_operator_bin, academy_plan, parse_env_bytes,
    read_handoff_bounded, require_private_directory,
};
use super::crypto_tools::{verify_licence_offline, verify_licence_renewal_offline};
use super::installation::{ReleaseIdentity, renew_academy_licence_in_runtime};
use super::maintenance_lock::{
    acquire_academy_browser_maintenance_lock, require_stopped_academy_ingress,
    write_public_browser_file,
};
use crate::ops::local_ops::{
    open_private_new, read_academy_operator_input, same_canonical_path, set_mode,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use luminovia_domain::hex::{is_lower_hex, sha256_hex};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

const API_INGRESS_TEMPLATE: &str =
    include_str!("../../../../../../deploy/academy/api-ingress.template.yml");

fn pick_keys(val: &Value, keys: &[&str]) -> Value {
    let mut map = serde_json::Map::new();
    for k in keys {
        if let Some(v) = val.get(*k) {
            map.insert((*k).to_owned(), v.clone());
        }
    }
    Value::Object(map)
}

pub fn install_academy_browser(
    root: &Path,
    config: &Value,
    release: SignedRelease<'_>,
    replace_revision: Option<&str>,
    previous_licence: Option<&str>,
    now_ms: Option<i64>,
) -> Result<Value, AcademyError> {
    let SignedRelease {
        licence,
        licence_public_key,
        ..
    } = release;
    if !root.is_absolute() || !same_canonical_path(root) {
        return Err(AcademyError::new(
            "academy_install_runtime_path",
            "academy_install_runtime_path",
        ));
    }
    require_private_directory(root, "academy_install_private_directory")?;
    let browser_root = root.join("browser");
    require_private_directory(&browser_root, "academy_install_private_directory")?;
    let renewal = previous_licence.is_some();
    let replacement = replace_revision.is_some();
    if !renewal
        && !replacement
        && fs::read_dir(&browser_root)
            .map_err(|e| {
                AcademyError::new("academy_install_runtime_already_staged", e.to_string())
            })?
            .next()
            .is_some()
    {
        return Err(AcademyError::new(
            "academy_install_runtime_already_staged",
            "academy_install_runtime_already_staged",
        ));
    }
    if let Some(rep) = replace_revision {
        let cfg_rev = config.get("release_commit").and_then(Value::as_str);
        if renewal || !is_lower_hex(rep, 40) || cfg_rev == Some(rep) {
            return Err(AcademyError::new(
                "academy_install_replacement_revision",
                "academy_install_replacement_revision",
            ));
        }
    }

    let id_bytes = read_academy_operator_input(&root.join("installation.json"), 16_384)
        .map_err(|e| AcademyError::new("academy_staging_input_file", e))?;
    let runtime_bytes = read_academy_operator_input(&root.join("runtime.env"), 16_384)
        .map_err(|e| AcademyError::new("academy_staging_input_file", e))?;
    let pub_bytes = read_academy_operator_input(&root.join("runtime.env.public.env"), 16_384)
        .map_err(|e| AcademyError::new("academy_staging_input_file", e))?;
    let identity: Value = serde_json::from_slice(&id_bytes)
        .map_err(|_| AcademyError::new("academy_plan_invalid", "academy_plan_invalid"))?;
    let runtime_env = parse_env_bytes(&runtime_bytes)?;
    let public_values = parse_env_bytes(&pub_bytes)?;
    let publishable = public_values
        .get("VITE_SUPABASE_PUBLISHABLE_KEY")
        .cloned()
        .unwrap_or_default();

    let mut rt_obj = serde_json::Map::new();
    for k in [
        "ACADEMY_INSTALLATION_ID",
        "ACADEMY_EDITION",
        "COMPOSE_PROJECT_NAME",
        "PORTAL_BACKEND_NETWORK",
        "PORTAL_DATA_DIR",
        "PORTAL_WWW_DIR",
        "PORTAL_DOMAIN",
        "PORTAL_APP_ORIGIN",
        "SUPABASE_PUBLIC_URL",
        "SUPABASE_PUBLISHABLE_KEY",
        "GLOBAL_S3_BUCKET",
        "STORAGE_TENANT_ID",
        "SITE_URL",
        "API_EXTERNAL_URL",
    ] {
        if let Some(v) = runtime_env.get(k) {
            rt_obj.insert(k.to_owned(), Value::String(v.clone()));
        }
    }
    let target_check = academy_plan(
        "--academy-target",
        &json!({
            "mode": "install",
            "root": root.to_string_lossy(),
            "config": pick_keys(config, &[
                "installation_id", "edition", "portal_origin", "api_base_url",
                "compose_project", "backend_network", "data_directory", "backup_directory",
            ]),
            "identity": pick_keys(&identity, &[
                "version", "browser_directory", "installation_id", "edition",
                "portal_origin", "api_base_url", "compose_project", "backend_network",
                "data_directory", "backup_directory",
            ]),
            "runtime": Value::Object(rt_obj),
            "publishable": publishable,
        }),
    )?;
    if target_check.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(AcademyError::new(
            "academy_plan_invalid",
            "academy_plan_invalid",
        ));
    }

    let staging = plan_academy_staging(config, &public_values, release, now_ms, renewal)?;

    let inst_id = staging.plan["release"]["installation_id"]
        .as_str()
        .unwrap_or("");
    let edition = staging.plan["release"]["edition"].as_str().unwrap_or("");
    let commit = staging.plan["release"]["source_revision"]
        .as_str()
        .unwrap_or("");
    let lic_result = if let Some(prev) = previous_licence {
        verify_licence_renewal_offline(
            prev,
            licence,
            licence_public_key,
            inst_id,
            edition,
            commit,
            now_ms,
        )?
    } else {
        verify_licence_offline(
            licence,
            licence_public_key,
            inst_id,
            edition,
            commit,
            now_ms,
        )?
    };
    let terms = &lic_result["terms"];
    let next_rate = terms["limits"]["api_requests_per_minute"]
        .as_u64()
        .ok_or_else(|| AcademyError::new("academy_plan_invalid", "academy_plan_invalid"))?;
    let rate_res = academy_plan(
        "--academy-rate",
        &if renewal {
            json!({ "mode": "limit", "next": next_rate })
        } else {
            json!({
                "mode": "template",
                "next": next_rate,
                "policy": STANDARD.encode(API_INGRESS_TEMPLATE.as_bytes()),
            })
        },
    )?;
    let throughput = rate_res["throughput"].clone();
    let policy_b64 = rate_res["policy"].as_str().unwrap_or("");

    let exchange = replacement || renewal;
    let stage_dir = tempfile::Builder::new()
        .prefix(if exchange {
            ".browser-previous-"
        } else {
            ".browser-stage-"
        })
        .tempdir_in(root)
        .map_err(|e| AcademyError::new("academy_install_stage", e.to_string()))?;
    let staged = stage_dir.path().to_path_buf();

    let mut dirs = HashSet::new();
    dirs.insert(staged.clone());
    for (rel, bytes) in &staging.files {
        let immutable = rel.starts_with("assets/") || rel.starts_with("workbox-");
        let dest = if immutable {
            staged.join(rel)
        } else {
            staged.join("current").join(rel)
        };
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| AcademyError::new("academy_install_stage", e.to_string()))?;
            let mut cur = parent.to_path_buf();
            while !dirs.contains(&cur) {
                set_mode(&cur, 0o755).map_err(|e| AcademyError::new("academy_install_stage", e))?;
                dirs.insert(cur.clone());
                let Some(up) = cur.parent() else { break };
                cur = up.to_path_buf();
            }
        }
        write_public_browser_file(&dest, bytes)?;
    }

    let manifest_bytes = staging.files.get("manifest.webmanifest").ok_or_else(|| {
        AcademyError::new("academy_install_stage", "Missing manifest.webmanifest")
    })?;
    let receipt = json!({
        "version": 1,
        "state": "browser-staged",
        "customer_ready": false,
        "release": staging.plan["release"],
        "brand_manifest_sha256": sha256_hex(manifest_bytes),
        "licence": {
            "sha256": sha256_hex(licence.as_bytes()),
            "issued_at": terms["issued_at"],
            "expires_at": terms["expires_at"],
            "api_requests_per_minute": throughput,
        },
    });
    if !renewal {
        let policy_bytes = STANDARD
            .decode(policy_b64)
            .map_err(|_| AcademyError::new("academy_plan_invalid", "academy_plan_invalid"))?;
        write_public_browser_file(&staged.join("api-ingress.yml"), &policy_bytes)?;
    }
    let mut receipt_wire = serde_json::to_string_pretty(&receipt)
        .map_err(|e| AcademyError::new("academy_install_stage", e.to_string()))?;
    receipt_wire.push('\n');
    {
        let mut rf = open_private_new(&staged.join("release.json"), 0o600)
            .map_err(|e| AcademyError::new("academy_install_stage", e.to_string()))?;
        rf.write_all(receipt_wire.as_bytes())
            .map_err(|e| AcademyError::new("academy_install_stage", e.to_string()))?;
    }

    if exchange {
        let lock = acquire_academy_browser_maintenance_lock(root)?;
        let res = (|| -> Result<Value, AcademyError> {
            let prev_bytes =
                read_academy_operator_input(&browser_root.join("release.json"), 16_384)
                    .map_err(|e| AcademyError::new("academy_staging_input_file", e))?;
            let previous: Value = serde_json::from_slice(&prev_bytes)
                .map_err(|_| AcademyError::new("academy_plan_invalid", "academy_plan_invalid"))?;
            let mut ex_req = json!({
                "previous": previous,
                "receipt": receipt,
            });
            if let Some(prev_lic) = previous_licence {
                ex_req["previous_digest"] = json!(sha256_hex(prev_lic.as_bytes()));
            } else if let Some(rep) = replace_revision {
                ex_req["replace_revision"] = json!(rep);
            }
            let decision = academy_plan("--academy-exchange", &ex_req)?;
            let expected_action = if renewal { "renew" } else { "replace" };
            if decision.get("action").and_then(Value::as_str) != Some(expected_action) {
                return Err(AcademyError::new(
                    "academy_plan_invalid",
                    "academy_plan_invalid",
                ));
            }
            let overlay = academy_mail_overlay(&runtime_env, false)?;
            require_stopped_academy_ingress(
                root,
                config["compose_project"].as_str().unwrap_or(""),
                &overlay,
            )?;

            if let Some(prev_lic) = previous_licence {
                let current_candidate = decision
                    .get("currentCandidate")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| {
                    AcademyError::new("academy_plan_invalid", "academy_plan_invalid")
                })?;
                let already_staged = decision
                    .get("alreadyStaged")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| {
                        AcademyError::new("academy_plan_invalid", "academy_plan_invalid")
                    })?;
                let marker = browser_root.join("maintenance.enabled");
                if let Ok(m_meta) = fs::symlink_metadata(&marker) {
                    if !m_meta.is_file() {
                        return Err(AcademyError::new(
                            "academy_install_maintenance_marker",
                            "academy_install_maintenance_marker",
                        ));
                    }
                    let dest_marker = staged.join("maintenance.enabled");
                    if dest_marker.exists() {
                        return Err(AcademyError::new(
                            "academy_install_maintenance_marker",
                            "academy_install_maintenance_marker",
                        ));
                    }
                    fs::copy(&marker, &dest_marker).map_err(|e| {
                        AcademyError::new("academy_install_maintenance_marker", e.to_string())
                    })?;
                }
                let installed_policy =
                    read_academy_operator_input(&browser_root.join("api-ingress.yml"), 16_384)
                        .map_err(|e| AcademyError::new("academy_staging_input_file", e))?;
                let prev_rate = lic_result["previous"]["limits"]["api_requests_per_minute"]
                    .as_u64()
                    .unwrap_or(next_rate);
                let renew_rate = academy_plan(
                    "--academy-rate",
                    &json!({
                        "mode": "renew",
                        "next": next_rate,
                        "installed": if current_candidate { next_rate } else { prev_rate },
                        "policy": STANDARD.encode(&installed_policy),
                    }),
                )?;
                let ingress_bytes = STANDARD
                    .decode(renew_rate["policy"].as_str().unwrap_or(""))
                    .map_err(|_| {
                        AcademyError::new("academy_plan_invalid", "academy_plan_invalid")
                    })?;
                write_public_browser_file(&staged.join("api-ingress.yml"), &ingress_bytes)?;
                renew_academy_licence_in_runtime(
                    root,
                    prev_lic,
                    licence,
                    licence_public_key,
                    ReleaseIdentity {
                        installation_id: inst_id,
                        edition,
                        release_commit: commit,
                    },
                    now_ms,
                )?;
                if already_staged {
                    return Ok(previous);
                }
            }
            let op_bin = academy_operator_bin()?;
            let cloned_fd = lock.file.try_clone().map_err(|_| {
                AcademyError::new(
                    "academy_install_atomic_replacement_failed",
                    "academy_install_atomic_replacement_failed",
                )
            })?;
            let status = Command::new(&op_bin)
                .arg("--publish-browser")
                .arg(&staged)
                .env_clear()
                .stdin(Stdio::from(cloned_fd))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if !status.is_ok_and(|s| s.success()) {
                return Err(AcademyError::new(
                    "academy_install_atomic_replacement_failed",
                    "academy_install_atomic_replacement_failed",
                ));
            }
            Ok(receipt.clone())
        })();
        if res.is_ok() {
            let _ = stage_dir.keep();
        }
        lock.release();
        return res;
    }

    fs::rename(&staged, &browser_root)
        .map_err(|e| AcademyError::new("academy_install_rename", e.to_string()))?;
    let _ = stage_dir.keep();
    Ok(receipt)
}

/// CLI entrypoint for `--academy-install-browser`.
pub async fn run(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --academy-install-browser RUNTIME_ROOT TARGET_JSON PACKAGE_DIR RELEASE_SIG LICENCE LICENCE_PUBLIC_KEY RELEASE_PUBLIC_KEY [--replace-revision CURRENT_COMMIT | --renew-licence PREVIOUS_SIGNED_LICENCE]"
        );
        return ExitCode::SUCCESS;
    }
    let owned = args.to_vec();
    let res = tokio::task::spawn_blocking(move || execute_cli(&owned)).await;
    match res {
        Ok(Ok(receipt)) => {
            if let Ok(pretty) = serde_json::to_string_pretty(&receipt) {
                println!("{pretty}");
            }
            ExitCode::SUCCESS
        }
        Ok(Err(e)) => {
            let reason = if e.message.starts_with("academy_install_")
                || e.message.starts_with("academy_staging_")
                || e.message.starts_with("academy_browser_release_")
            {
                format!(" ({})", e.message)
            } else {
                String::new()
            };
            eprintln!(
                "Academy browser installation rejected{reason}. Check RUNTIME_ROOT TARGET_JSON PACKAGE_DIR RELEASE_SIG LICENCE LICENCE_PUBLIC_KEY RELEASE_PUBLIC_KEY [--replace-revision CURRENT_COMMIT | --renew-licence PREVIOUS_SIGNED_LICENCE]."
            );
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("Academy browser installation rejected: {e}");
            ExitCode::FAILURE
        }
    }
}

fn execute_cli(args: &[String]) -> Result<Value, AcademyError> {
    if args.len() != 7
        && !(args.len() == 9
            && matches!(args[7].as_str(), "--replace-revision" | "--renew-licence"))
    {
        return Err(AcademyError::new(
            "academy_install_usage",
            "academy_install_usage",
        ));
    }
    let root = Path::new(&args[0]);
    let config_bytes = read_academy_operator_input(Path::new(&args[1]), 16_384)
        .map_err(|e| AcademyError::new("academy_staging_input_file", e))?;
    let config: Value = serde_json::from_slice(&config_bytes)
        .map_err(|_| AcademyError::new("academy_install_target", "academy_install_target"))?;
    let directory = Path::new(&args[2]);
    let sig_bytes = read_academy_operator_input(Path::new(&args[3]), 16_384)
        .map_err(|e| AcademyError::new("academy_staging_input_file", e))?;
    let lic_bytes = read_academy_operator_input(Path::new(&args[4]), 16_384)
        .map_err(|e| AcademyError::new("academy_staging_input_file", e))?;
    let lic_key = read_handoff_bounded(Path::new(&args[5]), false)?;
    let rel_key = read_handoff_bounded(Path::new(&args[6]), false)?;

    let sig = String::from_utf8(sig_bytes).map_err(|_| {
        AcademyError::new(
            "academy_browser_release_signature",
            "academy_browser_release_signature",
        )
    })?;
    let lic = String::from_utf8(lic_bytes)
        .map_err(|_| AcademyError::new("academy_licence_encoding", "academy_licence_encoding"))?;
    let replace_rev = if args.len() == 9 && args[7] == "--replace-revision" {
        Some(args[8].as_str())
    } else {
        None
    };
    let prev_lic_owned = if args.len() == 9 && args[7] == "--renew-licence" {
        let prev_bytes = read_academy_operator_input(Path::new(&args[8]), 16_384)
            .map_err(|e| AcademyError::new("academy_staging_input_file", e))?;
        Some(
            String::from_utf8(prev_bytes)
                .map_err(|_| {
                    AcademyError::new("academy_licence_encoding", "academy_licence_encoding")
                })?
                .trim()
                .to_owned(),
        )
    } else {
        None
    };
    install_academy_browser(
        root,
        &config,
        SignedRelease {
            directory,
            signature: sig.trim(),
            licence: lic.trim(),
            licence_public_key: &lic_key,
            release_public_key: &rel_key,
        },
        replace_rev,
        prev_lic_owned.as_deref(),
        None,
    )
}
