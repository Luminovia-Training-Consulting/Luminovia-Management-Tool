//! Decrypt and verify a complete encrypted recovery set in private scratch paths.
use super::backup::{
    CommandOptions, collect_command, create_private_dir_all, open_private_file_exclusive,
    random_uuid_v4, resolve_migration_planner, sha256_hex,
};
use super::restore_check::IsolatedDatabase;
use super::witness::{verify_recovered_credentials, verify_restored_recovery_inventory};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::Instant,
};

pub(crate) const PLAN_DIGEST: &str =
    "504bfdedcc30464ade763cb6e68768cdb36237bec30ccd08df810b806551f87f";
pub(crate) const PLAN_LIMIT: usize = 1024 * 1024;

#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DirIdentity {
    dev: u64,
    ino: u64,
}

#[cfg(unix)]
fn check_dir_identity(path: &Path) -> Result<DirIdentity, String> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(path)
        .map_err(|_| "Recovery directory changed after extraction.".to_string())?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("Recovery directory changed after extraction.".to_string());
    }
    Ok(DirIdentity {
        dev: meta.dev(),
        ino: meta.ino(),
    })
}

#[cfg(not(unix))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DirIdentity;

#[cfg(not(unix))]
fn check_dir_identity(path: &Path) -> Result<DirIdentity, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|_| "Recovery directory changed after extraction.".to_string())?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("Recovery directory changed after extraction.".to_string());
    }
    Ok(DirIdentity)
}

#[cfg(unix)]
fn read_capture_plan_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    use std::{fs::OpenOptions, io::Read, os::unix::fs::OpenOptionsExt};
    match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(mut file) => {
            let info = file
                .metadata()
                .map_err(|_| "Unsafe database capture plan".to_string())?;
            if !info.is_file() || info.len() > PLAN_LIMIT as u64 {
                return Err("Unsafe database capture plan".to_string());
            }
            let mut bytes = Vec::with_capacity(info.len() as usize);
            file.read_to_end(&mut bytes)
                .map_err(|_| "Unsafe database capture plan".to_string())?;
            Ok(Some(bytes))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("Failed to open database capture plan: {err}")),
    }
}

#[cfg(not(unix))]
fn read_capture_plan_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(info) => {
            if info.file_type().is_symlink() || !info.is_file() || info.len() > PLAN_LIMIT as u64 {
                return Err("Unsafe database capture plan".to_string());
            }
            let bytes = fs::read(path).map_err(|_| "Unsafe database capture plan".to_string())?;
            if bytes.len() > PLAN_LIMIT {
                return Err("Unsafe database capture plan".to_string());
            }
            Ok(Some(bytes))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("Failed to open database capture plan: {err}")),
    }
}

pub(crate) fn verify_capture_plan_bytes(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > PLAN_LIMIT {
        return Err("Unsafe database capture plan".to_string());
    }
    if sha256_hex(bytes) != PLAN_DIGEST {
        return Err("Database capture plan does not match the reviewed release".to_string());
    }
    let parsed: Value = serde_json::from_slice(bytes)
        .map_err(|_| "Database capture plan is invalid JSON".to_string())?;
    let summary = parsed
        .get("summary")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Missing database summary".to_string())?;
    Ok(sha256_hex(summary.as_bytes()))
}

pub(crate) async fn database_summary(
    queries_dir: Option<&Path>,
    planner: &Path,
) -> Result<String, String> {
    let bytes = match queries_dir
        .map(|dir| read_capture_plan_file(&dir.join("database-queries.json")))
        .transpose()?
        .flatten()
    {
        Some(existing) => existing,
        None => {
            let plan =
                collect_command(planner, &["capture-plan"], CommandOptions::with_empty_env())
                    .await?;
            let mut buf = plan.into_bytes();
            buf.push(b'\n');
            buf
        }
    };
    verify_capture_plan_bytes(&bytes)
}

#[allow(dead_code)]
pub(crate) async fn install_extension_recovery(
    planner: &Path,
    container_name: &str,
    requested: &Value,
    recovery: &Value,
) -> Result<Value, String> {
    let payload = serde_json::to_vec(&json!({
        "container": container_name,
        "requested": requested,
        "recovery": recovery,
    }))
    .map_err(|_| "Failed to serialize extension recovery request.".to_string())?;
    let stdout = collect_command(
        planner,
        &["install-restore-extensions"],
        CommandOptions {
            input: Some(payload),
            ..CommandOptions::default()
        },
    )
    .await?;
    serde_json::from_str(&stdout)
        .map_err(|_| "Extension recovery returned invalid JSON.".to_string())
}

/// Return a conservative age in seconds from the encrypted catalog's earliest capture time;
/// legacy or future-dated timestamps return `None`.
pub(crate) fn backup_age_seconds(
    started_at: Option<&str>,
    measured_at: jiff::Timestamp,
) -> Option<i64> {
    let started_str = started_at?;
    let started = started_str.parse::<jiff::Timestamp>().ok()?;
    if started > measured_at {
        return None;
    }
    Some(started.duration_until(measured_at).as_secs())
}

#[cfg(unix)]
fn check_private_owner_and_mode(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    meta.uid() == rustix::process::geteuid().as_raw() && (meta.permissions().mode() & 0o077) == 0
}

#[cfg(not(unix))]
fn check_private_owner_and_mode(_meta: &fs::Metadata) -> bool {
    true
}

#[cfg(unix)]
fn sync_parent_dir(parent: &Path) -> io::Result<()> {
    use std::{fs::OpenOptions, os::unix::fs::OpenOptionsExt};
    let handle = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(parent)?;
    handle.sync_all()
}

#[cfg(not(unix))]
fn sync_parent_dir(_parent: &Path) -> io::Result<()> {
    Ok(())
}

/// Atomically replace a private, caller-owned JSON report after every byte has been synced.
pub(crate) fn write_private_json_atomic(path: &Path, value: &Value) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Report path must have a parent directory.".to_string())?;
    let dir_meta = fs::symlink_metadata(parent)
        .map_err(|_| "Report parent directory is missing or unsafe.".to_string())?;
    if !dir_meta.is_dir()
        || dir_meta.file_type().is_symlink()
        || !check_private_owner_and_mode(&dir_meta)
    {
        return Err("Report parent directory permissions are unsafe.".to_string());
    }

    match fs::symlink_metadata(path) {
        Ok(existing) => {
            if !existing.is_file()
                || existing.file_type().is_symlink()
                || !check_private_owner_and_mode(&existing)
            {
                return Err("Existing report file permissions are unsafe.".to_string());
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(format!("Failed to inspect report path: {err}")),
    }

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid report filename.".to_string())?;
    let temporary = parent.join(format!("{file_name}.{}.tmp", random_uuid_v4()));

    let result: Result<(), String> = (|| {
        let mut file: File = open_private_file_exclusive(&temporary)
            .map_err(|_| "Could not create temporary report file.".to_string())?;
        let mut encoded = serde_json::to_vec_pretty(value)
            .map_err(|_| "Could not serialize report JSON.".to_string())?;
        encoded.push(b'\n');
        file.write_all(&encoded)
            .and_then(|_| file.flush())
            .and_then(|_| file.sync_all())
            .map_err(|_| "Could not write temporary report file.".to_string())?;
        drop(file);
        fs::rename(&temporary, path)
            .map_err(|_| "Could not rename temporary report file into place.".to_string())?;
        sync_parent_dir(parent)
            .map_err(|_| "Could not sync report parent directory.".to_string())?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub(crate) fn build_restore_complete_result(
    started_at_iso: &str,
    completed_at: jiff::Timestamp,
    duration_ms: u128,
    catalog: &Value,
    expected_image: &str,
    extension_recovery: Value,
    witness_bound: bool,
    credentials: Value,
    files: &Value,
) -> Result<Value, String> {
    let databases = catalog
        .get("databases")
        .and_then(Value::as_array)
        .ok_or_else(|| "Catalog missing databases array.".to_string())?
        .len();
    let started_at_opt = catalog.get("startedAt").and_then(Value::as_str);
    let age_seconds = backup_age_seconds(started_at_opt, completed_at);
    let completed_iso = completed_at.to_string();

    Ok(json!({
        "status": "passed",
        "checkedAt": completed_iso,
        "nativeVerificationStartedAt": started_at_iso,
        "nativeVerificationCompletedAt": completed_iso,
        "nativeVerificationDurationMs": u64::try_from(duration_ms).unwrap_or(u64::MAX),
        "backupStartedAt": if age_seconds.is_some() { json!(started_at_opt) } else { Value::Null },
        "backupAgeAtNativeVerificationSeconds": age_seconds,
        "backupAgeEvidence": if age_seconds.is_some() { "encrypted-catalog-startedAt" } else { "unavailable" },
        "image": expected_image,
        "extensionRecovery": extension_recovery,
        "extensionRecoveryEmbedded": catalog.get("extensionRecovery").is_some_and(|v| !v.is_null() && v != &Value::Bool(false)),
        "reviewedImageWitnessBoundToRestoredMigrationSources": witness_bound,
        "credentials": credentials,
        "databases": databases,
        "sourceRolePasswordsAttributesMembershipsAndGrantorsExact": true,
        "allDatabaseCountsRlsPoliciesAndFunctionPermissionsExact": true,
        "privateFileBytesAndSecretConfigurationHashesExact": true,
        "archiveModesOwnersGroupsExact": true,
        "files": files["regularFiles"],
        "bytes": files["bytes"],
        "limitations": [
            "No live VPS data were restored or overwritten.",
            "Database recovery was isolated with no network or host ports; full Auth/HTTP service recovery was not started.",
            "Original filesystem owner/ACL/link metadata were verified against the encrypted inventory; privileged ownership/ACL application and absolute links are intentionally not applied on the desktop.",
            "OS binaries, pinned image layers and reconstructible caches require reinstall/pull/signature refresh from the recorded inventories.",
        ],
    }))
}

#[derive(Debug, Clone)]
pub(crate) struct RestoreCompleteOptions {
    pub(crate) backup: PathBuf,
    pub(crate) identity: PathBuf,
    pub(crate) age: String,
    pub(crate) report: Option<PathBuf>,
    pub(crate) image: Option<String>,
    pub(crate) manifest_sha256: Option<String>,
    pub(crate) credential_ledger: Option<PathBuf>,
    pub(crate) private_root: Option<PathBuf>,
    pub(crate) planner: Option<PathBuf>,
    pub(crate) queries_dir: Option<PathBuf>,
}

impl RestoreCompleteOptions {
    pub(crate) fn new(backup: PathBuf, identity: PathBuf) -> Self {
        Self {
            backup,
            identity,
            age: "age".to_string(),
            report: None,
            image: None,
            manifest_sha256: None,
            credential_ledger: None,
            private_root: None,
            planner: None,
            queries_dir: None,
        }
    }
}

/// Decrypt into private scratch storage, restore databases/extensions/roles into isolation,
/// verify all bytes, migration sources, and credentials, and atomically write the report.
pub(crate) async fn restore_complete(options: RestoreCompleteOptions) -> Result<Value, String> {
    let started_at_iso = jiff::Timestamp::now().to_string();
    let start_instant = Instant::now();

    let installed_reader = std::env::var("LUMINOVIA_INSTALLED_READER").as_deref() == Ok("1");
    let planner = resolve_migration_planner(None, installed_reader, options.planner.as_deref())?;
    let summary_digest = database_summary(options.queries_dir.as_deref(), &planner).await?;

    let backup_abs = std::path::absolute(&options.backup)
        .map_err(|_| "Invalid backup directory path.".to_string())?;
    let identity_abs = std::path::absolute(&options.identity)
        .map_err(|_| "Invalid identity file path.".to_string())?;
    let report_path = match &options.report {
        Some(p) => std::path::absolute(p).map_err(|_| "Invalid report path.".to_string())?,
        None => backup_abs.join("desktop-restore-result.json"),
    };

    let private_root = match options.private_root {
        Some(root) => root,
        None => std::env::current_dir()
            .map_err(|_| "Cannot determine working directory.".to_string())?
            .join(".local/hostinger"),
    };
    create_private_dir_all(&private_root)
        .map_err(|_| "Could not create private recovery scratch root.".to_string())?;
    let temporary = private_root.join(format!("complete-restore-{}", random_uuid_v4()));

    let mut database: Option<IsolatedDatabase> = None;
    let mut owned_output: Option<DirIdentity> = None;

    let run_result: Result<Value, String> = async {
        let unpack_input = serde_json::to_vec(&json!({
            "backup": backup_abs.to_string_lossy(),
            "identity": identity_abs.to_string_lossy(),
            "output": temporary.to_string_lossy(),
            "age": options.age,
            "manifestSha256": options.manifest_sha256,
        }))
        .map_err(|_| "Failed to serialize unpack request.".to_string())?;

        let receipt_raw = collect_command(
            &planner,
            &["unpack-complete"],
            CommandOptions {
                input: Some(unpack_input),
                ..CommandOptions::default()
            },
        )
        .await?;
        let receipt: Value = serde_json::from_str(&receipt_raw)
            .map_err(|_| "Unpack receipt was not valid JSON.".to_string())?;
        if receipt.get("status").and_then(Value::as_str) != Some("decrypted_and_files_verified") {
            return Err("Recovery unpack did not pass verification.".to_string());
        }

        let extracted = check_dir_identity(&temporary)?;
        #[cfg(unix)]
        {
            if receipt.get("device").and_then(Value::as_str) != Some(&extracted.dev.to_string())
                || receipt.get("inode").and_then(Value::as_str) != Some(&extracted.ino.to_string())
            {
                return Err("Recovery directory changed after extraction.".to_string());
            }
        }
        owned_output = Some(extracted);

        let catalog_bytes = fs::read(temporary.join("catalog.json"))
            .map_err(|_| "Failed to read decrypted catalog.json.".to_string())?;
        let catalog_digest = sha256_hex(&catalog_bytes);
        let catalog: Value = serde_json::from_slice(&catalog_bytes)
            .map_err(|_| "Decrypted catalog.json was invalid.".to_string())?;
        let catalog_image = catalog
            .get("image")
            .and_then(Value::as_str)
            .ok_or_else(|| "Catalog missing image pin.".to_string())?;
        let expected_image = options.image.as_deref().unwrap_or(catalog_image);
        if expected_image != catalog_image {
            return Err(
                "Complete recovery must first prove the original immutable image. Candidate testing is a separate reviewed procedure."
                    .to_string(),
            );
        }

        let db = IsolatedDatabase::create(Some(expected_image), Some(&catalog)).await?;
        database = Some(db);
        let db_ref = database.as_ref().unwrap();

        let restore_input = serde_json::to_vec(&json!({
            "container": db_ref.name,
            "temporary": temporary.to_string_lossy(),
            "summaryDigest": summary_digest,
            "catalogDigest": catalog_digest,
        }))
        .map_err(|_| "Failed to serialize restore-isolated-cluster request.".to_string())?;
        let restored_raw = collect_command(
            &planner,
            &["restore-isolated-cluster"],
            CommandOptions {
                input: Some(restore_input),
                ..CommandOptions::default()
            },
        )
        .await?;
        let restored: Value = serde_json::from_str(&restored_raw)
            .map_err(|_| "Isolated cluster restore returned invalid JSON.".to_string())?;
        let catalog_dbs = catalog
            .get("databases")
            .and_then(Value::as_array)
            .ok_or_else(|| "Catalog missing databases array.".to_string())?
            .len();
        if restored.get("status").and_then(Value::as_str) != Some("verified")
            || restored.get("databases").and_then(Value::as_u64) != Some(catalog_dbs as u64)
        {
            return Err("Isolated cluster restore verification failed.".to_string());
        }
        let extension_recovery = restored["extensionRecovery"].clone();

        let witness_bound =
            verify_restored_recovery_inventory(db_ref, &catalog, Some(&planner)).await?;

        let files_bytes = fs::read(temporary.join("filesystem-verification.json"))
            .map_err(|_| "Missing filesystem-verification.json.".to_string())?;
        let files: Value = serde_json::from_slice(&files_bytes)
            .map_err(|_| "Invalid filesystem-verification.json.".to_string())?;
        if files.get("status").and_then(Value::as_str) != Some("passed") {
            return Err("Filesystem verification did not pass.".to_string());
        }

        let credentials = verify_recovered_credentials(
            db_ref,
            &temporary,
            &catalog,
            options.credential_ledger.as_deref(),
            &planner,
        )
        .await?;

        let completed_at = jiff::Timestamp::now();
        let duration_ms = start_instant.elapsed().as_millis();
        let result = build_restore_complete_result(
            &started_at_iso,
            completed_at,
            duration_ms,
            &catalog,
            expected_image,
            extension_recovery,
            witness_bound,
            credentials,
            &files,
        )?;
        write_private_json_atomic(&report_path, &result)?;
        Ok(result)
    }
    .await;

    let mut cleanup_err: Option<String> = None;
    if let Some(mut db) = database
        && let Err(e) = db.cleanup().await
    {
        cleanup_err = Some(e);
    }
    if let Some(initial_id) = owned_output {
        match check_dir_identity(&temporary) {
            Ok(current_id) if current_id == initial_id => {
                if fs::remove_dir_all(&temporary).is_err() && cleanup_err.is_none() {
                    cleanup_err = Some("Failed to clean up recovery directory.".to_string());
                }
            }
            _ => {
                if cleanup_err.is_none() {
                    cleanup_err =
                        Some("Recovery directory changed during verification.".to_string());
                }
            }
        }
    }

    match (run_result, cleanup_err) {
        (Ok(val), None) => Ok(val),
        (Err(e), _) => Err(e),
        (Ok(_), Some(ce)) => Err(ce),
    }
}

#[cfg(test)]
mod tests {
    use super::super::backup::{create_private_dir, write_private_file_overwrite};
    use super::*;

    #[test]
    fn backup_age_seconds_handles_valid_missing_and_future_timestamps() {
        let measured = "2026-11-26T12:00:00.000Z"
            .parse::<jiff::Timestamp>()
            .unwrap();
        assert_eq!(
            backup_age_seconds(Some("2026-11-26T11:00:00.000Z"), measured),
            Some(3600)
        );
        assert_eq!(backup_age_seconds(None, measured), None);
        assert_eq!(
            backup_age_seconds(Some("2026-11-26T13:00:00.000Z"), measured),
            None
        );
        assert_eq!(backup_age_seconds(Some("not-a-timestamp"), measured), None);
    }

    #[test]
    fn write_private_json_atomic_preserves_prior_on_error_and_replaces_privately() {
        let tmp = tempfile::tempdir().unwrap();
        let private_dir = tmp.path().join("backup");
        create_private_dir(&private_dir).unwrap();
        let report = private_dir.join("desktop-restore-result.json");

        let first = json!({"status": "passed", "databases": 3, "run": 1});
        write_private_json_atomic(&report, &first).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::symlink_metadata(&report).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let saved_first: Value = serde_json::from_slice(&fs::read(&report).unwrap()).unwrap();
        assert_eq!(saved_first, first);

        let second = json!({"status": "passed", "databases": 3, "run": 2});
        write_private_json_atomic(&report, &second).unwrap();
        let saved_second: Value = serde_json::from_slice(&fs::read(&report).unwrap()).unwrap();
        assert_eq!(saved_second, second);
        assert_ne!(saved_second, saved_first);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Reject unsafe existing file permissions without clobbering.
            fs::set_permissions(&report, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(write_private_json_atomic(&report, &first).is_err());
            let still_second: Value = serde_json::from_slice(&fs::read(&report).unwrap()).unwrap();
            assert_eq!(still_second, second);

            // Reject world/group readable parent directory.
            let public_dir = tmp.path().join("public");
            fs::create_dir(&public_dir).unwrap();
            fs::set_permissions(&public_dir, fs::Permissions::from_mode(0o755)).unwrap();
            assert!(write_private_json_atomic(&public_dir.join("r.json"), &first).is_err());
        }
    }

    #[test]
    fn verify_capture_plan_bytes_enforces_pinned_sha256_and_summary() {
        let wrong = br#"{"summary":"select 1;"}"#;
        assert_eq!(
            verify_capture_plan_bytes(wrong).unwrap_err(),
            "Database capture plan does not match the reviewed release"
        );
        let oversized = vec![b' '; PLAN_LIMIT + 1];
        assert_eq!(
            verify_capture_plan_bytes(&oversized).unwrap_err(),
            "Unsafe database capture plan"
        );
    }

    #[test]
    fn read_capture_plan_file_returns_none_when_missing_and_rejects_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(
            read_capture_plan_file(&tmp.path().join("database-queries.json")).unwrap(),
            None
        );

        let present = tmp.path().join("database-queries.json");
        write_private_file_overwrite(&present, b"{}").unwrap();
        assert_eq!(
            read_capture_plan_file(&present).unwrap(),
            Some(b"{}".to_vec())
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let link = tmp.path().join("link.json");
            symlink(&present, &link).unwrap();
            assert!(read_capture_plan_file(&link).is_err());
        }
    }

    #[test]
    fn build_restore_complete_result_matches_expected_evidence_contract() {
        let started = "2026-11-26T11:00:00.000Z";
        let completed = "2026-11-26T12:00:00.000Z"
            .parse::<jiff::Timestamp>()
            .unwrap();
        let catalog = json!({
            "startedAt": started,
            "extensionRecovery": {"versions": {"pgcrypto": "1.3"}},
            "databases": [{"name": "postgres"}, {"name": "_supabase"}, {"name": "academy"}],
        });
        let files = json!({"regularFiles": 12, "bytes": 4096});
        let creds = json!({"applicable": true, "savedFictionalAuthPasswordsVerified": 3});
        let ext = json!({"installerFiles": 0});

        let result = build_restore_complete_result(
            "2026-11-26T11:59:59.000Z",
            completed,
            42,
            &catalog,
            super::super::backup::CANDIDATE_DATABASE_IMAGE,
            ext,
            true,
            creds,
            &files,
        )
        .unwrap();

        assert_eq!(result["status"], "passed");
        assert_eq!(result["databases"], 3);
        assert_eq!(result["files"], 12);
        assert_eq!(result["bytes"], 4096);
        assert_eq!(
            result["sourceRolePasswordsAttributesMembershipsAndGrantorsExact"],
            true
        );
        assert_eq!(
            result["allDatabaseCountsRlsPoliciesAndFunctionPermissionsExact"],
            true
        );
        assert_eq!(
            result["privateFileBytesAndSecretConfigurationHashesExact"],
            true
        );
        assert_eq!(result["archiveModesOwnersGroupsExact"], true);
        assert_eq!(result["extensionRecoveryEmbedded"], true);
        assert_eq!(
            result["reviewedImageWitnessBoundToRestoredMigrationSources"],
            true
        );
        assert_eq!(result["backupAgeEvidence"], "encrypted-catalog-startedAt");
        assert_eq!(result["backupAgeAtNativeVerificationSeconds"], 3600);
        assert_eq!(result["nativeVerificationDurationMs"], 42);
        assert!(result["limitations"].as_array().unwrap().len() == 4);
    }
}
