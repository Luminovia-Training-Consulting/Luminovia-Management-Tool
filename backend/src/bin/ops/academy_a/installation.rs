//! Academy installation migration, licence renewal, and health replay helpers.
//!
//! Completes the port of `scripts/academy-installation.mjs` (`--migrate`,
//! `renewAcademyLicenceInRuntime`) and `scripts/academy-health.mjs` (replay
//! `expected_ledger`) alongside `backend/src/bin/ops/local_ops.rs`.

use super::AcademyError;
use super::common::{academy_mail_overlay, academy_operator_bin, checkout_root, maintenance_bin};
use super::crypto_tools::{
    ed25519_verifying_key, verify_licence_offline, verify_licence_renewal_offline,
};
use crate::ops::local_ops::{
    AcademyOperatorRequest, check_operator_or_public_file, compose_target_project,
    invoke_academy_operator, run_command_capture, same_canonical_path,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Keep this list aligned with `scripts/revamp/migration-history/src/academy_release.rs`.
pub const RELEASE_CHECKOUT_SCOPE: &[&str] = &[
    "supabase/migrations",
    "supabase/migration-history.gz",
    "deploy/academy",
    "deploy/hostinger/selfhost",
    "backend/src/bin/ops/academy_a.rs",
    "backend/src/bin/ops/academy_a",
    "backend/src/bin/ops/local_ops.rs",
    "backend/src/bin/ops/academy_cli_b",
    "backend/src/bin/luminovia-maintenance.rs",
    "backend/src/bin/maintenance/academy",
    "backend/src/bin/luminovia-academy.rs",
    "backend/src/bin/academy_operator",
    "backend/src/bin/academy_export",
    "backend/src/bin/luminovia-storage-export.rs",
    "backend/src/bin/storage_export",
    "backend/Cargo.toml",
    "backend/Cargo.lock",
    "scripts/build-academy-storage-export.sh",
    "backend/src/transaction_dao.rs",
    "scripts/revamp/migration-history",
];

fn require_replay_mode() -> Result<(), String> {
    let mode = std::env::var("PORTAL_RUST_STORAGE_ONLY").unwrap_or_else(|_| "0".to_owned());
    if mode == "1" {
        return Err("academy_migration_requires_storage_schema".to_owned());
    }
    if mode != "0" {
        return Err("academy_invalid_storage_mode".to_owned());
    }
    Ok(())
}

/// Resolve the `migration-history` binary (installed reader, env var, sibling, or built crate).
pub fn migration_planner_bin() -> Result<PathBuf, String> {
    if std::env::var("LUMINOVIA_INSTALLED_READER").as_deref() == Ok("1") {
        let bin = PathBuf::from("/opt/luminovia-recovery/bin/migration-history");
        let meta = std::fs::symlink_metadata(&bin)
            .map_err(|_| "unsafe_installed_recovery_planner".to_owned())?;
        if !same_canonical_path(&bin) || !check_operator_or_public_file(&meta, false) {
            return Err("unsafe_installed_recovery_planner".to_owned());
        }
        return Ok(bin);
    }
    if let Ok(p) = std::env::var("LUMINOVIA_MIGRATION_HISTORY_BIN")
        && !p.is_empty()
    {
        return Ok(PathBuf::from(p));
    }
    let checkout = checkout_root();
    let crate_dir = checkout.join("scripts/revamp/migration-history");
    let target_dir = crate_dir.join("target");
    #[cfg(windows)]
    let exe = target_dir.join("debug/migration-history.exe");
    #[cfg(not(windows))]
    let exe = target_dir.join("debug/migration-history");
    if exe.is_file() {
        return Ok(exe);
    }
    let status = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "--offline",
            "--quiet",
            "--bin",
            "migration-history",
            "--manifest-path",
        ])
        .arg(crate_dir.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(&target_dir)
        .current_dir(&checkout)
        .status()
        .map_err(|_| "academy_migration_planner_required".to_owned())?;
    if !status.success() || !exe.is_file() {
        return Err("academy_migration_planner_required".to_owned());
    }
    Ok(exe)
}

/// Replay `migration-history academy-inventory` for health checks outside storage-only mode.
pub fn replay_expected_ledger() -> Result<Value, String> {
    require_replay_mode()?;
    let planner = migration_planner_bin()?;
    let checkout = checkout_root();
    let mut env = Vec::new();
    if let Ok(p) = std::env::var("PATH") {
        env.push(("PATH".to_owned(), p));
    }
    let out = run_command_capture(
        &planner,
        &["academy-inventory", &checkout.to_string_lossy()],
        Some(&checkout),
        Some(&env),
        None,
    )
    .map_err(|_| "academy_migration_database_rejected".to_owned())?;
    serde_json::from_str(&out).map_err(|_| "academy_migration_database_rejected".to_owned())
}

/// The installation, edition, and release commit a licence is bound to.
#[derive(Clone, Copy)]
pub struct ReleaseIdentity<'a> {
    pub installation_id: &'a str,
    pub edition: &'a str,
    pub release_commit: &'a str,
}

/// Run `academy-installation --migrate` against a clean release checkout.
pub async fn migrate_academy_installation(
    operator_bin: &Path,
    envelope: &str,
    public_key_pem: &str,
    licence_path: &Path,
    key_path: &Path,
    identity: ReleaseIdentity<'_>,
) -> Result<Value, String> {
    let ReleaseIdentity {
        installation_id,
        edition,
        release_commit: release,
    } = identity;
    require_replay_mode()?;
    let root = std::env::var("PORTAL_ACADEMY_RUNTIME_ROOT")
        .map_err(|_| "academy_migration_requires_private_compose_runtime".to_owned())?;
    let verified = verify_licence_offline(
        envelope,
        public_key_pem.as_bytes(),
        installation_id,
        edition,
        release,
        None,
    )
    .map_err(|e| e.message)?;
    if verified.get("state").and_then(Value::as_str) != Some("active") {
        return Err("academy_licence_is_not_active".to_owned());
    }
    let checkout = checkout_root();
    let mut git_env = Vec::new();
    if let Ok(p) = std::env::var("PATH") {
        git_env.push(("PATH".to_owned(), p));
    }
    let head = run_command_capture(
        Path::new("git"),
        &["-C", &checkout.to_string_lossy(), "rev-parse", "HEAD"],
        None,
        Some(&git_env),
        None,
    )
    .map_err(|_| "academy_migration_checkout".to_owned())?;
    if head.trim() != release {
        return Err("academy_migration_release_checkout".to_owned());
    }
    let checkout_str = checkout.to_string_lossy().into_owned();
    let mut status_args = vec![
        "-C",
        &checkout_str,
        "status",
        "--porcelain",
        "--untracked-files=all",
        "--",
    ];
    status_args.extend(RELEASE_CHECKOUT_SCOPE.iter().copied());
    let dirty = run_command_capture(Path::new("git"), &status_args, None, Some(&git_env), None)
        .map_err(|_| "academy_migration_checkout".to_owned())?;
    if !dirty.trim().is_empty() {
        return Err("academy_migration_release_checkout".to_owned());
    }
    if std::env::var_os("PGSERVICE").is_some()
        || (std::env::var_os("PGHOST").is_some() && std::env::var_os("PGDATABASE").is_some())
    {
        return Err("academy_database_connection_required".to_owned());
    }
    let planner = migration_planner_bin()?;
    let maint = maintenance_bin().map_err(|e| e.message)?;
    let abs_lic =
        std::fs::canonicalize(licence_path).unwrap_or_else(|_| licence_path.to_path_buf());
    let abs_key = std::fs::canonicalize(key_path).unwrap_or_else(|_| key_path.to_path_buf());
    let mut env = git_env;
    env.push((
        "PORTAL_ACADEMY_OPERATOR_BIN".to_owned(),
        operator_bin.to_string_lossy().into_owned(),
    ));
    env.push((
        "LUMINOVIA_MAINTENANCE_BINARY".to_owned(),
        maint.to_string_lossy().into_owned(),
    ));
    let out = run_command_capture(
        &planner,
        &[
            "academy-upgrade",
            &checkout_str,
            installation_id,
            edition,
            &root,
            release,
            &abs_lic.to_string_lossy(),
            &abs_key.to_string_lossy(),
        ],
        Some(&checkout),
        Some(&env),
        None,
    )
    .map_err(|_| "academy_migration_database_rejected".to_owned())?;
    serde_json::from_str(&out).map_err(|_| "academy_migration_database_rejected".to_owned())
}

/// Apply a verified successor licence to the running database under the compose witness.
pub fn renew_academy_licence_in_runtime(
    root: &Path,
    previous_envelope: &str,
    envelope: &str,
    public_key_bytes: &[u8],
    identity: ReleaseIdentity<'_>,
    now_ms: Option<i64>,
) -> Result<(), AcademyError> {
    let ReleaseIdentity {
        installation_id,
        edition,
        release_commit,
    } = identity;
    let renewal = verify_licence_renewal_offline(
        previous_envelope,
        envelope,
        public_key_bytes,
        installation_id,
        edition,
        release_commit,
        now_ms,
    )?;
    let state = renewal.get("state").and_then(Value::as_str).unwrap_or("");
    let (project, _, env, _) =
        compose_target_project(root, installation_id, edition, release_commit, false)
            .map_err(|e| AcademyError::new("academy_plan_invalid", e))?;
    let mail_overlay = academy_mail_overlay(&env, false)?;
    let checkout = checkout_root();
    let mut compose_cmd = vec![
        "compose".to_owned(),
        "--env-file".to_owned(),
        root.join("runtime.env").to_string_lossy().into_owned(),
        "--project-name".to_owned(),
        project,
        "-f".to_owned(),
        checkout
            .join("deploy/hostinger/selfhost/compose.yml")
            .to_string_lossy()
            .into_owned(),
        "-f".to_owned(),
        checkout
            .join("deploy/academy/compose.override.yml")
            .to_string_lossy()
            .into_owned(),
    ];
    compose_cmd.extend(mail_overlay);
    compose_cmd.extend(["exec".to_owned(), "-T".to_owned(), "db".to_owned()]);
    let binary = academy_operator_bin()?;
    let (_, pem, _) = ed25519_verifying_key(public_key_bytes)?;
    let row = invoke_academy_operator(AcademyOperatorRequest {
        binary: &binary,
        compose_cmd: Some(&compose_cmd),
        public_key_pem: &pem,
        installation_id,
        edition,
        release_commit,
        envelope,
        command: json!({
            "action": if state == "active" { "renew" } else { "renew_check" },
            "previous_envelope": previous_envelope,
        }),
    })
    .map_err(|e| AcademyError::new("academy_install_renewal_database_receipt", e))?;
    if row.get("renewed").and_then(Value::as_bool) != Some(true) {
        return Err(AcademyError::new(
            "academy_install_renewal_database_receipt",
            "academy_install_renewal_database_receipt",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::local_ops::clean_receipt;

    #[test]
    fn clean_receipt_validates_target_and_ledger_bounds() {
        let id = "9b225490-5319-4b8c-b551-e5ce93a2fafe";
        let ed = "customer-self-hosted";
        let rel = "7".repeat(40);
        let row = json!({
            "installation_id": id,
            "edition": ed,
            "release_commit": rel,
            "licence_status": "active",
            "course_access_status": "active",
            "migration_ledger": {
                "count": 784,
                "last_version": "20261213161000",
                "sha256": "a".repeat(64),
            },
            "quota_usage": {
                "occupied_seats": 4,
                "used_storage_bytes": 27182,
            }
        });
        let cleaned = clean_receipt(&row, id, ed, &rel, true).unwrap();
        assert_eq!(cleaned["licence_status"], "active");
        assert_eq!(cleaned["quota_usage"]["occupied_seats"], 4);

        let mut wrong = row.clone();
        wrong["edition"] = json!("customer-managed");
        assert!(clean_receipt(&wrong, id, ed, &rel, false).is_err());

        let mut bad_ver = row;
        bad_ver["migration_ledger"]["last_version"] = json!("123");
        assert!(clean_receipt(&bad_ver, id, ed, &rel, false).is_err());
    }
}
