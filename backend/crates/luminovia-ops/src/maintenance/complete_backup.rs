//! Native encrypted full recovery backup CLI (`luminovia-complete-backup-v1`).
//!
//! Streams logical PostgreSQL dumps (`pg_dumpall --roles-only`, `pg_dump`) and
//! recovery file tarballs directly into `age -R <recipient-file>` without
//! writing plaintext dumps to disk, verifies ciphertext SHA-256 checksums and
//! age headers, publishes an atomic manifest, and prunes only older complete
//! backup sets while preserving incomplete or foreign entries.

use super::host_files;
use jiff::{SignedDuration, Timestamp};
use luminovia_domain::hex::{encode_lower, is_lower_hex, random_hex, sha256_hex};
use rustix::{
    fs::{FlockOperation, flock, statvfs},
    process::geteuid,
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Component, Path, PathBuf},
    process::{ExitCode, Stdio},
    time::{Duration, Instant},
};
use tokio::{
    fs::File as TokioFile,
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, Command},
    time::timeout,
};

pub(crate) const FORMAT: &str = "luminovia-complete-backup-v1";
pub(crate) const DEFAULT_ROOT: &str = "/opt/luminovia-portal";
pub(crate) const DEFAULT_DESTINATION: &str = "/var/backups/luminovia-complete";
pub(crate) const DEFAULT_RETAIN: usize = 3;
pub(crate) const MIN_FREE_BYTES: u64 = 5 * 1024 * 1024 * 1024;
pub(crate) const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
pub(crate) const MAX_PLAN_BYTES: usize = 1024 * 1024;
pub(crate) const PLAN_SHA256: &str =
    "504bfdedcc30464ade763cb6e68768cdb36237bec30ccd08df810b806551f87f";
pub(crate) const PLAN_REL_PATH: &str = "deploy/hostinger/backups/database-queries.json";
pub(crate) const REQUIRED_PLAN_KEYS: [&str; 7] = [
    "summary",
    "clients",
    "configuration",
    "settings",
    "databases",
    "tablespaces",
    "journal",
];
pub(crate) const AGE_HEADER: &[u8; 22] = b"age-encryption.org/v1\n";

const GLOBAL_LOCK_PATH: &str = "/run/lock/luminovia-maintenance.lock";
const REBOOT_PENDING_PATH: &str = "/run/luminovia-reboot-pending";
const DB_CONTAINER: &str = "luminovia-supabase-db-1";
const GATEWAY_CONTAINER: &str = "luminovia-supabase-api-gw-1";
const BACKEND_PROJECT: &str = "luminovia-supabase";
const WEB_PROJECT: &str = "luminovia-portal";
const REBUILDABLE_VOLUMES: [&str; 1] = ["/root/.cache/deno"];
const RESUME_ORDER: [&str; 10] = [
    "mailpit",
    "auth",
    "removal-auth",
    "mail-relay",
    "rest",
    "realtime",
    "storage",
    "api-gw",
    "functions",
    "web",
];
const STREAM_BUFFER_BYTES: usize = 64 * 1024;
const SPACE_CHECK_INTERVAL_BYTES: u64 = 16 * 1024 * 1024;
const STREAM_TIMEOUT_SECS: u64 = 300;
const COMMAND_TIMEOUT_SECS: u64 = 300;
const DEFAULT_LOCK_WAIT_SECS: u64 = 1800;
const DEFAULT_MAX_AGE_HOURS: u64 = 26;
const MIN_MAX_AGE_HOURS: u64 = 1;
const MAX_MAX_AGE_HOURS: u64 = 48;
const MAX_COMMAND_STDOUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_RECIPIENT_FILE_BYTES: u64 = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CompleteBackupConfig {
    pub(crate) root: PathBuf,
    pub(crate) destination: PathBuf,
    pub(crate) recipient_file: PathBuf,
    pub(crate) plan_path: PathBuf,
    pub(crate) retain: usize,
    pub(crate) dry_run: bool,
    pub(crate) reserve_bytes: u64,
}

impl Default for CompleteBackupConfig {
    fn default() -> Self {
        let root = PathBuf::from(DEFAULT_ROOT);
        Self {
            recipient_file: root.join("private/backups/recipient.txt"),
            plan_path: root.join("source").join(PLAN_REL_PATH),
            root,
            destination: PathBuf::from(DEFAULT_DESTINATION),
            retain: DEFAULT_RETAIN,
            dry_run: false,
            reserve_bytes: MIN_FREE_BYTES,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BackupCommand {
    Help,
    Version,
    Run(CompleteBackupConfig),
    VerifyPlan(CompleteBackupConfig),
    VerifyCiphertext(PathBuf),
    CheckFresh {
        config: CompleteBackupConfig,
        max_age_hours: u64,
    },
    EnsureFresh {
        config: CompleteBackupConfig,
        max_age_hours: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PartMetadata {
    pub(crate) sha256: String,
    pub(crate) bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct EncryptedStats {
    sha256: String,
    bytes: u64,
    plaintext_sha256: String,
    plaintext_bytes: u64,
}

struct EncryptTarget<'a> {
    out_path: &'a Path,
    recipient_file: &'a Path,
    age_bin: &'a str,
    reserve_bytes: u64,
}

struct BackupRunState {
    config: CompleteBackupConfig,
    control: PathBuf,
    maintenance: PathBuf,
    status: PathBuf,
    updater_lock: PathBuf,
    global_lock: PathBuf,
    reboot_pending: PathBuf,
    queries: BTreeMap<String, String>,
    containers: Vec<Value>,
    stopped: Vec<String>,
    flag_owned: bool,
    native_compose: bool,
}

impl BackupRunState {
    fn new(config: CompleteBackupConfig, queries: BTreeMap<String, String>) -> Self {
        let control = config.root.join("private/backups");
        let maintenance = config.root.join("www/maintenance.enabled");
        let status = control.join("state.json");
        let updater_lock = config.root.join("private/updates/updater.lock");
        let global_lock = if config.root == Path::new(DEFAULT_ROOT) {
            PathBuf::from(GLOBAL_LOCK_PATH)
        } else {
            config.root.parent().map_or_else(
                || PathBuf::from(GLOBAL_LOCK_PATH),
                |p| p.join("global-maintenance.lock"),
            )
        };
        Self {
            config,
            control,
            maintenance,
            status,
            updater_lock,
            global_lock,
            reboot_pending: PathBuf::from(REBOOT_PENDING_PATH),
            queries,
            containers: Vec::new(),
            stopped: Vec::new(),
            flag_owned: false,
            native_compose: false,
        }
    }
}

type CollectedPaths = (Vec<PathBuf>, Vec<Value>, Vec<Value>);

const USAGE: &str = "Usage: complete-backup [--root PATH] [--destination PATH] [--recipient-file PATH] [--plan PATH] [--retain N] [--dry-run] [--verify-plan] [--verify-ciphertext PATH] [--check-fresh] [--ensure-fresh] [--max-age-hours N] [--version]";

fn take_value(args: &[String], index: &mut usize, flag: &str) -> Result<String, &'static str> {
    *index += 1;
    args.get(*index)
        .filter(|value| !value.is_empty())
        .cloned()
        .ok_or(match flag {
            "--retain" => "invalid_retain_value",
            "--max-age-hours" => "invalid_backup_freshness_limit",
            _ => "missing_flag_value",
        })
}

pub(crate) fn parse_args(args: &[String]) -> Result<BackupCommand, &'static str> {
    let mut root: Option<PathBuf> = None;
    let mut destination: Option<PathBuf> = None;
    let mut recipient_file: Option<PathBuf> = None;
    let mut plan_path: Option<PathBuf> = None;
    let mut retain: Option<usize> = None;
    let mut dry_run = false;
    let mut verify_plan = false;
    let mut verify_ciphertext: Option<PathBuf> = None;
    let mut check_fresh = false;
    let mut ensure_fresh = false;
    let mut max_age_hours: Option<u64> = None;

    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--help" | "-h" => return Ok(BackupCommand::Help),
            "--version" => return Ok(BackupCommand::Version),
            "--root" => {
                if root.is_some() {
                    return Err("duplicate_flag");
                }
                root = Some(PathBuf::from(take_value(args, &mut i, arg)?));
            }
            "--destination" => {
                if destination.is_some() {
                    return Err("duplicate_flag");
                }
                destination = Some(PathBuf::from(take_value(args, &mut i, arg)?));
            }
            "--recipient-file" => {
                if recipient_file.is_some() {
                    return Err("duplicate_flag");
                }
                recipient_file = Some(PathBuf::from(take_value(args, &mut i, arg)?));
            }
            "--plan" => {
                if plan_path.is_some() {
                    return Err("duplicate_flag");
                }
                plan_path = Some(PathBuf::from(take_value(args, &mut i, arg)?));
            }
            "--retain" => {
                if retain.is_some() {
                    return Err("duplicate_flag");
                }
                let raw = take_value(args, &mut i, arg)?;
                if !raw.bytes().all(|b| b.is_ascii_digit()) {
                    return Err("invalid_retain_value");
                }
                let parsed = raw.parse::<usize>().map_err(|_| "invalid_retain_value")?;
                if parsed < 1 {
                    return Err("invalid_retain_value");
                }
                retain = Some(parsed);
            }
            "--max-age-hours" => {
                if max_age_hours.is_some() {
                    return Err("duplicate_flag");
                }
                let raw = take_value(args, &mut i, arg)?;
                if !raw.bytes().all(|b| b.is_ascii_digit()) {
                    return Err("invalid_backup_freshness_limit");
                }
                let parsed = raw
                    .parse::<u64>()
                    .map_err(|_| "invalid_backup_freshness_limit")?;
                if !(MIN_MAX_AGE_HOURS..=MAX_MAX_AGE_HOURS).contains(&parsed) {
                    return Err("invalid_backup_freshness_limit");
                }
                max_age_hours = Some(parsed);
            }
            "--dry-run" => {
                if dry_run {
                    return Err("duplicate_flag");
                }
                dry_run = true;
            }
            "--verify-plan" => {
                if verify_plan {
                    return Err("duplicate_flag");
                }
                verify_plan = true;
            }
            "--verify-ciphertext" => {
                if verify_ciphertext.is_some() {
                    return Err("duplicate_flag");
                }
                verify_ciphertext = Some(PathBuf::from(take_value(args, &mut i, arg)?));
            }
            "--check-fresh" => {
                if check_fresh {
                    return Err("duplicate_flag");
                }
                check_fresh = true;
            }
            "--ensure-fresh" => {
                if ensure_fresh {
                    return Err("duplicate_flag");
                }
                ensure_fresh = true;
            }
            _ => return Err("unknown_flag"),
        }
        i += 1;
    }

    let mode_count = usize::from(verify_plan)
        + usize::from(verify_ciphertext.is_some())
        + usize::from(check_fresh)
        + usize::from(ensure_fresh);
    if mode_count > 1 {
        return Err("conflicting_backup_modes");
    }

    if let Some(target) = verify_ciphertext {
        if dry_run {
            return Err("conflicting_backup_modes");
        }
        return Ok(BackupCommand::VerifyCiphertext(target));
    }

    let resolved_root = root.unwrap_or_else(|| PathBuf::from(DEFAULT_ROOT));
    let config = CompleteBackupConfig {
        recipient_file: recipient_file
            .unwrap_or_else(|| resolved_root.join("private/backups/recipient.txt")),
        plan_path: plan_path.unwrap_or_else(|| resolved_root.join("source").join(PLAN_REL_PATH)),
        root: resolved_root,
        destination: destination.unwrap_or_else(|| PathBuf::from(DEFAULT_DESTINATION)),
        retain: retain.unwrap_or(DEFAULT_RETAIN),
        dry_run,
        reserve_bytes: MIN_FREE_BYTES,
    };
    let max_age = max_age_hours.unwrap_or(DEFAULT_MAX_AGE_HOURS);

    if verify_plan {
        Ok(BackupCommand::VerifyPlan(config))
    } else if check_fresh {
        Ok(BackupCommand::CheckFresh {
            config,
            max_age_hours: max_age,
        })
    } else if ensure_fresh {
        Ok(BackupCommand::EnsureFresh {
            config,
            max_age_hours: max_age,
        })
    } else {
        Ok(BackupCommand::Run(config))
    }
}

/// Reject non-absolute paths, `..` traversal, and any existing symlink at the
/// target or any ancestor component. Missing trailing components are permitted
/// so directory creation and dry-run checks can validate parent chains safely.
pub(super) fn ensure_no_symlink_ancestors(path: &Path) -> Result<(), &'static str> {
    if !path.is_absolute() {
        return Err("unsafe_private_directory");
    }
    let mut current = PathBuf::new();
    for component in path.components() {
        if matches!(component, Component::ParentDir) {
            return Err("unsafe_private_directory");
        }
        current.push(component.as_os_str());
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err("unsafe_private_directory");
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return Err("unsafe_private_directory"),
        }
    }
    Ok(())
}

pub(super) fn validate_private_dir(path: &Path) -> Result<(), &'static str> {
    if !host_files::no_symlink_path(path) || !host_files::private_dir(path) {
        return Err("unsafe_private_directory");
    }
    Ok(())
}

fn ensure_private_dir(path: &Path) -> Result<(), &'static str> {
    ensure_no_symlink_ancestors(path)?;
    match fs::symlink_metadata(path) {
        Ok(_) => validate_private_dir(path),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            host_files::create(path).map_err(|_| "unsafe_private_directory")
        }
        Err(_) => Err("unsafe_private_directory"),
    }
}

fn open_private_file(path: &Path) -> Result<File, &'static str> {
    ensure_no_symlink_ancestors(path).map_err(|_| "unsafe_private_file")?;
    let before = fs::symlink_metadata(path).map_err(|_| "unsafe_private_file")?;
    let euid = geteuid().as_raw();
    if !before.is_file()
        || before.file_type().is_symlink()
        || before.uid() != euid
        || before.mode() & 0o077 != 0
        || before.nlink() != 1
    {
        return Err("unsafe_private_file");
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .map_err(|_| "unsafe_private_file")?;
    let opened = file.metadata().map_err(|_| "unsafe_private_file")?;
    if !opened.is_file()
        || opened.uid() != euid
        || opened.mode() & 0o077 != 0
        || opened.nlink() != 1
        || opened.dev() != before.dev()
        || opened.ino() != before.ino()
    {
        return Err("unsafe_private_file");
    }
    Ok(file)
}

pub(super) fn acquire_exclusive_lock(
    path: &Path,
    require_private_parent: bool,
    wait_timeout: Duration,
) -> Result<File, &'static str> {
    let parent = path.parent().ok_or("unsafe_maintenance_lock")?;
    ensure_no_symlink_ancestors(path).map_err(|_| {
        if require_private_parent {
            "unsafe_maintenance_lock"
        } else {
            "unsafe_global_lock_directory"
        }
    })?;
    if require_private_parent {
        ensure_private_dir(parent).map_err(|_| "unsafe_maintenance_lock")?;
    } else if !host_files::no_symlink_path(parent) || !parent.is_dir() {
        return Err("unsafe_global_lock_directory");
    }
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|_| "unsafe_maintenance_lock")?;
    let state = file.metadata().map_err(|_| "unsafe_maintenance_lock")?;
    if !state.is_file() || state.uid() != geteuid().as_raw() || state.nlink() != 1 {
        return Err("unsafe_maintenance_lock");
    }
    file.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|_| "unsafe_maintenance_lock")?;
    let deadline = Instant::now() + wait_timeout;
    loop {
        match flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => return Ok(file),
            Err(rustix::io::Errno::WOULDBLOCK) => {
                let now = Instant::now();
                if now >= deadline {
                    return Err("coordinated_maintenance_lock_busy");
                }
                let remaining = deadline.saturating_duration_since(now);
                std::thread::sleep(remaining.min(Duration::from_secs(2)));
            }
            Err(_) => return Err("unsafe_maintenance_lock"),
        }
    }
}

pub(crate) fn check_free_space_bytes(
    free_bytes: u64,
    required_bytes: u64,
    reserve_bytes: u64,
) -> Result<u64, &'static str> {
    let total_required = required_bytes
        .checked_add(reserve_bytes)
        .ok_or("disk_reserve_reached")?;
    free_bytes
        .checked_sub(total_required)
        .ok_or("disk_reserve_reached")
}

pub(crate) fn free_bytes_at(path: &Path) -> Result<u64, &'static str> {
    if !host_files::no_symlink_path(path) || !path.is_dir() {
        return Err("unsafe_private_directory");
    }
    let stats = statvfs(path).map_err(|_| "disk_reserve_reached")?;
    let block_size = if stats.f_frsize > 0 {
        stats.f_frsize
    } else {
        stats.f_bsize
    };
    let free = u128::from(stats.f_bavail).saturating_mul(u128::from(block_size));
    Ok(u64::try_from(free).unwrap_or(u64::MAX))
}

fn check_free_space(
    path: &Path,
    required_bytes: u64,
    reserve_bytes: u64,
) -> Result<u64, &'static str> {
    check_free_space_bytes(free_bytes_at(path)?, required_bytes, reserve_bytes)
}

pub(crate) fn validate_age_recipient(recipient: &str) -> Result<&str, &'static str> {
    let trimmed = recipient.trim();
    let Some(body) = trimmed.strip_prefix("age1") else {
        return Err("invalid_public_age_recipient");
    };
    if body.len() != 58
        || !body
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte.is_ascii_lowercase())
    {
        return Err("invalid_public_age_recipient");
    }
    Ok(trimmed)
}

fn read_recipient_file(path: &Path) -> Result<String, &'static str> {
    let mut file = open_private_file(path)?;
    let meta = file.metadata().map_err(|_| "unsafe_private_file")?;
    if meta.len() > MAX_RECIPIENT_FILE_BYTES {
        return Err("invalid_public_age_recipient");
    }
    let mut content = String::new();
    (&mut file)
        .take(MAX_RECIPIENT_FILE_BYTES + 1)
        .read_to_string(&mut content)
        .map_err(|_| "invalid_public_age_recipient")?;
    if content.len() as u64 > MAX_RECIPIENT_FILE_BYTES {
        return Err("invalid_public_age_recipient");
    }
    Ok(validate_age_recipient(&content)?.to_owned())
}

pub(crate) fn verify_capture_plan_with_digest(
    payload: &[u8],
    expected_sha256: &str,
) -> Result<BTreeMap<String, String>, &'static str> {
    if payload.len() > MAX_PLAN_BYTES {
        return Err("unsafe_capture_plan");
    }
    if sha256_hex(payload) != expected_sha256 {
        return Err("capture_plan_integrity_failed");
    }
    let parsed: Value = serde_json::from_slice(payload).map_err(|_| "invalid_capture_plan")?;
    let mut object = match parsed {
        Value::Object(map) => map,
        _ => return Err("invalid_capture_plan"),
    };
    object.remove("preflight");
    object.remove("updater");
    let expected: BTreeSet<&str> = REQUIRED_PLAN_KEYS.into_iter().collect();
    if object.len() != expected.len() {
        return Err("invalid_capture_plan");
    }
    let mut queries = BTreeMap::new();
    for key in REQUIRED_PLAN_KEYS {
        let value = object
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
            .ok_or("invalid_capture_plan")?;
        queries.insert(key.to_owned(), value.to_owned());
    }
    Ok(queries)
}

pub(crate) fn verify_capture_plan_bytes(
    payload: &[u8],
) -> Result<BTreeMap<String, String>, &'static str> {
    verify_capture_plan_with_digest(payload, PLAN_SHA256)
}

pub(crate) fn load_capture_plan(path: &Path) -> Result<BTreeMap<String, String>, &'static str> {
    ensure_no_symlink_ancestors(path).map_err(|_| "unsafe_capture_plan")?;
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .map_err(|_| "capture_plan_unavailable")?;
    let info = file.metadata().map_err(|_| "unsafe_capture_plan")?;
    if !info.is_file() || info.len() > MAX_PLAN_BYTES as u64 {
        return Err("unsafe_capture_plan");
    }
    let mut bytes = Vec::with_capacity(usize::try_from(info.len()).unwrap_or(0));
    (&mut file)
        .take((MAX_PLAN_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "capture_plan_unavailable")?;
    verify_capture_plan_bytes(&bytes)
}

pub(crate) fn validate_part_name(name: &str) -> bool {
    if matches!(
        name,
        "catalog.json.age" | "globals.sql.age" | "files.tar.gz.age"
    ) {
        return true;
    }
    let Some(rest) = name.strip_prefix("database-") else {
        return false;
    };
    let Some(digits) = rest.strip_suffix(".dump.age") else {
        return false;
    };
    digits.len() == 3 && digits.bytes().all(|b| b.is_ascii_digit())
}

pub(crate) fn validate_manifest_value(
    manifest: &Value,
) -> Result<BTreeMap<String, PartMetadata>, &'static str> {
    let obj = manifest.as_object().ok_or("incomplete_backup_set")?;
    if obj.get("format").and_then(Value::as_str) != Some(FORMAT)
        || obj.get("status").and_then(Value::as_str) != Some("complete")
    {
        return Err("incomplete_backup_set");
    }
    let parts_obj = obj
        .get("parts")
        .and_then(Value::as_object)
        .ok_or("missing_backup_parts")?;
    for required in ["catalog.json.age", "globals.sql.age", "files.tar.gz.age"] {
        if !parts_obj.contains_key(required) {
            return Err("missing_backup_parts");
        }
    }
    let mut db_parts: Vec<&str> = parts_obj
        .keys()
        .map(String::as_str)
        .filter(|name| name.starts_with("database-"))
        .collect();
    db_parts.sort_unstable();
    let expected_db_names: Vec<String> = (0..db_parts.len())
        .map(|index| format!("database-{index:03}.dump.age"))
        .collect();
    let db_count = obj
        .get("databaseCount")
        .and_then(Value::as_u64)
        .ok_or("missing_database_archives")?;
    if db_parts.len() < 2
        || db_count != db_parts.len() as u64
        || db_parts
            .iter()
            .zip(&expected_db_names)
            .any(|(actual, expected)| *actual != expected.as_str())
    {
        return Err("missing_database_archives");
    }

    let mut validated = BTreeMap::new();
    for (name, value) in parts_obj {
        if !validate_part_name(name) {
            return Err("unsafe_backup_part_name");
        }
        let item = value.as_object().ok_or("invalid_backup_part_metadata")?;
        let bytes = item
            .get("bytes")
            .and_then(Value::as_u64)
            .filter(|&len| len >= AGE_HEADER.len() as u64)
            .ok_or("invalid_backup_part_metadata")?;
        let sha256 = item
            .get("sha256")
            .and_then(Value::as_str)
            .filter(|hex| is_lower_hex(hex, 64))
            .ok_or("invalid_backup_part_metadata")?;
        validated.insert(
            name.clone(),
            PartMetadata {
                sha256: sha256.to_owned(),
                bytes,
            },
        );
    }
    Ok(validated)
}

pub(crate) fn read_backup_manifest(
    path: &Path,
) -> Result<(Value, BTreeMap<String, PartMetadata>), &'static str> {
    validate_private_dir(path).map_err(|_| "unsafe_backup_set")?;
    let manifest_path = path.join("manifest.json");
    let bytes = host_files::read(&manifest_path).map_err(|_| "unsafe_backup_set")?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("backup_manifest_too_large");
    }
    let manifest: Value = serde_json::from_slice(&bytes).map_err(|_| "invalid_backup_manifest")?;
    let parts = validate_manifest_value(&manifest)?;
    Ok((manifest, parts))
}

pub(crate) fn verify_ciphertext_file(
    path: &Path,
    expected: &PartMetadata,
) -> Result<(), &'static str> {
    let mut file = open_private_file(path)?;
    let opened = file.metadata().map_err(|_| "unsafe_private_file")?;
    if opened.len() != expected.bytes {
        return Err("ciphertext_checksum_mismatch");
    }
    let mut header = [0u8; 22];
    file.read_exact(&mut header)
        .map_err(|_| "invalid_ciphertext_header")?;
    if &header != AGE_HEADER {
        return Err("invalid_ciphertext_header");
    }
    let mut hasher = Sha256::new();
    hasher.update(header);
    let mut total = header.len() as u64;
    let mut buffer = vec![0u8; STREAM_BUFFER_BYTES];
    loop {
        let count = match file.read(&mut buffer) {
            Ok(count) => count,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err("ciphertext_checksum_mismatch"),
        };
        if count == 0 {
            break;
        }
        total = total
            .checked_add(count as u64)
            .ok_or("ciphertext_checksum_mismatch")?;
        hasher.update(&buffer[..count]);
    }
    let after = file.metadata().map_err(|_| "unsafe_private_file")?;
    if total != expected.bytes
        || opened.len() != after.len()
        || opened.mtime() != after.mtime()
        || opened.mtime_nsec() != after.mtime_nsec()
        || opened.ctime() != after.ctime()
        || opened.ctime_nsec() != after.ctime_nsec()
        || after.nlink() != 1
    {
        return Err("ciphertext_checksum_mismatch");
    }
    if encode_lower(&hasher.finalize()) != expected.sha256 {
        return Err("ciphertext_checksum_mismatch");
    }
    Ok(())
}

pub(crate) fn verify_complete(path: &Path) -> Result<Value, &'static str> {
    let (manifest, parts) = read_backup_manifest(path)?;
    for (name, metadata) in &parts {
        verify_ciphertext_file(&path.join(name), metadata)?;
    }
    Ok(manifest)
}

/// Validates the canonical timestamp-hex backup set directory name:
/// `YYYYMMDDTHHMMSSZ-<12 lowercase hex>`.
pub(crate) fn is_valid_backup_set_name(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 29
        && b[..8].iter().all(u8::is_ascii_digit)
        && b[8] == b'T'
        && b[9..15].iter().all(u8::is_ascii_digit)
        && b[15] == b'Z'
        && b[16] == b'-'
        && b[17..]
            .iter()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
}

fn backup_set_candidates(destination: &Path) -> Result<Vec<PathBuf>, &'static str> {
    let entries = fs::read_dir(destination).map_err(|_| "unsafe_backup_set")?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|_| "unsafe_backup_set")?;
        if let Ok(name) = entry.file_name().into_string()
            && is_valid_backup_set_name(&name)
        {
            paths.push(entry.path());
        }
    }
    paths.sort();
    Ok(paths)
}

pub(crate) fn retained_sets(destination: &Path) -> Result<Vec<PathBuf>, &'static str> {
    let mut valid = Vec::new();
    for path in backup_set_candidates(destination)? {
        if verify_complete(&path).is_ok() {
            valid.push(path);
        }
    }
    Ok(valid)
}

fn remove_verified_backup_set(path: &Path) -> Result<(), &'static str> {
    let before = fs::symlink_metadata(path).map_err(|_| "backup_retention_failed")?;
    if !before.is_dir() || before.file_type().is_symlink() {
        return Err("backup_retention_failed");
    }
    verify_complete(path)?;
    let after = fs::symlink_metadata(path).map_err(|_| "backup_retention_failed")?;
    if before.dev() != after.dev()
        || before.ino() != after.ino()
        || before.ctime() != after.ctime()
        || before.ctime_nsec() != after.ctime_nsec()
    {
        return Err("backup_retention_failed");
    }
    fs::remove_dir_all(path).map_err(|_| "backup_retention_failed")
}

pub(crate) fn make_room_with_probe<F>(
    destination: &Path,
    required_bytes: u64,
    reserve_bytes: u64,
    mut free_bytes: F,
) -> Result<(), &'static str>
where
    F: FnMut() -> Result<u64, &'static str>,
{
    let needed = required_bytes
        .checked_add(reserve_bytes)
        .ok_or("insufficient_disk_with_last_valid_backup_preserved")?;
    if free_bytes()? >= needed {
        return Ok(());
    }
    let mut valid = retained_sets(destination)?;
    while free_bytes()? < needed && valid.len() >= 2 {
        let oldest = valid.remove(0);
        remove_verified_backup_set(&oldest)?;
    }
    if free_bytes()? < needed {
        return Err("insufficient_disk_with_last_valid_backup_preserved");
    }
    Ok(())
}

pub(crate) fn prune_after_success_with_probe<F>(
    destination: &Path,
    retain: usize,
    reserve_bytes: u64,
    mut free_bytes: F,
) -> Result<(), &'static str>
where
    F: FnMut() -> Result<u64, &'static str>,
{
    if retain < 1 {
        return Err("invalid_retain_value");
    }
    let mut valid = retained_sets(destination)?;
    while valid.len() > retain || (free_bytes()? < reserve_bytes && valid.len() >= 2) {
        let oldest = valid.remove(0);
        remove_verified_backup_set(&oldest)?;
    }
    Ok(())
}

fn manifest_is_fresh(manifest: &Value, max_age_hours: u64) -> bool {
    let Some(completed_at) = manifest
        .get("completedAt")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<Timestamp>().ok())
    else {
        return false;
    };
    let now = Timestamp::now();
    if completed_at > now {
        return false;
    }
    let limit = i64::try_from(max_age_hours)
        .ok()
        .and_then(|h| h.checked_mul(3600))
        .map(SignedDuration::from_secs);
    limit.is_some_and(|max_age| completed_at.duration_until(now) <= max_age)
}

fn is_fresh(destination: &Path, max_age_hours: u64) -> bool {
    let Ok(mut candidates) = backup_set_candidates(destination) else {
        return false;
    };
    candidates.reverse();
    for path in candidates {
        if let Ok((manifest, _)) = read_backup_manifest(&path)
            && manifest_is_fresh(&manifest, max_age_hours)
            && verify_complete(&path)
                .is_ok_and(|verified| manifest_is_fresh(&verified, max_age_hours))
        {
            return true;
        }
    }
    false
}

fn validate_database_name(database: &str) -> Result<(), &'static str> {
    if database.is_empty()
        || database.len() > 63
        || database.contains('=')
        || database.starts_with("postgres://")
        || database.starts_with("postgresql://")
        || database.bytes().any(|b| b < 32)
    {
        return Err("invalid_capture_database");
    }
    Ok(())
}

fn pg_dumpall_roles_args(db_container: &str) -> Vec<String> {
    vec![
        "exec".to_owned(),
        db_container.to_owned(),
        "pg_dumpall".to_owned(),
        "-U".to_owned(),
        "supabase_admin".to_owned(),
        "--roles-only".to_owned(),
    ]
}

fn pg_dump_db_args(db_container: &str, database: &str) -> Vec<String> {
    vec![
        "exec".to_owned(),
        db_container.to_owned(),
        "pg_dump".to_owned(),
        "-U".to_owned(),
        "supabase_admin".to_owned(),
        "-d".to_owned(),
        database.to_owned(),
        "--format=custom".to_owned(),
        "--no-password".to_owned(),
    ]
}

fn age_encrypt_args(recipient_file: &Path) -> Vec<OsString> {
    vec![
        OsString::from("--encrypt"),
        OsString::from("-R"),
        recipient_file.as_os_str().to_owned(),
    ]
}

fn tar_archive_args(config: &CompleteBackupConfig, roots: &[PathBuf]) -> Vec<String> {
    let mut args = vec![
        "--create".to_owned(),
        "--gzip".to_owned(),
        "--file=-".to_owned(),
        "--exclude=*.agekey".to_owned(),
    ];
    args.push(format!("--exclude={}", config.destination.display()));
    for subdir in [
        "update-backups",
        "complete-backups",
        "staging",
        "rollback",
        "release-cache",
    ] {
        args.push(format!(
            "--exclude={}",
            config.root.join("private").join(subdir).display()
        ));
    }
    for ext in ["*.age", "*.tar", "*.tgz", "*.zip"] {
        args.push(format!(
            "--exclude={}/{}",
            config.root.join("private").display(),
            ext
        ));
    }
    for subdir in [".git", ".local", "node_modules"] {
        args.push(format!(
            "--exclude={}",
            config.root.join("source").join(subdir).display()
        ));
    }
    for subdir in [".cache", ".npm", ".cargo", ".rustup"] {
        args.push(format!("--exclude=/root/{subdir}"));
    }
    args.push("--".to_owned());
    for root in roots {
        args.push(root.to_string_lossy().into_owned());
    }
    args
}

fn create_partial_output(path: &Path) -> Result<File, &'static str> {
    ensure_no_symlink_ancestors(path).map_err(|_| "unsafe_backup_part_path")?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .map_err(|_| "unsafe_backup_part_path")
}

async fn drain_bounded_stderr(stderr: Option<tokio::process::ChildStderr>) {
    let Some(mut err_stream) = stderr else {
        return;
    };
    let mut buf = [0u8; 4096];
    loop {
        match err_stream.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

async fn pump_age_output(
    age_stdout: &mut tokio::process::ChildStdout,
    output: &mut TokioFile,
    parent: &Path,
    reserve_bytes: u64,
) -> Result<(String, u64), &'static str> {
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut header_buf = Vec::with_capacity(AGE_HEADER.len());
    let mut bytes_since_check = 0u64;
    let mut buffer = vec![0u8; STREAM_BUFFER_BYTES];
    loop {
        let count = age_stdout
            .read(&mut buffer)
            .await
            .map_err(|_| "age_encryption_failed")?;
        if count == 0 {
            break;
        }
        let chunk = &buffer[..count];
        if header_buf.len() < AGE_HEADER.len() {
            let need = AGE_HEADER.len() - header_buf.len();
            let take = need.min(chunk.len());
            header_buf.extend_from_slice(&chunk[..take]);
            if header_buf.len() == AGE_HEADER.len() && header_buf.as_slice() != AGE_HEADER {
                return Err("invalid_ciphertext_header");
            }
        }
        let needed = count as u64;
        if total == 0 || bytes_since_check.saturating_add(needed) >= SPACE_CHECK_INTERVAL_BYTES {
            let dir = parent.to_path_buf();
            tokio::task::spawn_blocking(move || check_free_space(&dir, needed, reserve_bytes))
                .await
                .map_err(|_| "disk_reserve_reached")??;
            bytes_since_check = 0;
        } else {
            bytes_since_check = bytes_since_check.saturating_add(needed);
        }
        output
            .write_all(chunk)
            .await
            .map_err(|_| "encryption_stream_failed")?;
        hash.update(chunk);
        total = total
            .checked_add(needed)
            .ok_or("encryption_stream_failed")?;
    }
    if header_buf.as_slice() != AGE_HEADER {
        return Err("invalid_ciphertext_header");
    }
    Ok((encode_lower(&hash.finalize()), total))
}

async fn kill_and_reap(child: &mut Child) {
    let _ = child.kill().await;
    let _ = child.wait().await;
}

async fn finalize_partial(
    output: &mut TokioFile,
    partial: &Path,
    final_path: &Path,
    reserve_bytes: u64,
) -> Result<(), &'static str> {
    let parent = final_path
        .parent()
        .ok_or("unsafe_backup_part_path")?
        .to_path_buf();
    output.flush().await.map_err(|_| "age_encryption_failed")?;
    output
        .sync_all()
        .await
        .map_err(|_| "age_encryption_failed")?;
    let check_dir = parent.clone();
    tokio::task::spawn_blocking(move || check_free_space(&check_dir, 0, reserve_bytes))
        .await
        .map_err(|_| "disk_reserve_reached")??;
    fs::rename(partial, final_path).map_err(|_| "age_encryption_failed")?;
    Ok(())
}

async fn encrypt_stream_bytes(
    input: &[u8],
    target: EncryptTarget<'_>,
) -> Result<EncryptedStats, &'static str> {
    let partial = PathBuf::from(format!("{}.partial", target.out_path.display()));
    let partial_create = partial.clone();
    let mut output = TokioFile::from_std(
        tokio::task::spawn_blocking(move || create_partial_output(&partial_create))
            .await
            .map_err(|_| "unsafe_backup_part_path")??,
    );
    let mut age = match Command::new(target.age_bin)
        .args(age_encrypt_args(target.recipient_file))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(_) => {
            drop(output);
            let _ = fs::remove_file(&partial);
            return Err("age_unavailable");
        }
    };
    let parent = target.out_path.parent().ok_or("unsafe_backup_part_path")?;
    let result = timeout(Duration::from_secs(STREAM_TIMEOUT_SECS), async {
        let mut age_in = age.stdin.take().ok_or("age_encryption_failed")?;
        let mut age_out = age.stdout.take().ok_or("age_encryption_failed")?;
        let age_err = age.stderr.take();
        let plain_hash = sha256_hex(input);
        let plain_bytes = input.len() as u64;
        let write_fut = async move {
            age_in
                .write_all(input)
                .await
                .map_err(|_| "encryption_stream_failed")?;
            drop(age_in);
            Ok::<(), &'static str>(())
        };
        let read_fut = pump_age_output(&mut age_out, &mut output, parent, target.reserve_bytes);
        let err_fut = async move {
            drain_bounded_stderr(age_err).await;
            Ok::<(), &'static str>(())
        };
        let (_, (cipher_sha, cipher_bytes), _) = tokio::try_join!(write_fut, read_fut, err_fut)?;
        let status = age.wait().await.map_err(|_| "age_encryption_failed")?;
        if !status.success() {
            return Err("age_encryption_failed");
        }
        finalize_partial(&mut output, &partial, target.out_path, target.reserve_bytes).await?;
        Ok(EncryptedStats {
            sha256: cipher_sha,
            bytes: cipher_bytes,
            plaintext_sha256: plain_hash,
            plaintext_bytes: plain_bytes,
        })
    })
    .await
    .unwrap_or(Err("age_encryption_failed"));
    if result.is_err() {
        kill_and_reap(&mut age).await;
        let _ = fs::remove_file(&partial);
    }
    result
}

async fn encrypt_command_stream(
    producer_bin: &str,
    producer_args: &[String],
    target: EncryptTarget<'_>,
) -> Result<EncryptedStats, &'static str> {
    let partial = PathBuf::from(format!("{}.partial", target.out_path.display()));
    let partial_create = partial.clone();
    let mut output = TokioFile::from_std(
        tokio::task::spawn_blocking(move || create_partial_output(&partial_create))
            .await
            .map_err(|_| "unsafe_backup_part_path")??,
    );
    let mut producer = match Command::new(producer_bin)
        .args(producer_args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(_) => {
            drop(output);
            let _ = fs::remove_file(&partial);
            return Err("backup_producer_failed");
        }
    };
    let mut age = match Command::new(target.age_bin)
        .args(age_encrypt_args(target.recipient_file))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(_) => {
            kill_and_reap(&mut producer).await;
            drop(output);
            let _ = fs::remove_file(&partial);
            return Err("age_unavailable");
        }
    };
    let parent = target.out_path.parent().ok_or("unsafe_backup_part_path")?;
    let result = timeout(Duration::from_secs(STREAM_TIMEOUT_SECS), async {
        let mut prod_out = producer.stdout.take().ok_or("backup_producer_failed")?;
        let mut age_in = age.stdin.take().ok_or("age_encryption_failed")?;
        let mut age_out = age.stdout.take().ok_or("age_encryption_failed")?;
        let age_err = age.stderr.take();
        let pipe_fut = async move {
            let mut plain_hash = Sha256::new();
            let mut plain_bytes = 0u64;
            let mut buffer = vec![0u8; STREAM_BUFFER_BYTES];
            loop {
                let count = prod_out
                    .read(&mut buffer)
                    .await
                    .map_err(|_| "backup_producer_failed")?;
                if count == 0 {
                    break;
                }
                age_in
                    .write_all(&buffer[..count])
                    .await
                    .map_err(|_| "encryption_stream_failed")?;
                plain_hash.update(&buffer[..count]);
                plain_bytes = plain_bytes
                    .checked_add(count as u64)
                    .ok_or("encryption_stream_failed")?;
            }
            drop(age_in);
            Ok::<(String, u64), &'static str>((encode_lower(&plain_hash.finalize()), plain_bytes))
        };
        let read_fut = pump_age_output(&mut age_out, &mut output, parent, target.reserve_bytes);
        let err_fut = async move {
            drain_bounded_stderr(age_err).await;
            Ok::<(), &'static str>(())
        };
        let ((plain_sha, plain_bytes), (cipher_sha, cipher_bytes), _) =
            tokio::try_join!(pipe_fut, read_fut, err_fut)?;
        let prod_status = producer
            .wait()
            .await
            .map_err(|_| "backup_producer_failed")?;
        let age_status = age.wait().await.map_err(|_| "age_encryption_failed")?;
        if !prod_status.success() {
            return Err("backup_producer_failed");
        }
        if !age_status.success() {
            return Err("age_encryption_failed");
        }
        finalize_partial(&mut output, &partial, target.out_path, target.reserve_bytes).await?;
        Ok(EncryptedStats {
            sha256: cipher_sha,
            bytes: cipher_bytes,
            plaintext_sha256: plain_sha,
            plaintext_bytes: plain_bytes,
        })
    })
    .await
    .unwrap_or(Err("age_encryption_failed"));
    if result.is_err() {
        kill_and_reap(&mut producer).await;
        kill_and_reap(&mut age).await;
        let _ = fs::remove_file(&partial);
    }
    result
}

async fn run_command_stdout(
    program: &str,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
    env_vars: &[(&str, &str)],
    err_code: &'static str,
) -> Result<Vec<u8>, &'static str> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(if stdin_bytes.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .kill_on_drop(true);
    for (k, v) in env_vars {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().map_err(|_| err_code)?;
    let result = timeout(Duration::from_secs(COMMAND_TIMEOUT_SECS), async {
        if let Some(payload) = stdin_bytes {
            let mut stdin = child.stdin.take().ok_or(err_code)?;
            stdin.write_all(payload).await.map_err(|_| err_code)?;
            drop(stdin);
        }
        let mut stdout = child.stdout.take().ok_or(err_code)?;
        let mut out = Vec::new();
        (&mut stdout)
            .take((MAX_COMMAND_STDOUT_BYTES + 1) as u64)
            .read_to_end(&mut out)
            .await
            .map_err(|_| err_code)?;
        if out.len() > MAX_COMMAND_STDOUT_BYTES {
            return Err(err_code);
        }
        let status = child.wait().await.map_err(|_| err_code)?;
        if !status.success() {
            return Err(err_code);
        }
        Ok(out)
    })
    .await
    .unwrap_or(Err(err_code));
    if result.is_err() {
        kill_and_reap(&mut child).await;
    }
    result
}

impl BackupRunState {
    async fn query_scalar(&self, operation: &str, database: &str) -> Result<String, &'static str> {
        let query = self
            .queries
            .get(operation)
            .ok_or("unknown_capture_operation")?;
        validate_database_name(database)?;
        let bytes = run_command_stdout(
            "docker",
            &[
                "exec",
                "-i",
                "-e",
                "PGOPTIONS=-c default_transaction_read_only=on",
                DB_CONTAINER,
                "psql",
                "-U",
                "supabase_admin",
                "-d",
                database,
                "-X",
                "-qAt",
                "-v",
                "ON_ERROR_STOP=1",
            ],
            Some(query.as_bytes()),
            &[],
            "command_failed_docker",
        )
        .await?;
        let text = String::from_utf8(bytes).map_err(|_| "invalid_capture_response")?;
        Ok(text.trim().to_owned())
    }

    async fn query_rows(&self, operation: &str) -> Result<Vec<Value>, &'static str> {
        let output = self.query_scalar(operation, "postgres").await?;
        if output.is_empty() {
            return Ok(Vec::new());
        }
        let mut rows = Vec::new();
        for line in output.split('\n') {
            let value: Value =
                serde_json::from_str(line).map_err(|_| "invalid_capture_response")?;
            if !value.is_object() {
                return Err("invalid_capture_response");
            }
            rows.push(value);
        }
        Ok(rows)
    }

    fn native_compose_active(&self, rows: &[Value]) -> Result<bool, &'static str> {
        let build_path = self
            .config
            .root
            .join("source/deploy/hostinger/rust/build.json");
        match fs::symlink_metadata(&build_path) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
            Ok(meta) if !meta.file_type().is_symlink() && meta.is_file() && meta.len() <= 16384 => {
            }
            _ => return Err("invalid_native_compose_build_identity"),
        }
        let build_bytes =
            fs::read(&build_path).map_err(|_| "invalid_native_compose_build_identity")?;
        let build: Value = serde_json::from_slice(&build_bytes)
            .map_err(|_| "invalid_native_compose_build_identity")?;
        let schema_version = build
            .get("schemaVersion")
            .and_then(Value::as_u64)
            .ok_or("invalid_native_compose_build_identity")?;
        if schema_version != 5 {
            return Ok(false);
        }
        let env_path = self.config.root.join("private/selfhost.env");
        let meta =
            fs::symlink_metadata(&env_path).map_err(|_| "native_compose_handoff_not_active")?;
        if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 1024 * 1024 {
            return Err("native_compose_handoff_not_active");
        }
        let env_text =
            fs::read_to_string(&env_path).map_err(|_| "native_compose_handoff_not_active")?;
        let required = [
            "PORTAL_RUST_NO_EDGE",
            "PORTAL_RUST_REMOVAL_WORKER",
            "PORTAL_RUST_REMOVAL_ACCOUNT",
        ];
        let mut values = BTreeMap::new();
        for line in env_text.lines() {
            if line.is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let Some((name, raw)) = line.split_once('=') else {
                continue;
            };
            if !required.contains(&name) {
                continue;
            }
            let stripped = raw
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                .unwrap_or(raw);
            if values.insert(name, stripped).is_some() {
                return Err("native_compose_handoff_not_active");
            }
        }
        let has_relay = rows.iter().any(|row| {
            row.pointer("/Config/Labels/com.docker.compose.service")
                .and_then(Value::as_str)
                == Some("mail-relay")
        });
        if build.get("composeOwner").and_then(Value::as_str) != Some("native-compose-v1")
            || required.iter().any(|key| values.get(key) != Some(&"1"))
            || !has_relay
        {
            return Err("native_compose_handoff_not_active");
        }
        Ok(true)
    }

    async fn inspect_services(&mut self) -> Result<String, &'static str> {
        let backend_services: BTreeSet<&str> = [
            "db",
            "auth",
            "rest",
            "realtime",
            "storage",
            "functions",
            "api-gw",
            "mailpit",
        ]
        .into_iter()
        .collect();
        let web_services: BTreeSet<&str> = ["web"].into_iter().collect();
        let mut containers = Vec::new();
        for (project, mut expected) in [
            (BACKEND_PROJECT, backend_services),
            (WEB_PROJECT, web_services),
        ] {
            let filter = format!("label=com.docker.compose.project={project}");
            let names_raw = run_command_stdout(
                "docker",
                &["ps", "-a", "--filter", &filter, "--format", "{{.Names}}"],
                None,
                &[],
                "command_failed_docker",
            )
            .await?;
            let names_text =
                String::from_utf8(names_raw).map_err(|_| "unreviewed_service_inventory")?;
            let names: Vec<&str> = names_text.lines().filter(|l| !l.is_empty()).collect();
            let rows: Vec<Value> = if names.is_empty() {
                Vec::new()
            } else {
                let mut args = vec!["inspect"];
                args.extend(&names);
                let inspected =
                    run_command_stdout("docker", &args, None, &[], "command_failed_docker").await?;
                serde_json::from_slice(&inspected).map_err(|_| "unreviewed_service_inventory")?
            };
            let mut actual = BTreeSet::new();
            for row in &rows {
                let svc = row
                    .pointer("/Config/Labels/com.docker.compose.service")
                    .and_then(Value::as_str)
                    .ok_or("unreviewed_service_inventory")?;
                actual.insert(svc);
            }
            if project == BACKEND_PROJECT {
                if actual.contains("mail-relay") {
                    let compose_path = self
                        .config
                        .root
                        .join("source/deploy/hostinger/selfhost/compose.yml");
                    if let Ok(meta) = fs::symlink_metadata(&compose_path)
                        && meta.is_file()
                        && !meta.file_type().is_symlink()
                        && let Ok(text) = fs::read_to_string(&compose_path)
                        && text.lines().any(|line| line.trim_end() == "  mail-relay:")
                    {
                        expected.insert("mail-relay");
                    }
                }
                if self.native_compose_active(&rows)? {
                    expected.remove("functions");
                    expected.insert("mail-relay");
                    expected.insert("removal-auth");
                    self.native_compose = true;
                }
            }
            if actual != expected || rows.len() != expected.len() {
                return Err("unreviewed_service_inventory");
            }
            containers.extend(rows);
        }
        let db = containers
            .iter()
            .find(|row| row.get("Name").and_then(Value::as_str) == Some("/luminovia-supabase-db-1"))
            .ok_or("database_not_running_on_immutable_image")?;
        let image = db
            .pointer("/Config/Image")
            .and_then(Value::as_str)
            .ok_or("database_not_running_on_immutable_image")?;
        let running = db
            .pointer("/State/Running")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !is_immutable_postgres_image(image) || !running {
            return Err("database_not_running_on_immutable_image");
        }
        let image_owned = image.to_owned();
        self.containers = containers;
        Ok(image_owned)
    }

    fn collect_paths(&self) -> Result<CollectedPaths, &'static str> {
        let mut roots = Vec::new();
        for name in [
            "source",
            "www",
            "private",
            "control",
            "data/storage",
            "data/mailpit",
        ] {
            roots.push(self.config.root.join(name));
        }
        for name in ["postgresql.auto.conf", "pg_hba.conf", "pg_ident.conf"] {
            let candidate = self.config.root.join("data/postgres").join(name);
            if let Ok(meta) = fs::symlink_metadata(&candidate)
                && !meta.file_type().is_symlink()
            {
                roots.push(candidate);
            }
        }
        for host_rel in [
            "etc",
            "root",
            "home",
            "usr/local",
            "var/spool",
            "var/mail",
            "var/lib/systemd",
        ] {
            let candidate = Path::new("/").join(host_rel);
            if candidate.exists() {
                roots.push(candidate);
            }
        }
        let mut volumes = Vec::new();
        let mut excluded = Vec::new();
        for row in &self.containers {
            let Some(mounts) = row.get("Mounts").and_then(Value::as_array) else {
                continue;
            };
            for mount in mounts {
                let kind = mount.get("Type").and_then(Value::as_str).unwrap_or("");
                let dest = mount
                    .get("Destination")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let source = mount.get("Source").and_then(Value::as_str).unwrap_or("");
                if kind == "volume" {
                    if REBUILDABLE_VOLUMES.contains(&dest) {
                        excluded.push(json!({
                            "volume": mount.get("Name").and_then(Value::as_str).unwrap_or(""),
                            "destination": dest,
                            "reason": "Reconstructible dependency/signature cache; pull pinned image and refresh signatures before accepting uploads.",
                        }));
                    } else {
                        if !is_safe_docker_volume_source(source) {
                            return Err("unsafe_named_volume_source");
                        }
                        roots.push(PathBuf::from(source));
                        volumes.push(json!({
                            "name": mount.get("Name").and_then(Value::as_str).unwrap_or(""),
                            "source": source,
                            "destination": dest,
                            "container": row.get("Name").and_then(Value::as_str).unwrap_or(""),
                        }));
                    }
                } else if mount.get("RW").and_then(Value::as_bool) == Some(true) {
                    let source_path = Path::new(source);
                    if self.native_compose && kind == "bind" {
                        let service = row
                            .pointer("/Config/Labels/com.docker.compose.service")
                            .and_then(Value::as_str);
                        let project = row
                            .pointer("/Config/Labels/com.docker.compose.project")
                            .and_then(Value::as_str);
                        let is_socket = project == Some(BACKEND_PROJECT)
                            && matches!(
                                (service, source, dest),
                                (
                                    Some("db"),
                                    "/run/luminovia-postgres/socket",
                                    "/run/luminovia-postgres"
                                ) | (
                                    Some("removal-auth"),
                                    "/run/luminovia-removal-auth",
                                    "/run/luminovia-removal-auth"
                                )
                            )
                            && source_path.is_dir()
                            && fs::canonicalize(source_path).ok().as_deref() == Some(source_path);
                        if is_socket {
                            continue;
                        }
                    }
                    if !source_path.starts_with(&self.config.root) {
                        return Err("uncovered_writable_bind_mount");
                    }
                }
            }
        }
        for path in &roots {
            match fs::symlink_metadata(path) {
                Ok(meta) if !meta.file_type().is_symlink() => {}
                _ => return Err("missing_or_symlinked_recovery_root"),
            }
        }
        roots.sort();
        roots.dedup();
        Ok((roots, volumes, excluded))
    }

    async fn database_inventory(&self) -> Result<(Vec<Map<String, Value>>, u64), &'static str> {
        let rows = self.query_rows("databases").await?;
        let mut names = BTreeSet::new();
        let mut databases = Vec::new();
        let mut total = 0u64;
        for row in rows {
            let mut map = match row {
                Value::Object(map) => map,
                _ => return Err("invalid_capture_response"),
            };
            let name = map
                .get("name")
                .and_then(Value::as_str)
                .ok_or("invalid_capture_database")?
                .to_owned();
            validate_database_name(&name)?;
            if !names.insert(name) {
                return Err("duplicate_capture_database");
            }
            let size = map
                .remove("sizeBytes")
                .and_then(|v| v.as_u64())
                .ok_or("invalid_capture_database_size")?;
            total = total
                .checked_add(size)
                .ok_or("invalid_capture_database_size")?;
            databases.push(map);
        }
        for required in ["postgres", "_supabase", "template1"] {
            if !names.contains(required) {
                return Err("required_databases_missing");
            }
        }
        Ok((databases, total))
    }

    async fn quiesce(&mut self) -> Result<(), &'static str> {
        ensure_no_symlink_ancestors(&self.maintenance).map_err(|_| "maintenance_already_active")?;
        if fs::symlink_metadata(&self.maintenance).is_ok() {
            return Err("maintenance_already_active");
        }
        let mut marker = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&self.maintenance)
            .map_err(|_| "maintenance_already_active")?;
        use std::io::Write;
        marker
            .write_all(b"Daily encrypted recovery backup.\n")
            .map_err(|_| "maintenance_already_active")?;
        marker
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|_| "maintenance_already_active")?;
        self.flag_owned = true;

        let mut ordered = self.containers.clone();
        ordered.sort_by_key(|row| {
            row.get("Name").and_then(Value::as_str) == Some("/luminovia-portal-web-1")
        });
        for row in ordered {
            let full_name = row.get("Name").and_then(Value::as_str).unwrap_or("");
            let running = row
                .pointer("/State/Running")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if running
                && full_name != format!("/{DB_CONTAINER}")
                && full_name != format!("/{GATEWAY_CONTAINER}")
                && let Some(name) = full_name.strip_prefix('/')
            {
                self.stopped.push(name.to_owned());
                run_command_stdout(
                    "docker",
                    &["stop", "--time", "45", name],
                    None,
                    &[],
                    "command_failed_docker",
                )
                .await?;
            }
        }
        let clients = self.query_rows("clients").await?;
        if !clients.is_empty() {
            return Err("database_clients_remain_after_quiescence");
        }
        Ok(())
    }

    async fn resume(&mut self) -> Result<(), &'static str> {
        let mut failed = false;
        for service in RESUME_ORDER {
            let suffix = format!("-{service}-1");
            if let Some(name) = self.stopped.iter().find(|n| {
                n.ends_with(&suffix) && !(service == "auth" && n.ends_with("-removal-auth-1"))
            }) && run_command_stdout(
                "docker",
                &["start", name],
                None,
                &[],
                "command_failed_docker",
            )
            .await
            .is_err()
            {
                failed = true;
            }
        }
        let deadline = Instant::now() + Duration::from_secs(300);
        while !self.stopped.is_empty() && !failed {
            let mut args = vec!["inspect"];
            args.extend(self.stopped.iter().map(String::as_str));
            let Ok(raw) =
                run_command_stdout("docker", &args, None, &[], "command_failed_docker").await
            else {
                failed = true;
                break;
            };
            let Ok(rows) = serde_json::from_slice::<Vec<Value>>(&raw) else {
                failed = true;
                break;
            };
            let all_healthy = rows.iter().all(|row| {
                let running = row
                    .pointer("/State/Running")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let health = row
                    .pointer("/State/Health/Status")
                    .and_then(Value::as_str)
                    .unwrap_or("healthy");
                running && health == "healthy"
            });
            if all_healthy {
                break;
            }
            if Instant::now() > deadline {
                failed = true;
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        if failed {
            return Err("previously_running_services_failed_to_resume");
        }
        if self.flag_owned {
            let _ = fs::remove_file(&self.maintenance);
            self.flag_owned = false;
        }
        self.stopped.clear();
        Ok(())
    }
}

fn is_immutable_postgres_image(image: &str) -> bool {
    let Some(rest) = image.strip_prefix("supabase/postgres:") else {
        return false;
    };
    let Some((tag, digest)) = rest.split_once("@sha256:") else {
        return false;
    };
    !tag.is_empty()
        && tag.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && is_lower_hex(digest, 64)
}

fn is_safe_docker_volume_source(source: &str) -> bool {
    let Some(rest) = source.strip_prefix("/var/lib/docker/volumes/") else {
        return false;
    };
    let Some(name) = rest.strip_suffix("/_data") else {
        return false;
    };
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn fsync_dir(path: &Path) -> Result<(), &'static str> {
    File::open(path)
        .and_then(|dir| dir.sync_all())
        .map_err(|_| "directory_sync_failed")
}

async fn execute_backup(config: &CompleteBackupConfig) -> Result<Value, &'static str> {
    if !geteuid().is_root() {
        return Err("root_required_for_named_vps_backup");
    }
    let queries = load_capture_plan(&config.plan_path)?;
    let mut state = BackupRunState::new(config.clone(), queries);
    let _global_guard = acquire_exclusive_lock(
        &state.global_lock,
        false,
        Duration::from_secs(DEFAULT_LOCK_WAIT_SECS),
    )?;
    let _updater_guard = acquire_exclusive_lock(
        &state.updater_lock,
        true,
        Duration::from_secs(DEFAULT_LOCK_WAIT_SECS),
    )?;
    if fs::symlink_metadata(&state.reboot_pending).is_ok() {
        return Err("reboot_pending");
    }
    ensure_private_dir(&state.control)?;
    ensure_private_dir(&state.config.destination)?;
    let _recipient = read_recipient_file(&state.config.recipient_file)?;
    let image = state.inspect_services().await?;
    let (roots, volumes, excluded) = state.collect_paths()?;
    let (mut databases, database_bytes) = state.database_inventory().await?;
    if !state.query_rows("tablespaces").await?.is_empty() {
        return Err("custom_tablespaces_require_reviewed_coverage");
    }
    let estimate = database_bytes
        .saturating_mul(2)
        .saturating_add(16 * 1024 * 1024);
    let dest = state.config.destination.clone();
    let reserve = state.config.reserve_bytes;
    let free_dest = dest.clone();
    make_room_with_probe(&dest, estimate, reserve, move || free_bytes_at(&free_dest))?;

    let stamp = Timestamp::now().strftime("%Y%m%dT%H%M%SZ").to_string();
    let suffix = random_hex(6).map_err(|_| "random_unavailable")?;
    let name = format!("{stamp}-{suffix}");
    let partial = state.config.destination.join(format!("{name}.partial"));
    let final_dir = state.config.destination.join(&name);
    host_files::create(&partial).map_err(|_| "unsafe_backup_set")?;
    let started_at = Timestamp::now().to_string();

    let mut catalog = json!({
        "format": FORMAT,
        "startedAt": started_at,
        "image": image,
        "volumes": volumes,
        "excludedReconstructibleVolumes": excluded,
        "parts": {},
    });
    let mut part_records = Map::new();
    let capture_result: Result<(), &'static str> = async {
        state.quiesce().await?;
        let globals_stats = encrypt_command_stream(
            "docker",
            &pg_dumpall_roles_args(DB_CONTAINER),
            EncryptTarget {
                out_path: &partial.join("globals.sql.age"),
                recipient_file: &state.config.recipient_file,
                age_bin: "age",
                reserve_bytes: state.config.reserve_bytes,
            },
        )
        .await?;
        part_records.insert(
            "globals.sql.age".to_owned(),
            json!({
                "sha256": globals_stats.sha256,
                "bytes": globals_stats.bytes,
                "plaintextSha256": globals_stats.plaintext_sha256,
                "plaintextBytes": globals_stats.plaintext_bytes,
            }),
        );
        for (index, database) in databases.iter_mut().enumerate() {
            let db_name = database
                .get("name")
                .and_then(Value::as_str)
                .ok_or("invalid_capture_database")?
                .to_owned();
            let part_name = format!("database-{index:03}.dump.age");
            let before_summary = state.query_scalar("summary", &db_name).await?;
            let stats = encrypt_command_stream(
                "docker",
                &pg_dump_db_args(DB_CONTAINER, &db_name),
                EncryptTarget {
                    out_path: &partial.join(&part_name),
                    recipient_file: &state.config.recipient_file,
                    age_bin: "age",
                    reserve_bytes: state.config.reserve_bytes,
                },
            )
            .await?;
            let after_summary = state.query_scalar("summary", &db_name).await?;
            if before_summary != after_summary {
                return Err("database_changed_during_quiescent_backup");
            }
            database.insert("part".to_owned(), Value::String(part_name.clone()));
            part_records.insert(
                part_name,
                json!({
                    "sha256": stats.sha256,
                    "bytes": stats.bytes,
                    "plaintextSha256": stats.plaintext_sha256,
                    "plaintextBytes": stats.plaintext_bytes,
                }),
            );
        }
        let files_stats = encrypt_command_stream(
            "tar",
            &tar_archive_args(&state.config, &roots),
            EncryptTarget {
                out_path: &partial.join("files.tar.gz.age"),
                recipient_file: &state.config.recipient_file,
                age_bin: "age",
                reserve_bytes: state.config.reserve_bytes,
            },
        )
        .await?;
        part_records.insert(
            "files.tar.gz.age".to_owned(),
            json!({
                "sha256": files_stats.sha256,
                "bytes": files_stats.bytes,
                "plaintextSha256": files_stats.plaintext_sha256,
                "plaintextBytes": files_stats.plaintext_bytes,
            }),
        );
        Ok(())
    }
    .await;

    let resume_result = state.resume().await;
    if let Err(err) = capture_result.and(resume_result) {
        let _ = host_files::save(
            &state.status,
            &json!({
                "format": FORMAT,
                "status": "failed",
                "failedAt": Timestamp::now().to_string(),
                "errorCode": err,
                "manualRecoveryRequired": !state.stopped.is_empty(),
            }),
        );
        let _ = fs::remove_dir_all(&partial);
        return Err(err);
    }

    if let Some(obj) = catalog.as_object_mut() {
        obj.insert(
            "databases".to_owned(),
            Value::Array(databases.into_iter().map(Value::Object).collect()),
        );
        obj.insert("parts".to_owned(), Value::Object(part_records.clone()));
        obj.insert(
            "completedAt".to_owned(),
            Value::String(Timestamp::now().to_string()),
        );
        obj.insert(
            "quiescence".to_owned(),
            Value::String(
                "All previously-running application writers, Mailpit and Caddy stopped; PostgreSQL logical dumps only; unexpected database clients cause failure.".to_owned(),
            ),
        );
    }
    let catalog_bytes = serde_json::to_vec(&catalog).map_err(|_| "catalog_encode_failed")?;
    let catalog_stats = encrypt_stream_bytes(
        &catalog_bytes,
        EncryptTarget {
            out_path: &partial.join("catalog.json.age"),
            recipient_file: &state.config.recipient_file,
            age_bin: "age",
            reserve_bytes: state.config.reserve_bytes,
        },
    )
    .await
    .inspect_err(|_| {
        let _ = fs::remove_dir_all(&partial);
    })?;

    let mut manifest_parts = Map::new();
    for (part_name, item) in &part_records {
        manifest_parts.insert(
            part_name.clone(),
            json!({
                "sha256": item.get("sha256").cloned().unwrap_or(Value::Null),
                "bytes": item.get("bytes").cloned().unwrap_or(Value::Null),
            }),
        );
    }
    manifest_parts.insert(
        "catalog.json.age".to_owned(),
        json!({
            "sha256": catalog_stats.sha256,
            "bytes": catalog_stats.bytes,
        }),
    );
    let db_count = catalog
        .get("databases")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let manifest = json!({
        "format": FORMAT,
        "status": "complete",
        "startedAt": started_at,
        "completedAt": Timestamp::now().to_string(),
        "databaseCount": db_count,
        "parts": manifest_parts,
        "encryption": "age X25519; VPS public recipient only; identity retained separately off the VPS",
        "verification": "All age producers exited successfully and ciphertext SHA256/lengths verified. Actual decrypt+restore is a separate desktop drill, not a daily VPS claim.",
        "offSite": false,
    });
    host_files::save(&partial.join("manifest.json"), &manifest).inspect_err(|_| {
        let _ = fs::remove_dir_all(&partial);
    })?;
    verify_complete(&partial).inspect_err(|_| {
        let _ = fs::remove_dir_all(&partial);
    })?;
    fs::rename(&partial, &final_dir).map_err(|_| "backup_finalize_failed")?;
    fsync_dir(&state.config.destination)?;

    let prune_dest = state.config.destination.clone();
    prune_after_success_with_probe(
        &state.config.destination,
        state.config.retain,
        state.config.reserve_bytes,
        move || free_bytes_at(&prune_dest),
    )?;
    let ciphertext_bytes: u64 = manifest_parts
        .values()
        .filter_map(|item| item.get("bytes").and_then(Value::as_u64))
        .sum();
    let _ = host_files::save(
        &state.status,
        &json!({
            "format": FORMAT,
            "status": "complete",
            "lastSuccessAt": Timestamp::now().to_string(),
            "lastBackup": name,
            "ciphertextBytes": ciphertext_bytes,
            "manualRecoveryRequired": false,
            "offSite": false,
            "desktopDecryptRestoreVerified": false,
        }),
    );
    Ok(json!({
        "status": "complete",
        "backup": name,
        "parts": manifest_parts.len(),
        "offSite": false,
    }))
}

fn execute_dry_run(config: &CompleteBackupConfig) -> Result<Value, &'static str> {
    ensure_no_symlink_ancestors(&config.root)?;
    ensure_no_symlink_ancestors(&config.destination)?;
    ensure_no_symlink_ancestors(&config.recipient_file)?;
    let free_bytes = if config.destination.exists() {
        free_bytes_at(&config.destination)?
    } else if let Some(parent) = config
        .destination
        .ancestors()
        .find(|p| p.exists() && p.is_dir())
    {
        free_bytes_at(parent)?
    } else {
        return Err("unsafe_private_directory");
    };
    let headroom = check_free_space_bytes(free_bytes, 0, config.reserve_bytes)?;
    let plan_verified = if config.plan_path.exists() {
        let _ = load_capture_plan(&config.plan_path)?;
        true
    } else {
        false
    };
    let recipient_verified = if config.recipient_file.exists() {
        let _ = read_recipient_file(&config.recipient_file)?;
        true
    } else {
        false
    };
    Ok(json!({
        "status": "dry_run",
        "format": FORMAT,
        "root": config.root,
        "destination": config.destination,
        "retain": config.retain,
        "freeBytes": free_bytes,
        "reserveBytes": config.reserve_bytes,
        "headroomBytes": headroom,
        "planVerified": plan_verified,
        "recipientVerified": recipient_verified,
    }))
}

fn execute_verify_plan(config: &CompleteBackupConfig) -> Result<Value, &'static str> {
    let queries = load_capture_plan(&config.plan_path)?;
    let keys: Vec<&String> = queries.keys().collect();
    Ok(json!({
        "status": "plan_verified",
        "sha256": PLAN_SHA256,
        "keys": keys,
    }))
}

fn freshness_receipt(max_age_hours: u64) -> Value {
    json!({
        "status": "fresh_complete_backup",
        "maxAgeHours": max_age_hours,
        "decryptionPerformed": false,
    })
}

pub(crate) async fn run_strings(args: &[String]) -> Result<(), String> {
    let command = parse_args(args).map_err(str::to_owned)?;
    let output = match command {
        BackupCommand::Help => {
            println!("{USAGE}");
            return Ok(());
        }
        BackupCommand::Version => {
            println!("{FORMAT}");
            return Ok(());
        }
        BackupCommand::VerifyPlan(config) => execute_verify_plan(&config),
        BackupCommand::VerifyCiphertext(path) => {
            verify_complete(&path)?;
            Ok(json!({
                "status": "ciphertext_verified",
                "decryptionPerformed": false,
            }))
        }
        BackupCommand::CheckFresh {
            config,
            max_age_hours,
        } => {
            if is_fresh(&config.destination, max_age_hours) {
                Ok(freshness_receipt(max_age_hours))
            } else {
                Err("fresh_complete_backup_required")
            }
        }
        BackupCommand::EnsureFresh {
            config,
            max_age_hours,
        } => {
            if is_fresh(&config.destination, max_age_hours) {
                Ok(freshness_receipt(max_age_hours))
            } else if config.dry_run {
                execute_dry_run(&config)
            } else {
                execute_backup(&config).await
            }
        }
        BackupCommand::Run(config) => {
            if config.dry_run {
                execute_dry_run(&config)
            } else {
                execute_backup(&config).await
            }
        }
    }
    .map_err(str::to_owned)?;
    println!("{output}");
    Ok(())
}

pub(crate) async fn run(args: &[OsString]) -> Result<(), String> {
    let mut parsed = Vec::with_capacity(args.len());
    for arg in args {
        let value = arg
            .to_str()
            .ok_or_else(|| "invalid_utf8_argument".to_owned())?;
        parsed.push(value.to_owned());
    }
    run_strings(&parsed).await
}

pub(crate) async fn run_cli(args: &[String]) -> ExitCode {
    match run_strings(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(code) => {
            eprintln!("{}", json!({ "status": "failed", "errorCode": code }));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::fs::symlink;

    fn make_private_dir(path: &Path) {
        fs::create_dir_all(path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    fn write_private_file(path: &Path, bytes: &[u8]) {
        fs::write(path, bytes).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }

    fn create_valid_backup_set(parent: &Path, name: &str, payload_tag: &str) -> PathBuf {
        let dir = parent.join(name);
        make_private_dir(&dir);
        let mut parts = Map::new();
        for part_name in [
            "catalog.json.age",
            "globals.sql.age",
            "files.tar.gz.age",
            "database-000.dump.age",
            "database-001.dump.age",
        ] {
            let mut content = AGE_HEADER.to_vec();
            content.extend_from_slice(format!("{payload_tag}:{part_name}").as_bytes());
            write_private_file(&dir.join(part_name), &content);
            parts.insert(
                part_name.to_owned(),
                json!({
                    "sha256": sha256_hex(&content),
                    "bytes": content.len(),
                }),
            );
        }
        let manifest = json!({
            "format": FORMAT,
            "status": "complete",
            "startedAt": Timestamp::now().to_string(),
            "completedAt": Timestamp::now().to_string(),
            "databaseCount": 2,
            "parts": parts,
            "offSite": false,
        });
        write_private_file(
            &dir.join("manifest.json"),
            serde_json::to_string_pretty(&manifest).unwrap().as_bytes(),
        );
        dir
    }

    #[test]
    fn parses_cli_flags_and_rejects_invalid_values() {
        let args: Vec<String> = [
            "--root",
            "/srv/portal",
            "--destination",
            "/srv/backups",
            "--recipient-file",
            "/srv/key.txt",
            "--plan",
            "/srv/plan.json",
            "--retain",
            "5",
            "--dry-run",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let BackupCommand::Run(cfg) = parse_args(&args).unwrap() else {
            panic!("expected Run command");
        };
        assert_eq!(cfg.root, PathBuf::from("/srv/portal"));
        assert_eq!(cfg.destination, PathBuf::from("/srv/backups"));
        assert_eq!(cfg.recipient_file, PathBuf::from("/srv/key.txt"));
        assert_eq!(cfg.plan_path, PathBuf::from("/srv/plan.json"));
        assert_eq!(cfg.retain, 5);
        assert!(cfg.dry_run);
        assert_eq!(cfg.reserve_bytes, MIN_FREE_BYTES);

        let verify: Vec<String> = ["--verify-plan", "--plan", "/tmp/p.json"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert!(matches!(
            parse_args(&verify).unwrap(),
            BackupCommand::VerifyPlan(_)
        ));
        assert_eq!(
            parse_args(&["--version".to_owned()]).unwrap(),
            BackupCommand::Version
        );
        assert_eq!(
            parse_args(&["--retain".to_owned(), "0".to_owned()]),
            Err("invalid_retain_value")
        );
        assert_eq!(
            parse_args(&["--retain".to_owned(), "-1".to_owned()]),
            Err("invalid_retain_value")
        );
        assert_eq!(
            parse_args(&["--retain".to_owned(), "abc".to_owned()]),
            Err("invalid_retain_value")
        );
        assert_eq!(
            parse_args(&["--max-age-hours".to_owned(), "49".to_owned()]),
            Err("invalid_backup_freshness_limit")
        );
        assert_eq!(parse_args(&["--unknown".to_owned()]), Err("unknown_flag"));
        assert_eq!(
            parse_args(&["--verify-plan".to_owned(), "--check-fresh".to_owned()]),
            Err("conflicting_backup_modes")
        );
    }

    #[test]
    fn rejects_symlinks_and_non_private_modes() {
        let temp = tempfile::tempdir().unwrap();
        let real_dir = temp.path().join("real");
        make_private_dir(&real_dir);
        assert_eq!(validate_private_dir(&real_dir), Ok(()));

        let open_dir = temp.path().join("open");
        fs::create_dir(&open_dir).unwrap();
        fs::set_permissions(&open_dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            validate_private_dir(&open_dir),
            Err("unsafe_private_directory")
        );

        let link_dir = temp.path().join("link-dir");
        symlink(&real_dir, &link_dir).unwrap();
        assert_eq!(
            validate_private_dir(&link_dir),
            Err("unsafe_private_directory")
        );
        assert_eq!(
            ensure_no_symlink_ancestors(&link_dir.join("child")),
            Err("unsafe_private_directory")
        );

        let recipient_ok = temp.path().join("recipient.txt");
        let valid_key = format!("age1{}\n", "q".repeat(58));
        write_private_file(&recipient_ok, valid_key.as_bytes());
        assert_eq!(
            read_recipient_file(&recipient_ok).unwrap(),
            valid_key.trim()
        );

        let recipient_open = temp.path().join("recipient-open.txt");
        fs::write(&recipient_open, valid_key.as_bytes()).unwrap();
        fs::set_permissions(&recipient_open, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            read_recipient_file(&recipient_open),
            Err("unsafe_private_file")
        );

        let recipient_link = temp.path().join("recipient-link.txt");
        symlink(&recipient_ok, &recipient_link).unwrap();
        assert_eq!(
            read_recipient_file(&recipient_link),
            Err("unsafe_private_file")
        );
    }

    #[test]
    fn enforces_exclusive_flock_and_statvfs_free_space_calculation() {
        let temp = tempfile::tempdir().unwrap();
        let lock_path = temp.path().join("maintenance.lock");
        let held = acquire_exclusive_lock(&lock_path, false, Duration::ZERO).unwrap();
        assert_eq!(
            acquire_exclusive_lock(&lock_path, false, Duration::ZERO).unwrap_err(),
            "coordinated_maintenance_lock_busy"
        );
        drop(held);
        assert!(acquire_exclusive_lock(&lock_path, false, Duration::ZERO).is_ok());

        assert_eq!(
            check_free_space_bytes(MIN_FREE_BYTES + 100, 100, MIN_FREE_BYTES),
            Ok(0)
        );
        assert_eq!(
            check_free_space_bytes(MIN_FREE_BYTES + 99, 100, MIN_FREE_BYTES),
            Err("disk_reserve_reached")
        );
        assert_eq!(
            check_free_space_bytes(u64::MAX, u64::MAX, 1),
            Err("disk_reserve_reached")
        );
        assert!(free_bytes_at(temp.path()).unwrap() > 0);
    }

    #[test]
    fn verifies_capture_plan_digest_and_required_keys() {
        let mut plan_obj = Map::new();
        for key in REQUIRED_PLAN_KEYS {
            plan_obj.insert(key.to_owned(), Value::String(format!("plan-entry-{key}")));
        }
        plan_obj.insert("preflight".to_owned(), json!({ "ignored": true }));
        plan_obj.insert("updater".to_owned(), json!({ "ignored": true }));
        let bytes = serde_json::to_vec(&Value::Object(plan_obj)).unwrap();
        let digest = sha256_hex(&bytes);

        let verified = verify_capture_plan_with_digest(&bytes, &digest).unwrap();
        assert_eq!(verified.len(), REQUIRED_PLAN_KEYS.len());
        assert_eq!(
            verify_capture_plan_with_digest(&bytes, &"0".repeat(64)),
            Err("capture_plan_integrity_failed")
        );
        assert_eq!(
            verify_capture_plan_bytes(&bytes),
            Err("capture_plan_integrity_failed")
        );

        let incomplete = serde_json::to_vec(&json!({ "summary": "only-one" })).unwrap();
        let incomplete_digest = sha256_hex(&incomplete);
        assert_eq!(
            verify_capture_plan_with_digest(&incomplete, &incomplete_digest),
            Err("invalid_capture_plan")
        );

        let blank = serde_json::to_vec(&json!({
            "summary": "a",
            "clients": "   ",
            "configuration": "c",
            "settings": "d",
            "databases": "e",
            "tablespaces": "f",
            "journal": "g",
        }))
        .unwrap();
        let blank_digest = sha256_hex(&blank);
        assert_eq!(
            verify_capture_plan_with_digest(&blank, &blank_digest),
            Err("invalid_capture_plan")
        );
    }

    #[test]
    fn validates_manifest_and_ciphertext_integrity() {
        let temp = tempfile::tempdir().unwrap();
        let dest = temp.path().join("dest");
        make_private_dir(&dest);
        let backup = create_valid_backup_set(&dest, "20261225T100000Z-abcdef012345", "ok");
        assert!(verify_complete(&backup).is_ok());

        let part_path = backup.join("globals.sql.age");
        let mut f = OpenOptions::new().write(true).open(&part_path).unwrap();
        f.write_all(b"corrupt").unwrap();
        drop(f);
        assert!(verify_complete(&backup).is_err());

        let bad_manifest = json!({
            "format": FORMAT,
            "status": "complete",
            "databaseCount": 1,
            "parts": {
                "catalog.json.age": { "sha256": "a".repeat(64), "bytes": 22 },
                "globals.sql.age": { "sha256": "a".repeat(64), "bytes": 22 },
                "files.tar.gz.age": { "sha256": "a".repeat(64), "bytes": 22 },
                "database-000.dump.age": { "sha256": "a".repeat(64), "bytes": 22 },
            }
        });
        assert_eq!(
            validate_manifest_value(&bad_manifest),
            Err("missing_database_archives")
        );

        let traversal_manifest = json!({
            "format": FORMAT,
            "status": "complete",
            "databaseCount": 2,
            "parts": {
                "catalog.json.age": { "sha256": "a".repeat(64), "bytes": 22 },
                "globals.sql.age": { "sha256": "a".repeat(64), "bytes": 22 },
                "files.tar.gz.age": { "sha256": "a".repeat(64), "bytes": 22 },
                "database-000.dump.age": { "sha256": "a".repeat(64), "bytes": 22 },
                "database-001.dump.age": { "sha256": "a".repeat(64), "bytes": 22 },
                "../escape.age": { "sha256": "a".repeat(64), "bytes": 22 },
            }
        });
        assert_eq!(
            validate_manifest_value(&traversal_manifest),
            Err("unsafe_backup_part_name")
        );
    }

    #[test]
    fn retention_prunes_oldest_valid_and_preserves_foreign_and_incomplete_entries() {
        let temp = tempfile::tempdir().unwrap();
        let dest = temp.path().join("dest");
        make_private_dir(&dest);

        let b1 = create_valid_backup_set(&dest, "20261220T010000Z-111111111111", "b1");
        let b2 = create_valid_backup_set(&dest, "20261221T010000Z-222222222222", "b2");
        let b3 = create_valid_backup_set(&dest, "20261222T010000Z-333333333333", "b3");
        let b4 = create_valid_backup_set(&dest, "20261223T010000Z-444444444444", "b4");
        let incomplete = create_valid_backup_set(&dest, "20261219T010000Z-000000000000", "bad");
        fs::remove_file(incomplete.join("files.tar.gz.age")).unwrap();
        let partial = dest.join("20261218T010000Z-aaaaaaaaaaaa.partial");
        make_private_dir(&partial);
        let foreign = dest.join("operator-notes");
        make_private_dir(&foreign);
        let link = dest.join("20261217T010000Z-bbbbbbbbbbbb");
        symlink(&b1, &link).unwrap();

        prune_after_success_with_probe(&dest, 2, 1024, || Ok(10_000)).unwrap();
        assert!(!b1.exists());
        assert!(!b2.exists());
        assert!(b3.exists());
        assert!(b4.exists());
        assert!(incomplete.exists());
        assert!(partial.exists());
        assert!(foreign.exists());
        assert!(fs::symlink_metadata(&link).is_ok_and(|meta| meta.file_type().is_symlink()));

        make_room_with_probe(&dest, 1000, 1000, || Ok(500)).unwrap_err();
        assert!(b3.exists() || b4.exists());
        assert!(b4.exists());
        assert!(incomplete.exists());
        assert!(foreign.exists());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn streaming_encrypt_pipes_directly_into_age_and_cleans_up_on_error() {
        let temp = tempfile::tempdir().unwrap();
        let out_dir = temp.path().join("out");
        make_private_dir(&out_dir);
        let recipient = temp.path().join("recipient.txt");
        write_private_file(&recipient, format!("age1{}\n", "a".repeat(58)).as_bytes());
        let fake_age = temp.path().join("fake-age.sh");
        fs::write(
            &fake_age,
            "#!/bin/sh\nprintf 'age-encryption.org/v1\\n'\n/bin/cat\n",
        )
        .unwrap();
        fs::set_permissions(&fake_age, fs::Permissions::from_mode(0o755)).unwrap();

        let out_path = out_dir.join("globals.sql.age");
        let stats = encrypt_command_stream(
            "/usr/bin/printf",
            &["sample-roles".to_owned()],
            EncryptTarget {
                out_path: &out_path,
                recipient_file: &recipient,
                age_bin: fake_age.to_str().unwrap(),
                reserve_bytes: 0,
            },
        )
        .await
        .unwrap();
        assert_eq!(stats.plaintext_bytes, 12);
        assert_eq!(stats.plaintext_sha256, sha256_hex(b"sample-roles"));
        assert!(out_path.exists());
        assert!(!out_dir.join("globals.sql.age.partial").exists());
        verify_ciphertext_file(
            &out_path,
            &PartMetadata {
                sha256: stats.sha256,
                bytes: stats.bytes,
            },
        )
        .unwrap();

        let fail_path = out_dir.join("fail.dump.age");
        assert!(
            encrypt_command_stream(
                "/usr/bin/false",
                &[],
                EncryptTarget {
                    out_path: &fail_path,
                    recipient_file: &recipient,
                    age_bin: fake_age.to_str().unwrap(),
                    reserve_bytes: 0,
                },
            )
            .await
            .is_err()
        );
        assert!(!fail_path.exists());
        assert!(!out_dir.join("fail.dump.age.partial").exists());
    }
}
