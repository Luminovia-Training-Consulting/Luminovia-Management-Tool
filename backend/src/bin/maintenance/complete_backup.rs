//! Encrypted, coordinated full recovery sets for the hostinger VPS.
//!
//! No decryption identity or plaintext dump is written on the VPS. Each logical
//! archive and the file tar stream goes directly through `age` public-key
//! encryption; only completed, hash-verified ciphertext sets count toward
//! freshness and retention.

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use flate2::{Compression, GzBuilder};
use jiff::{SignedDuration, Timestamp};
use luminovia_backend::hex::{is_lower_hex, sha256_hex};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ffi::{OsStr, OsString},
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};

#[cfg(unix)]
use rustix::{
    fs::{
        FlockOperation, flock, lgetxattr, lgetxattr_query, llistxattr, llistxattr_query, statvfs,
    },
    io::Errno,
    process::geteuid,
};

const FORMAT: &str = "luminovia-complete-backup-v1";
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_PLAN_BYTES: u64 = 1024 * 1024;
const ROOT: &str = "/opt/luminovia-portal";
const DESTINATION: &str = "/var/backups/luminovia-complete";
const MIN_FREE: u64 = 5 * 1024 * 1024 * 1024;
const RETAIN: usize = 3;
const DB: &str = "luminovia-supabase-db-1";
const GW: &str = "luminovia-supabase-api-gw-1";
const WEB: &str = "luminovia-portal-web-1";
const AGE_HEADER: &[u8] = b"age-encryption.org/v1\n";
const PLAN_SHA256: &str = "504bfdedcc30464ade763cb6e68768cdb36237bec30ccd08df810b806551f87f";

const SUPABASE_SERVICES: [&str; 8] = [
    "db",
    "auth",
    "rest",
    "realtime",
    "storage",
    "functions",
    "api-gw",
    "mailpit",
];
const PORTAL_SERVICES: [&str; 1] = ["web"];
const REBUILDABLE_VOLUMES: [&str; 1] = ["/root/.cache/deno"];
const LEGACY_IMAGES: [&str; 2] = [
    "supabase/postgres:17.6.1.136@sha256:f371b5f3f2ac0a05703f33d6e6134515fb2498cab708fb948a0aeb7481467c00",
    "supabase/postgres:17.12.0.000@sha256:8630950b489ecc70563300180287a98c192a4a48f5ae00b4febdaeea1abe85de",
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct BackupError(String);

impl BackupError {
    fn new(code: impl Into<String>) -> Self {
        Self(code.into())
    }

    fn code(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BackupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BackupError {}

type RecoveryPaths = (Vec<PathBuf>, Vec<Value>, Vec<Value>);
type CaptureSnapshot = (Value, Vec<Value>, String, String, String, Value, Vec<Value>);

enum CliAction {
    Run,
    VerifyCiphertext(PathBuf),
    CheckFresh,
    EnsureFresh,
}

/// CLI entry point mirroring `deploy/hostinger/backups/complete_backup.py`.
pub(crate) fn run(args: &[OsString]) -> Result<(), String> {
    match run_inner(args) {
        Ok(value) => {
            let text = serde_json::to_string(&value)
                .map_err(|_| "backup_failed_private_details_withheld".to_string())?;
            println!("{text}");
            Ok(())
        }
        Err(err) => {
            let code = err.code();
            let err_json = json!({
                "status": "failed",
                "errorCode": code,
            });
            eprintln!("{}", serde_json::to_string(&err_json).unwrap_or_default());
            Err(code.to_owned())
        }
    }
}

fn parse_cli_args(args: &[OsString]) -> Result<(CliAction, u64), BackupError> {
    let mut action: Option<CliAction> = None;
    let mut max_age_hours: i64 = 26;
    let mut iter = args.iter();

    while let Some(arg) = iter.next() {
        let s = arg.to_string_lossy();
        if arg == "--run" {
            if action.is_some() {
                return Err(BackupError::new("invalid_backup_cli_arguments"));
            }
            action = Some(CliAction::Run);
        } else if arg == "--check-fresh" {
            if action.is_some() {
                return Err(BackupError::new("invalid_backup_cli_arguments"));
            }
            action = Some(CliAction::CheckFresh);
        } else if arg == "--ensure-fresh" {
            if action.is_some() {
                return Err(BackupError::new("invalid_backup_cli_arguments"));
            }
            action = Some(CliAction::EnsureFresh);
        } else if arg == "--verify-ciphertext" {
            if action.is_some() {
                return Err(BackupError::new("invalid_backup_cli_arguments"));
            }
            let val = iter
                .next()
                .ok_or_else(|| BackupError::new("invalid_backup_cli_arguments"))?;
            action = Some(CliAction::VerifyCiphertext(PathBuf::from(val)));
        } else if let Some(path) = s.strip_prefix("--verify-ciphertext=") {
            if action.is_some() || path.is_empty() {
                return Err(BackupError::new("invalid_backup_cli_arguments"));
            }
            action = Some(CliAction::VerifyCiphertext(PathBuf::from(path)));
        } else if arg == "--max-age-hours" {
            let val = iter
                .next()
                .ok_or_else(|| BackupError::new("invalid_backup_cli_arguments"))?;
            max_age_hours = val
                .to_string_lossy()
                .parse::<i64>()
                .map_err(|_| BackupError::new("invalid_backup_cli_arguments"))?;
        } else if let Some(val) = s.strip_prefix("--max-age-hours=") {
            max_age_hours = val
                .parse::<i64>()
                .map_err(|_| BackupError::new("invalid_backup_cli_arguments"))?;
        } else {
            return Err(BackupError::new("invalid_backup_cli_arguments"));
        }
    }

    let action = action.ok_or_else(|| BackupError::new("invalid_backup_cli_arguments"))?;
    if !(1..=48).contains(&max_age_hours) {
        return Err(BackupError::new("invalid_backup_freshness_limit"));
    }
    Ok((action, max_age_hours as u64))
}

fn run_inner(args: &[OsString]) -> Result<Value, BackupError> {
    let (action, max_age_hours) = parse_cli_args(args)?;
    match action {
        CliAction::VerifyCiphertext(path) => {
            verify_complete(&path)?;
            Ok(json!({
                "status": "ciphertext_verified",
                "decryptionPerformed": false,
            }))
        }
        CliAction::CheckFresh => {
            let backup = CompleteBackup::default();
            if backup.fresh(max_age_hours) {
                Ok(freshness_receipt(max_age_hours))
            } else {
                Err(BackupError::new("fresh_complete_backup_required"))
            }
        }
        CliAction::EnsureFresh => {
            let mut backup = CompleteBackup::default();
            if backup.fresh(max_age_hours) {
                return Ok(freshness_receipt(max_age_hours));
            }
            require_root()?;
            backup.execute(1800, Some(max_age_hours))
        }
        CliAction::Run => {
            require_root()?;
            let mut backup = CompleteBackup::default();
            backup.execute(1800, None)
        }
    }
}

fn require_root() -> Result<(), BackupError> {
    #[cfg(unix)]
    {
        if !geteuid().is_root() {
            return Err(BackupError::new("root_required_for_named_vps_backup"));
        }
        Ok(())
    }
    #[cfg(not(unix))]
    {
        Err(BackupError::new("root_required_for_named_vps_backup"))
    }
}

fn freshness_receipt(max_age_hours: u64) -> Value {
    json!({
        "status": "fresh_complete_backup",
        "maxAgeHours": max_age_hours,
        "decryptionPerformed": false,
    })
}

fn utc() -> String {
    luminovia_backend::sysutil::now_utc_iso()
}

fn random_hex_12() -> String {
    luminovia_backend::hex::random_hex(6).expect("system RNG unavailable")
}

fn random_hex_32() -> String {
    luminovia_backend::hex::random_hex(16).expect("system RNG unavailable")
}

fn is_ascii_digits(value: &str, expected_len: usize) -> bool {
    value.len() == expected_len && value.bytes().all(|b| b.is_ascii_digit())
}

fn is_valid_recipient(value: &str) -> bool {
    value.len() == 62
        && value.starts_with("age1")
        && value[4..]
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn is_valid_backup_set_name(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 29
        && b[..8].iter().all(u8::is_ascii_digit)
        && b[8] == b'T'
        && b[9..15].iter().all(u8::is_ascii_digit)
        && b[15] == b'Z'
        && b[16] == b'-'
        && b[17..]
            .iter()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
}

fn is_valid_backup_part_name(name: &str) -> bool {
    if matches!(
        name,
        "catalog.json.age" | "globals.sql.age" | "files.tar.gz.age"
    ) {
        return true;
    }
    name.strip_prefix("database-")
        .and_then(|rest| rest.strip_suffix(".dump.age"))
        .is_some_and(|digits| is_ascii_digits(digits, 3))
}

fn is_valid_postgres_image(image: &str) -> bool {
    let Some(rest) = image.strip_prefix("supabase/postgres:") else {
        return false;
    };
    let Some((version, digest_part)) = rest.split_once("@sha256:") else {
        return false;
    };
    !version.is_empty()
        && version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && is_lower_hex(digest_part, 64)
}

fn is_valid_candidate_proof_image(image: &str) -> bool {
    let Some(rest) = image.strip_prefix("supabase/postgres:17.") else {
        return false;
    };
    let Some((tail, digest_part)) = rest.split_once("@sha256:") else {
        return false;
    };
    let mut parts = tail.split('.');
    let (Some(a), Some(b), Some(c), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    !a.is_empty()
        && !b.is_empty()
        && !c.is_empty()
        && a.bytes().all(|ch| ch.is_ascii_digit())
        && b.bytes().all(|ch| ch.is_ascii_digit())
        && c.bytes().all(|ch| ch.is_ascii_digit())
        && is_lower_hex(digest_part, 64)
}

fn is_valid_migration_filename(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".sql") else {
        return false;
    };
    if stem.len() < 16 {
        return false;
    }
    let (version, rest) = stem.split_at(14);
    let Some(title) = rest.strip_prefix('_') else {
        return false;
    };
    is_ascii_digits(version, 14)
        && !title.is_empty()
        && title
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn is_valid_volume_source(source: &str) -> bool {
    let Some(rest) = source.strip_prefix("/var/lib/docker/volumes/") else {
        return false;
    };
    let Some(name) = rest.strip_suffix("/_data") else {
        return false;
    };
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Reject target/ancestor symlinks, require current ownership, and enforce `0700`.
fn private_dir(path: &Path) -> Result<(), BackupError> {
    let abs_path =
        std::path::absolute(path).map_err(|_| BackupError::new("unsafe_private_directory"))?;
    let mut curr = Some(abs_path.as_path());
    while let Some(p) = curr {
        if fs::symlink_metadata(p)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err(BackupError::new("unsafe_private_directory"));
        }
        curr = p.parent();
    }

    #[cfg(unix)]
    {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&abs_path)
            .map_err(|_| BackupError::new("unsafe_private_directory"))?;
    }
    #[cfg(not(unix))]
    {
        fs::DirBuilder::new()
            .recursive(true)
            .create(&abs_path)
            .map_err(|_| BackupError::new("unsafe_private_directory"))?;
    }

    let meta = fs::symlink_metadata(&abs_path)
        .map_err(|_| BackupError::new("unsafe_private_directory"))?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(BackupError::new("unsafe_private_directory"));
    }

    #[cfg(unix)]
    {
        if meta.uid() != geteuid().as_raw() {
            return Err(BackupError::new("unsafe_private_directory"));
        }
        fs::set_permissions(&abs_path, fs::Permissions::from_mode(0o700))
            .map_err(|_| BackupError::new("unsafe_private_directory"))?;
    }

    Ok(())
}

/// Accept only a private regular file owned by the executing user.
fn private_file(path: &Path) -> Result<(), BackupError> {
    let meta = fs::symlink_metadata(path).map_err(|_| BackupError::new("unsafe_private_file"))?;
    if !meta.file_type().is_file() {
        return Err(BackupError::new("unsafe_private_file"));
    }
    #[cfg(unix)]
    {
        if meta.uid() != geteuid().as_raw() || (meta.mode() & 0o077) != 0 {
            return Err(BackupError::new("unsafe_private_file"));
        }
    }
    Ok(())
}

/// Open without following links or waiting on special files, then check the opened file itself.
fn open_nofollow_file(path: &Path) -> io::Result<File> {
    #[cfg(unix)]
    {
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
    }
    #[cfg(not(unix))]
    {
        let meta = fs::symlink_metadata(path)?;
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unsafe private file",
            ));
        }
        File::open(path)
    }
}

fn open_private_file(path: &Path) -> Result<File, BackupError> {
    let file = open_nofollow_file(path).map_err(|_| BackupError::new("unsafe_private_file"))?;
    let info = file
        .metadata()
        .map_err(|_| BackupError::new("unsafe_private_file"))?;
    if !info.is_file() {
        return Err(BackupError::new("unsafe_private_file"));
    }
    #[cfg(unix)]
    {
        if info.uid() != geteuid().as_raw() || (info.mode() & 0o077) != 0 {
            return Err(BackupError::new("unsafe_private_file"));
        }
    }
    Ok(file)
}

fn open_private_new(path: &Path, mode: u32) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        opts.mode(mode).custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(not(unix))]
    {
        let _ = mode;
    }
    opts.open(path)
}

fn open_private_lock(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create(true);
    #[cfg(unix)]
    {
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    opts.open(path)
}

fn sync_directory(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        let handle = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(dir)?;
        handle.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

/// Write recovery metadata through a new private temporary file and atomic replacement.
fn write_json(path: &Path, value: &Value) -> Result<(), BackupError> {
    let parent = path
        .parent()
        .ok_or_else(|| BackupError::new("unsafe_private_directory"))?;
    private_dir(parent)?;
    let mut temp_os = path.as_os_str().to_os_string();
    temp_os.push(format!(".{}.partial", random_hex_32()));
    let temporary = PathBuf::from(temp_os);

    let mut file = open_private_new(&temporary, 0o600)
        .map_err(|_| BackupError::new("unsafe_private_directory"))?;
    let write_res = (|| -> io::Result<()> {
        let mut bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
        bytes.push(b'\n');
        file.write_all(&bytes)?;
        file.flush()?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if write_res.is_err() {
        let _ = fs::remove_file(&temporary);
        return Err(BackupError::new("unsafe_private_directory"));
    }
    if fs::rename(&temporary, path).is_err() {
        let _ = fs::remove_file(&temporary);
        return Err(BackupError::new("unsafe_private_directory"));
    }
    sync_directory(parent).map_err(|_| BackupError::new("unsafe_private_directory"))?;
    Ok(())
}

/// Hash the complete file incrementally rather than loading large artifacts into memory.
fn digest_file(path: &Path) -> Result<String, BackupError> {
    let mut file =
        File::open(path).map_err(|_| BackupError::new("ciphertext_checksum_mismatch"))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|_| BackupError::new("ciphertext_checksum_mismatch"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn disk_free_bytes(path: &Path) -> Result<u64, BackupError> {
    #[cfg(unix)]
    {
        let stats = statvfs(path).map_err(|_| BackupError::new("disk_reserve_reached"))?;
        Ok(stats.f_bavail.saturating_mul(stats.f_frsize))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(64 * 1024 * 1024 * 1024)
    }
}

/// Authenticate the exact release bytes, including the final newline.
fn verify_capture_plan(
    payload: &[u8],
    expected_sha256: &str,
) -> Result<BTreeMap<String, String>, BackupError> {
    if sha256_hex(payload) != expected_sha256 {
        return Err(BackupError::new("capture_plan_integrity_failed"));
    }
    let mut value: Value =
        serde_json::from_slice(payload).map_err(|_| BackupError::new("invalid_capture_plan"))?;
    let Some(obj) = value.as_object_mut() else {
        return Err(BackupError::new("invalid_capture_plan"));
    };
    obj.remove("preflight");
    obj.remove("updater");

    let expected_keys = [
        "clients",
        "configuration",
        "databases",
        "journal",
        "settings",
        "summary",
        "tablespaces",
    ];
    if obj.len() != expected_keys.len() {
        return Err(BackupError::new("invalid_capture_plan"));
    }
    let mut result = BTreeMap::new();
    for key in expected_keys {
        let Some(query) = obj.get(key).and_then(Value::as_str) else {
            return Err(BackupError::new("invalid_capture_plan"));
        };
        if query.trim().is_empty() {
            return Err(BackupError::new("invalid_capture_plan"));
        }
        result.insert(key.to_owned(), query.to_owned());
    }
    Ok(result)
}

/// Load and verify the capture query plan without following symlinks.
fn capture_plan(
    plan_path: &Path,
    expected_sha256: &str,
) -> Result<BTreeMap<String, String>, BackupError> {
    let file =
        open_nofollow_file(plan_path).map_err(|_| BackupError::new("capture_plan_unavailable"))?;
    let info = file
        .metadata()
        .map_err(|_| BackupError::new("capture_plan_unavailable"))?;
    if !info.is_file() || info.len() > MAX_PLAN_BYTES {
        return Err(BackupError::new("unsafe_capture_plan"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_PLAN_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BackupError::new("capture_plan_unavailable"))?;
    if bytes.len() as u64 > MAX_PLAN_BYTES {
        return Err(BackupError::new("unsafe_capture_plan"));
    }
    verify_capture_plan(&bytes, expected_sha256)
}

trait SystemOps {
    fn run_command(
        &self,
        arguments: &[&str],
        input: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<Vec<u8>, BackupError>;
    fn disk_free(&self, path: &Path) -> Result<u64, BackupError>;
    fn sleep(&self, duration: Duration);
}

struct RealOps;

impl SystemOps for RealOps {
    fn run_command(
        &self,
        arguments: &[&str],
        input: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<Vec<u8>, BackupError> {
        run_cmd(arguments, input, timeout)
    }

    fn disk_free(&self, path: &Path) -> Result<u64, BackupError> {
        disk_free_bytes(path)
    }

    fn sleep(&self, duration: Duration) {
        thread::sleep(duration);
    }
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> Result<ExitStatus, ()> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(());
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(());
            }
        }
    }
}

/// Run a command with a timeout and no shell; keep process output out of stable backup error codes.
fn run_cmd(
    arguments: &[&str],
    data: Option<&[u8]>,
    timeout: Duration,
) -> Result<Vec<u8>, BackupError> {
    let program = arguments
        .first()
        .copied()
        .ok_or_else(|| BackupError::new("command_failed_unknown"))?;
    let prog_name = Path::new(program)
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or("command");
    let err_code = || BackupError::new(format!("command_failed_{prog_name}"));

    let mut cmd = Command::new(program);
    cmd.args(&arguments[1..])
        .stdin(if data.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|_| err_code())?;
    let stdin_data = data.map(|d| d.to_vec());
    let mut stdin_pipe = child.stdin.take();
    let writer = stdin_data.map(|payload| {
        thread::spawn(move || -> io::Result<()> {
            if let Some(mut s) = stdin_pipe.take() {
                s.write_all(&payload)?;
            }
            Ok(())
        })
    });

    let mut stdout_pipe = child.stdout.take();
    let stdout_reader = thread::spawn(move || -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        if let Some(mut s) = stdout_pipe.take() {
            s.read_to_end(&mut out)?;
        }
        Ok(out)
    });

    let mut stderr_pipe = child.stderr.take();
    let stderr_reader = thread::spawn(move || -> io::Result<()> {
        let mut buf = [0u8; 4096];
        if let Some(mut s) = stderr_pipe.take() {
            loop {
                match s.read(&mut buf) {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(())
    });

    let status = wait_with_timeout(&mut child, timeout).map_err(|_| err_code())?;
    if let Some(handle) = writer {
        match handle.join() {
            Ok(Ok(())) => {}
            Ok(Err(e)) if e.kind() == io::ErrorKind::BrokenPipe => {}
            Ok(Err(_)) | Err(_) => return Err(err_code()),
        }
    }
    stderr_reader
        .join()
        .map_err(|_| err_code())?
        .map_err(|_| err_code())?;
    let stdout = stdout_reader
        .join()
        .map_err(|_| err_code())?
        .map_err(|_| err_code())?;

    if !status.success() {
        return Err(err_code());
    }
    Ok(stdout)
}

/// Own the `age` process and hash plaintext/ciphertext separately; accept a part only after finalization.
struct EncryptedPart<'a> {
    path: PathBuf,
    partial: PathBuf,
    reserve: u64,
    plain_hash: Sha256,
    plain_bytes: u64,
    output: Option<File>,
    child: Option<Child>,
    stdin: Option<std::process::ChildStdin>,
    reader: Option<thread::JoinHandle<()>>,
    ops: &'a dyn SystemOps,
    finished: bool,
}

impl<'a> EncryptedPart<'a> {
    fn new(
        path: &Path,
        recipient: &str,
        age: &str,
        reserve: u64,
        ops: &'a dyn SystemOps,
    ) -> Result<Self, BackupError> {
        let mut partial_os = path.as_os_str().to_os_string();
        partial_os.push(".partial");
        let partial = PathBuf::from(partial_os);

        let output =
            open_private_new(&partial, 0o600).map_err(|_| BackupError::new("age_unavailable"))?;
        let stdout_handle = output.try_clone().map_err(|_| {
            let _ = fs::remove_file(&partial);
            BackupError::new("age_unavailable")
        })?;

        let mut child = match Command::new(age)
            .args(["--encrypt", "--recipient", recipient])
            .stdin(Stdio::piped())
            .stdout(Stdio::from(stdout_handle))
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => {
                drop(output);
                let _ = fs::remove_file(&partial);
                return Err(BackupError::new("age_unavailable"));
            }
        };

        let stdin = child.stdin.take();
        let mut stderr = child.stderr.take();
        let reader = thread::spawn(move || {
            let mut captured = Vec::new();
            let mut buf = [0u8; 4096];
            if let Some(ref mut err) = stderr {
                while let Ok(n) = err.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    if captured.len() < 16384 {
                        let take = (16384 - captured.len()).min(n);
                        captured.extend_from_slice(&buf[..take]);
                    }
                }
            }
        });

        Ok(Self {
            path: path.to_path_buf(),
            partial,
            reserve,
            plain_hash: Sha256::new(),
            plain_bytes: 0,
            output: Some(output),
            child: Some(child),
            stdin,
            reader: Some(reader),
            ops,
            finished: false,
        })
    }

    fn finish(mut self) -> Result<Value, BackupError> {
        let res = self.finish_inner();
        if res.is_err() {
            self.abort();
        }
        res
    }

    fn finish_inner(&mut self) -> Result<Value, BackupError> {
        drop(self.stdin.take());
        let mut child = self
            .child
            .take()
            .ok_or_else(|| BackupError::new("age_encryption_failed"))?;
        let status = wait_with_timeout(&mut child, Duration::from_secs(120))
            .map_err(|_| BackupError::new("age_encryption_failed"))?;
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        if let Some(mut output) = self.output.take() {
            output
                .flush()
                .map_err(|_| BackupError::new("age_encryption_failed"))?;
            output
                .sync_all()
                .map_err(|_| BackupError::new("age_encryption_failed"))?;
        }
        if !status.success() {
            return Err(BackupError::new("age_encryption_failed"));
        }
        {
            let mut f = File::open(&self.partial)
                .map_err(|_| BackupError::new("invalid_ciphertext_header"))?;
            let mut header = [0u8; 22];
            f.read_exact(&mut header)
                .map_err(|_| BackupError::new("invalid_ciphertext_header"))?;
            if header.as_slice() != AGE_HEADER {
                return Err(BackupError::new("invalid_ciphertext_header"));
            }
        }
        if self.reserve > 0 {
            let parent = self
                .path
                .parent()
                .ok_or_else(|| BackupError::new("disk_reserve_reached"))?;
            if self.ops.disk_free(parent)? < self.reserve {
                return Err(BackupError::new("disk_reserve_reached"));
            }
        }
        fs::rename(&self.partial, &self.path)
            .map_err(|_| BackupError::new("age_encryption_failed"))?;
        let sha256 = digest_file(&self.path)?;
        let bytes = fs::metadata(&self.path)
            .map_err(|_| BackupError::new("age_encryption_failed"))?
            .len();
        let plain_sha256 = format!("{:x}", self.plain_hash.clone().finalize());
        self.finished = true;
        Ok(json!({
            "sha256": sha256,
            "bytes": bytes,
            "plaintextSha256": plain_sha256,
            "plaintextBytes": self.plain_bytes,
        }))
    }

    fn abort(&mut self) {
        if let Some(mut child) = self.child.take() {
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        drop(self.stdin.take());
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        drop(self.output.take());
        let _ = fs::remove_file(&self.partial);
    }
}

impl Write for EncryptedPart<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.reserve > 0 {
            let parent = self
                .path
                .parent()
                .ok_or_else(|| io::Error::other("disk_reserve_reached"))?;
            let free = self
                .ops
                .disk_free(parent)
                .map_err(|e| io::Error::other(e.0))?;
            if free < self.reserve {
                return Err(io::Error::other("disk_reserve_reached"));
            }
        }
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| io::Error::other("encryption_stream_failed"))?;
        let n = stdin.write(buf)?;
        self.plain_hash.update(&buf[..n]);
        self.plain_bytes += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(stdin) = self.stdin.as_mut() {
            stdin.flush()
        } else {
            Ok(())
        }
    }
}

impl Drop for EncryptedPart<'_> {
    fn drop(&mut self) {
        if !self.finished {
            self.abort();
        }
    }
}

fn map_part_write_err(err: io::Error) -> BackupError {
    if err.to_string() == "disk_reserve_reached" {
        BackupError::new("disk_reserve_reached")
    } else {
        BackupError::new("encryption_stream_failed")
    }
}

/// Pipe a real producer directly into `age` and require both processes to succeed.
fn encrypt_command(
    arguments: &[&str],
    path: &Path,
    recipient: &str,
    age: &str,
    reserve: u64,
    ops: &dyn SystemOps,
) -> Result<Value, BackupError> {
    let mut part = EncryptedPart::new(path, recipient, age, reserve, ops)?;
    let program = arguments
        .first()
        .copied()
        .ok_or_else(|| BackupError::new("backup_producer_failed"))?;
    let mut child = Command::new(program)
        .args(&arguments[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| BackupError::new("backup_producer_failed"))?;

    let stream_res = (|| -> Result<(), BackupError> {
        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| BackupError::new("backup_producer_failed"))?;
        let mut buf = vec![0u8; 1024 * 1024];
        loop {
            let n = stdout
                .read(&mut buf)
                .map_err(|_| BackupError::new("backup_producer_failed"))?;
            if n == 0 {
                break;
            }
            part.write_all(&buf[..n]).map_err(map_part_write_err)?;
        }
        let status = wait_with_timeout(&mut child, Duration::from_secs(120))
            .map_err(|_| BackupError::new("backup_producer_failed"))?;
        if !status.success() {
            return Err(BackupError::new("backup_producer_failed"));
        }
        Ok(())
    })();

    if let Err(err) = stream_res {
        let _ = child.kill();
        let _ = child.wait();
        part.abort();
        return Err(err);
    }

    part.finish()
}

/// Check the trusted manifest before reading or copying the declared ciphertext files.
fn read_backup_manifest(path: &Path) -> Result<Value, BackupError> {
    let dir_meta = fs::symlink_metadata(path).map_err(|_| BackupError::new("unsafe_backup_set"))?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err(BackupError::new("unsafe_backup_set"));
    }
    #[cfg(unix)]
    {
        if dir_meta.uid() != geteuid().as_raw() || (dir_meta.mode() & 0o077) != 0 {
            return Err(BackupError::new("unsafe_backup_set"));
        }
    }

    let manifest_file = open_private_file(&path.join("manifest.json"))?;
    let mut bytes = Vec::new();
    manifest_file
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BackupError::new("invalid_backup_manifest"))?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(BackupError::new("backup_manifest_too_large"));
    }
    let manifest: Value =
        serde_json::from_slice(&bytes).map_err(|_| BackupError::new("invalid_backup_manifest"))?;
    let Some(obj) = manifest.as_object() else {
        return Err(BackupError::new("incomplete_backup_set"));
    };
    if obj.get("format").and_then(Value::as_str) != Some(FORMAT)
        || obj.get("status").and_then(Value::as_str) != Some("complete")
    {
        return Err(BackupError::new("incomplete_backup_set"));
    }
    let Some(parts) = obj.get("parts").and_then(Value::as_object) else {
        return Err(BackupError::new("missing_backup_parts"));
    };
    for req in ["catalog.json.age", "globals.sql.age", "files.tar.gz.age"] {
        if !parts.contains_key(req) {
            return Err(BackupError::new("missing_backup_parts"));
        }
    }
    let mut db_parts: Vec<&str> = parts
        .keys()
        .map(String::as_str)
        .filter(|name| name.starts_with("database-"))
        .collect();
    db_parts.sort_unstable();
    let expected_dbs: Vec<String> = (0..db_parts.len())
        .map(|i| format!("database-{i:03}.dump.age"))
        .collect();
    let db_count = obj.get("databaseCount").and_then(Value::as_u64);
    if db_parts.len() < 2
        || db_parts
            .iter()
            .zip(expected_dbs.iter())
            .any(|(a, b)| *a != b.as_str())
        || db_count != Some(db_parts.len() as u64)
    {
        return Err(BackupError::new("missing_database_archives"));
    }
    for (name, item) in parts {
        if !is_valid_backup_part_name(name) {
            return Err(BackupError::new("unsafe_backup_part_name"));
        }
        let Some(item_obj) = item.as_object() else {
            return Err(BackupError::new("invalid_backup_part_metadata"));
        };
        let bytes_val = item_obj.get("bytes").and_then(Value::as_u64);
        let sha_val = item_obj.get("sha256").and_then(Value::as_str);
        if !bytes_val.is_some_and(|n| n >= 22) || !sha_val.is_some_and(|s| is_lower_hex(s, 64)) {
            return Err(BackupError::new("invalid_backup_part_metadata"));
        }
    }
    Ok(manifest)
}

/// Verify an already opened private ciphertext part and rewind it for the caller.
fn verify_ciphertext_part(stream: &mut File, item: &Value) -> Result<(), BackupError> {
    let mut header = [0u8; 22];
    stream
        .read_exact(&mut header)
        .map_err(|_| BackupError::new("invalid_ciphertext_header"))?;
    if header.as_slice() != AGE_HEADER {
        return Err(BackupError::new("invalid_ciphertext_header"));
    }
    let expected_bytes = item
        .get("bytes")
        .and_then(Value::as_u64)
        .ok_or_else(|| BackupError::new("invalid_backup_part_metadata"))?;
    let expected_sha = item
        .get("sha256")
        .and_then(Value::as_str)
        .ok_or_else(|| BackupError::new("invalid_backup_part_metadata"))?;
    let actual_len = stream
        .metadata()
        .map_err(|_| BackupError::new("ciphertext_checksum_mismatch"))?
        .len();
    if actual_len != expected_bytes {
        return Err(BackupError::new("ciphertext_checksum_mismatch"));
    }
    stream
        .seek(SeekFrom::Start(0))
        .map_err(|_| BackupError::new("ciphertext_checksum_mismatch"))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = stream
            .read(&mut buf)
            .map_err(|_| BackupError::new("ciphertext_checksum_mismatch"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    if format!("{:x}", hasher.finalize()) != expected_sha {
        return Err(BackupError::new("ciphertext_checksum_mismatch"));
    }
    stream
        .seek(SeekFrom::Start(0))
        .map_err(|_| BackupError::new("ciphertext_checksum_mismatch"))?;
    Ok(())
}

/// Check every ciphertext file's bytes, length and permissions against the validated manifest.
fn verify_complete(path: &Path) -> Result<Value, BackupError> {
    let manifest = read_backup_manifest(path)?;
    let parts = manifest
        .get("parts")
        .and_then(Value::as_object)
        .ok_or_else(|| BackupError::new("missing_backup_parts"))?;
    for (name, item) in parts {
        let mut stream = open_private_file(&path.join(name))?;
        verify_ciphertext_part(&mut stream, item)?;
    }
    Ok(manifest)
}

fn backup_set_candidates(destination: &Path) -> Result<Vec<PathBuf>, BackupError> {
    let entries =
        fs::read_dir(destination).map_err(|_| BackupError::new("unsafe_private_directory"))?;
    let mut candidates: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(is_valid_backup_set_name)
        })
        .map(|entry| entry.path())
        .collect();
    candidates.sort();
    Ok(candidates)
}

/// Consider only owned, complete, successfully verified sets for retention.
fn retained_sets(destination: &Path) -> Result<Vec<PathBuf>, BackupError> {
    let mut result = Vec::new();
    for path in backup_set_candidates(destination)? {
        if verify_complete(&path).is_ok() {
            result.push(path);
        }
    }
    Ok(result)
}

/// Remove only known valid older sets while preserving a last usable recovery set.
fn make_room_with(
    destination: &Path,
    required: u64,
    reserve: u64,
    free_bytes: &mut dyn FnMut() -> Result<u64, BackupError>,
    verify_fn: &mut dyn FnMut(&Path) -> Result<Value, BackupError>,
) -> Result<(), BackupError> {
    let needed = required.saturating_add(reserve);
    if free_bytes()? >= needed {
        return Ok(());
    }
    let mut valid = Vec::new();
    for path in backup_set_candidates(destination)? {
        if verify_fn(&path).is_ok() {
            valid.push(path);
        }
    }
    while free_bytes()? < needed && valid.len() >= 2 {
        let old = valid.remove(0);
        verify_fn(&old)?;
        fs::remove_dir_all(&old)
            .map_err(|_| BackupError::new("insufficient_disk_with_last_valid_backup_preserved"))?;
    }
    if free_bytes()? < needed {
        return Err(BackupError::new(
            "insufficient_disk_with_last_valid_backup_preserved",
        ));
    }
    Ok(())
}

fn make_room(
    destination: &Path,
    required: u64,
    reserve: u64,
    ops: &dyn SystemOps,
) -> Result<(), BackupError> {
    make_room_with(
        destination,
        required,
        reserve,
        &mut || ops.disk_free(destination),
        &mut verify_complete,
    )
}

/// Apply final retention only after a new set has actually succeeded.
fn prune_after_success_with(
    destination: &Path,
    reserve: u64,
    free_bytes: &mut dyn FnMut() -> Result<u64, BackupError>,
) -> Result<(), BackupError> {
    let mut valid = retained_sets(destination)?;
    while valid.len() > RETAIN || (free_bytes()? < reserve && valid.len() >= 2) {
        let old = valid.remove(0);
        verify_complete(&old)?;
        fs::remove_dir_all(&old).map_err(|_| BackupError::new("unsafe_private_directory"))?;
    }
    Ok(())
}

fn prune_after_success(
    destination: &Path,
    reserve: u64,
    ops: &dyn SystemOps,
) -> Result<(), BackupError> {
    prune_after_success_with(destination, reserve, &mut || ops.disk_free(destination))
}

// --- Pure-Rust POSIX ustar / PAX tar streaming ---

fn pax_record(key: &str, value: &str) -> Vec<u8> {
    let body = format!(" {key}={value}\n");
    let mut len = body.len() + 1;
    loop {
        let digits = len.to_string().len();
        if digits + body.len() == len {
            return format!("{len}{body}").into_bytes();
        }
        len = digits + body.len();
    }
}

fn split_ustar_path(name: &str) -> Option<(&str, &str)> {
    if name.len() <= 100 {
        return Some(("", name));
    }
    if name.len() > 256 {
        return None;
    }
    for (idx, byte) in name.bytes().enumerate() {
        if byte == b'/' && idx > 0 && idx <= 155 && name.len() - idx - 1 <= 100 {
            return Some((&name[..idx], &name[idx + 1..]));
        }
    }
    None
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    let end = s
        .char_indices()
        .take_while(|&(i, c)| i + c.len_utf8() <= max_bytes)
        .last()
        .map_or(0, |(i, c)| i + c.len_utf8());
    &s[..end]
}

fn write_octal(buf: &mut [u8], value: u64) {
    let width = buf.len() - 1;
    let formatted = format!("{value:0width$o}");
    let bytes = formatted.as_bytes();
    let src = &bytes[bytes.len().saturating_sub(width)..];
    buf[..src.len()].copy_from_slice(src);
    buf[width] = 0;
}

struct TarBlockHeader<'a> {
    prefix: &'a str,
    name: &'a str,
    linkname: &'a str,
    typeflag: u8,
    mode: u32,
    uid: u64,
    gid: u64,
    size: u64,
    mtime: u64,
}

fn write_tar_block_header(out: &mut impl Write, hdr: &TarBlockHeader<'_>) -> io::Result<()> {
    let mut block = [0u8; 512];
    let name_bytes = hdr.name.as_bytes();
    let name_len = name_bytes.len().min(100);
    block[..name_len].copy_from_slice(&name_bytes[..name_len]);

    write_octal(&mut block[100..108], u64::from(hdr.mode & 0o7777));
    write_octal(&mut block[108..116], hdr.uid.min(0o7777777));
    write_octal(&mut block[116..124], hdr.gid.min(0o7777777));
    write_octal(&mut block[124..136], hdr.size.min(0o77777777777));
    write_octal(&mut block[136..148], hdr.mtime.min(0o77777777777));

    block[148..156].fill(b' ');
    block[156] = hdr.typeflag;

    let link_bytes = hdr.linkname.as_bytes();
    let link_len = link_bytes.len().min(100);
    block[157..157 + link_len].copy_from_slice(&link_bytes[..link_len]);

    block[257..263].copy_from_slice(b"ustar\0");
    block[263..265].copy_from_slice(b"00");
    write_octal(&mut block[329..337], 0);
    write_octal(&mut block[337..345], 0);

    let prefix_bytes = hdr.prefix.as_bytes();
    let prefix_len = prefix_bytes.len().min(155);
    block[345..345 + prefix_len].copy_from_slice(&prefix_bytes[..prefix_len]);

    let sum: u32 = block.iter().map(|&b| u32::from(b)).sum();
    let cksum = format!("{sum:06o}\0 ");
    block[148..156].copy_from_slice(cksum.as_bytes());
    out.write_all(&block)
}

fn write_tar_padding(out: &mut impl Write, size: u64) -> io::Result<()> {
    let rem = (size % 512) as usize;
    if rem != 0 {
        let pad = [0u8; 512];
        out.write_all(&pad[..512 - rem])?;
    }
    Ok(())
}

struct TarEntryMeta<'a> {
    name: &'a str,
    linkname: &'a str,
    typeflag: u8,
    mode: u32,
    uid: u64,
    gid: u64,
    size: u64,
    mtime: u64,
    xattrs_json: &'a str,
}

fn write_tar_header_with_pax(out: &mut impl Write, entry: &TarEntryMeta<'_>) -> io::Result<()> {
    let split = if entry.name.is_ascii() {
        split_ustar_path(entry.name)
    } else {
        None
    };
    let link_needs_pax =
        !entry.linkname.is_empty() && (!entry.linkname.is_ascii() || entry.linkname.len() > 100);

    let mut pax = Vec::new();
    pax.extend_from_slice(&pax_record("LUMINOVIA.xattrs", entry.xattrs_json));
    if split.is_none() {
        pax.extend_from_slice(&pax_record("path", entry.name));
    }
    if link_needs_pax {
        pax.extend_from_slice(&pax_record("linkpath", entry.linkname));
    }
    if entry.uid > 0o7777777 {
        pax.extend_from_slice(&pax_record("uid", &entry.uid.to_string()));
    }
    if entry.gid > 0o7777777 {
        pax.extend_from_slice(&pax_record("gid", &entry.gid.to_string()));
    }
    if entry.size > 0o77777777777 {
        pax.extend_from_slice(&pax_record("size", &entry.size.to_string()));
    }
    if entry.mtime > 0o77777777777 {
        pax.extend_from_slice(&pax_record("mtime", &entry.mtime.to_string()));
    }

    let pax_short: String = entry
        .name
        .chars()
        .filter(|c| c.is_ascii())
        .take(89)
        .collect();
    let pax_name = format!("PaxHeader/{pax_short}");
    write_tar_block_header(
        out,
        &TarBlockHeader {
            prefix: "",
            name: &pax_name,
            linkname: "",
            typeflag: b'x',
            mode: 0o644,
            uid: 0,
            gid: 0,
            size: pax.len() as u64,
            mtime: 0,
        },
    )?;
    out.write_all(&pax)?;
    write_tar_padding(out, pax.len() as u64)?;

    let (prefix, short_name) = split.unwrap_or_else(|| ("", truncate_utf8(entry.name, 100)));
    let short_link = truncate_utf8(entry.linkname, 100);

    write_tar_block_header(
        out,
        &TarBlockHeader {
            prefix,
            name: short_name,
            linkname: short_link,
            typeflag: entry.typeflag,
            mode: entry.mode,
            uid: entry.uid,
            gid: entry.gid,
            size: entry.size,
            mtime: entry.mtime,
        },
    )
}

fn posix_archive_name(path: &Path) -> Result<String, BackupError> {
    let mut parts = Vec::new();
    for comp in path.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg
                    .to_str()
                    .ok_or_else(|| BackupError::new("unsupported_recovery_file_type"))?;
                parts.push(s.to_owned());
            }
            Component::Prefix(prefix) => {
                let raw = prefix.as_os_str().to_string_lossy();
                let cleaned = raw.trim_end_matches(':');
                if !cleaned.is_empty() {
                    parts.push(cleaned.to_owned());
                }
            }
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir => {
                return Err(BackupError::new("unsupported_recovery_file_type"));
            }
        }
    }
    if parts.is_empty() {
        return Err(BackupError::new("unsupported_recovery_file_type"));
    }
    Ok(parts.join("/"))
}

fn read_xattrs(path: &Path) -> Result<BTreeMap<String, String>, BackupError> {
    #[cfg(unix)]
    {
        let mut attrs = BTreeMap::new();
        let list_bytes = loop {
            let size = match llistxattr_query(path) {
                Ok(size) => size,
                Err(
                    Errno::OPNOTSUPP | Errno::NOSYS | Errno::NODATA | Errno::PERM | Errno::ACCESS,
                ) => {
                    return Ok(attrs);
                }
                Err(err) => {
                    return Err(BackupError::new(format!(
                        "extended_attribute_capture_failed: {err}"
                    )));
                }
            };
            if size == 0 {
                return Ok(attrs);
            }
            let mut buf = vec![0u8; size];
            match llistxattr(path, &mut buf[..]) {
                Ok(n) => {
                    buf.truncate(n);
                    break buf;
                }
                Err(Errno::RANGE) => continue,
                Err(
                    Errno::OPNOTSUPP | Errno::NOSYS | Errno::NODATA | Errno::PERM | Errno::ACCESS,
                ) => {
                    return Ok(attrs);
                }
                Err(err) => {
                    return Err(BackupError::new(format!(
                        "extended_attribute_capture_failed: {err}"
                    )));
                }
            }
        };

        for raw_key in list_bytes.split(|&b| b == 0) {
            if raw_key.is_empty() {
                continue;
            }
            let key = std::str::from_utf8(raw_key)
                .map_err(|_| BackupError::new("extended_attribute_capture_failed"))?;
            let mut skipped = false;
            let val_bytes = loop {
                let size = match lgetxattr_query(path, key) {
                    Ok(size) => size,
                    Err(Errno::NODATA | Errno::PERM | Errno::ACCESS) => {
                        skipped = true;
                        break Vec::new();
                    }
                    Err(Errno::OPNOTSUPP | Errno::NOSYS) => return Ok(attrs),
                    Err(err) => {
                        return Err(BackupError::new(format!(
                            "extended_attribute_capture_failed: {err}"
                        )));
                    }
                };
                if size == 0 {
                    break Vec::new();
                }
                let mut buf = vec![0u8; size];
                match lgetxattr(path, key, &mut buf[..]) {
                    Ok(n) => {
                        buf.truncate(n);
                        break buf;
                    }
                    Err(Errno::RANGE) => continue,
                    Err(Errno::NODATA | Errno::PERM | Errno::ACCESS) => {
                        skipped = true;
                        break Vec::new();
                    }
                    Err(Errno::OPNOTSUPP | Errno::NOSYS) => return Ok(attrs),
                    Err(err) => {
                        return Err(BackupError::new(format!(
                            "extended_attribute_capture_failed: {err}"
                        )));
                    }
                }
            };
            if skipped {
                continue;
            }
            attrs.insert(key.to_owned(), BASE64_STANDARD.encode(&val_bytes));
        }
        Ok(attrs)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(BTreeMap::new())
    }
}

fn entry_metadata_fields(state: &fs::Metadata, is_dir: bool) -> (u32, u64, u64, u64) {
    #[cfg(unix)]
    {
        let _ = is_dir;
        let mode = state.mode() & 0o7777;
        let uid = u64::from(state.uid());
        let gid = u64::from(state.gid());
        let mtime = u64::try_from(state.mtime()).unwrap_or(0);
        (mode, uid, gid, mtime)
    }
    #[cfg(not(unix))]
    {
        let mode = if is_dir {
            0o755
        } else if state.permissions().readonly() {
            0o444
        } else {
            0o644
        };
        let mtime = state
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        (mode, 0, 0, mtime)
    }
}

fn source_snapshot_unchanged(before: &fs::Metadata, after: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        before.ino() == after.ino()
            && before.size() == after.size()
            && before.mtime() == after.mtime()
            && before.mtime_nsec() == after.mtime_nsec()
    }
    #[cfg(not(unix))]
    {
        before.len() == after.len() && before.modified().ok() == after.modified().ok()
    }
}

/// Coordinate quiescence, encrypted database/file streams and service resumption under maintenance locks.
struct CompleteBackup {
    root: PathBuf,
    destination: PathBuf,
    age: String,
    reserve: u64,
    host_root: PathBuf,
    control: PathBuf,
    maintenance: PathBuf,
    status: PathBuf,
    lock: PathBuf,
    global_lock: PathBuf,
    reboot_pending: PathBuf,
    plan_path: PathBuf,
    plan_sha256: String,
    extension_recovery_path: PathBuf,
    containers: Vec<Value>,
    stopped: Vec<String>,
    flag_owned: bool,
    runtime_profile: String,
    queries: BTreeMap<String, String>,
}

impl Default for CompleteBackup {
    fn default() -> Self {
        Self::new(
            Path::new(ROOT),
            Path::new(DESTINATION),
            "age",
            MIN_FREE,
            Path::new("/"),
        )
    }
}

impl CompleteBackup {
    fn new(root: &Path, destination: &Path, age: &str, reserve: u64, host_root: &Path) -> Self {
        let root_buf = root.to_path_buf();
        let control = root_buf.join("private/backups");
        let global_lock = if root_buf == Path::new(ROOT) {
            PathBuf::from("/run/lock/luminovia-maintenance.lock")
        } else {
            root_buf
                .parent()
                .unwrap_or(&root_buf)
                .join("global-maintenance.lock")
        };
        Self {
            plan_path: root_buf.join("source/deploy/hostinger/backups/database-queries.json"),
            plan_sha256: PLAN_SHA256.to_owned(),
            extension_recovery_path: root_buf
                .join("source/deploy/hostinger/backups/extension-recovery.json"),
            maintenance: root_buf.join("www/maintenance.enabled"),
            status: control.join("state.json"),
            lock: root_buf.join("private/updates/updater.lock"),
            reboot_pending: host_root.join("run/luminovia-reboot-pending"),
            root: root_buf,
            destination: destination.to_path_buf(),
            age: age.to_owned(),
            reserve,
            host_root: host_root.to_path_buf(),
            control,
            global_lock,
            containers: Vec::new(),
            stopped: Vec::new(),
            flag_owned: false,
            runtime_profile: "legacy-compose".to_owned(),
            queries: BTreeMap::new(),
        }
    }

    fn native_compose_profile(&self, rows: &[Value]) -> Result<bool, BackupError> {
        let build_path = self.root.join("source/deploy/hostinger/rust/build.json");
        let build_meta = match fs::symlink_metadata(&build_path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(_) => return Err(BackupError::new("invalid_native_compose_build_identity")),
        };
        if build_meta.file_type().is_symlink() || !build_meta.is_file() || build_meta.len() > 16384
        {
            return Err(BackupError::new("invalid_native_compose_build_identity"));
        }
        let build_text = fs::read_to_string(&build_path)
            .map_err(|_| BackupError::new("invalid_native_compose_build_identity"))?;
        let build: Value = serde_json::from_str(&build_text)
            .map_err(|_| BackupError::new("invalid_native_compose_build_identity"))?;
        let Some(build_obj) = build.as_object() else {
            return Err(BackupError::new("invalid_native_compose_build_identity"));
        };
        let Some(schema_version) = build_obj.get("schemaVersion").and_then(Value::as_i64) else {
            return Err(BackupError::new("invalid_native_compose_build_identity"));
        };
        if schema_version != 5 {
            return Ok(false);
        }

        let env_path = self.root.join("private/selfhost.env");
        let env_meta = fs::symlink_metadata(&env_path)
            .map_err(|_| BackupError::new("native_compose_handoff_not_active"))?;
        if env_meta.file_type().is_symlink() || !env_meta.is_file() || env_meta.len() > 1024 * 1024
        {
            return Err(BackupError::new("native_compose_handoff_not_active"));
        }
        let env_text = fs::read_to_string(&env_path)
            .map_err(|_| BackupError::new("native_compose_handoff_not_active"))?;

        let required = [
            "PORTAL_RUST_NO_EDGE",
            "PORTAL_RUST_REMOVAL_WORKER",
            "PORTAL_RUST_REMOVAL_ACCOUNT",
        ];
        let mut values: BTreeMap<&str, String> = BTreeMap::new();
        for line in env_text.lines() {
            if line.is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let Some((name, mut value)) = line.split_once('=') else {
                continue;
            };
            let Some(&key) = required.iter().find(|&&k| k == name) else {
                continue;
            };
            if value.len() >= 2
                && ((value.starts_with('\'') && value.ends_with('\''))
                    || (value.starts_with('"') && value.ends_with('"')))
            {
                value = &value[1..value.len() - 1];
            }
            if values.insert(key, value.to_owned()).is_some() {
                return Err(BackupError::new("native_compose_handoff_not_active"));
            }
        }
        if build_obj.get("composeOwner").and_then(Value::as_str) != Some("native-compose-v1")
            || required
                .iter()
                .any(|k| values.get(k).map(String::as_str) != Some("1"))
        {
            return Err(BackupError::new("native_compose_handoff_not_active"));
        }
        let has_mail_relay = rows.iter().any(|row| {
            row.pointer("/Config/Labels/com.docker.compose.service")
                .and_then(Value::as_str)
                == Some("mail-relay")
        });
        if !has_mail_relay {
            return Err(BackupError::new("native_compose_handoff_not_active"));
        }
        Ok(true)
    }

    fn validate_database(database: Option<&str>) -> Result<&str, BackupError> {
        let Some(db) = database else {
            return Err(BackupError::new("invalid_capture_database"));
        };
        if db.is_empty()
            || db.len() > 63
            || db.contains('=')
            || db.starts_with("postgres://")
            || db.starts_with("postgresql://")
            || db.chars().any(|ch| (ch as u32) < 32)
        {
            return Err(BackupError::new("invalid_capture_database"));
        }
        Ok(db)
    }

    fn sql_with(
        &self,
        operation: &str,
        database: Option<&str>,
        ops: &dyn SystemOps,
    ) -> Result<String, BackupError> {
        let query = self
            .queries
            .get(operation)
            .ok_or_else(|| BackupError::new("unknown_capture_operation"))?;
        let db = Self::validate_database(database)?;
        let output = ops.run_command(
            &[
                "docker",
                "exec",
                "-i",
                "-e",
                "PGOPTIONS=-c default_transaction_read_only=on",
                DB,
                "psql",
                "-U",
                "supabase_admin",
                "-d",
                db,
                "-X",
                "-qAt",
                "-v",
                "ON_ERROR_STOP=1",
            ],
            Some(query.as_bytes()),
            Duration::from_secs(300),
        )?;
        let text =
            String::from_utf8(output).map_err(|_| BackupError::new("invalid_capture_response"))?;
        Ok(text.trim().to_owned())
    }

    fn rows_with(&self, operation: &str, ops: &dyn SystemOps) -> Result<Vec<Value>, BackupError> {
        let output = self.sql_with(operation, Some("postgres"), ops)?;
        if output.is_empty() {
            return Ok(Vec::new());
        }
        let mut rows = Vec::new();
        for line in output.split('\n') {
            let val: Value = serde_json::from_str(line)
                .map_err(|_| BackupError::new("invalid_capture_response"))?;
            if !val.is_object() {
                return Err(BackupError::new("invalid_capture_response"));
            }
            rows.push(val);
        }
        Ok(rows)
    }

    fn database_inventory_with(
        &self,
        ops: &dyn SystemOps,
    ) -> Result<(Vec<Value>, u64), BackupError> {
        let mut databases = self.rows_with("databases", ops)?;
        let mut names = HashSet::new();
        let mut total = 0u64;
        for database in &mut databases {
            let Some(obj) = database.as_object_mut() else {
                return Err(BackupError::new("invalid_capture_response"));
            };
            let name = Self::validate_database(obj.get("name").and_then(Value::as_str))?.to_owned();
            if !names.insert(name) {
                return Err(BackupError::new("duplicate_capture_database"));
            }
            let Some(size_val) = obj.remove("sizeBytes") else {
                return Err(BackupError::new("invalid_capture_database_size"));
            };
            let Some(size) = size_val.as_u64() else {
                return Err(BackupError::new("invalid_capture_database_size"));
            };
            total = total
                .checked_add(size)
                .ok_or_else(|| BackupError::new("invalid_capture_database_size"))?;
        }
        for required in ["postgres", "_supabase", "template1"] {
            if !names.contains(required) {
                return Err(BackupError::new("required_databases_missing"));
            }
        }
        Ok((databases, total))
    }

    fn inspect_with(&mut self, ops: &dyn SystemOps) -> Result<String, BackupError> {
        let projects: [(&str, &[&str]); 2] = [
            ("luminovia-supabase", &SUPABASE_SERVICES),
            ("luminovia-portal", &PORTAL_SERVICES),
        ];
        let mut containers = Vec::new();
        for (project, base_expected) in projects {
            let filter = format!("label=com.docker.compose.project={project}");
            let names_out = ops.run_command(
                &[
                    "docker",
                    "ps",
                    "-a",
                    "--filter",
                    &filter,
                    "--format",
                    "{{.Names}}",
                ],
                None,
                Duration::from_secs(300),
            )?;
            let names_str = String::from_utf8(names_out)
                .map_err(|_| BackupError::new("unreviewed_service_inventory"))?;
            let names: Vec<&str> = names_str.lines().filter(|l| !l.is_empty()).collect();

            let rows: Vec<Value> = if names.is_empty() {
                Vec::new()
            } else {
                let mut cmd = vec!["docker", "inspect"];
                cmd.extend_from_slice(&names);
                let inspected = ops.run_command(&cmd, None, Duration::from_secs(300))?;
                serde_json::from_slice(&inspected)
                    .map_err(|_| BackupError::new("unreviewed_service_inventory"))?
            };

            let mut actual = BTreeSet::new();
            for row in &rows {
                let svc = row
                    .pointer("/Config/Labels/com.docker.compose.service")
                    .and_then(Value::as_str)
                    .ok_or_else(|| BackupError::new("unreviewed_service_inventory"))?;
                actual.insert(svc.to_owned());
            }

            let mut expected: BTreeSet<String> =
                base_expected.iter().map(|s| (*s).to_owned()).collect();
            if project == "luminovia-supabase" {
                if actual.contains("mail-relay") {
                    let config = self
                        .root
                        .join("source/deploy/hostinger/selfhost/compose.yml");
                    if let Ok(meta) = fs::symlink_metadata(&config)
                        && meta.is_file()
                        && !meta.file_type().is_symlink()
                        && let Ok(text) = fs::read_to_string(&config)
                        && text.lines().any(|line| {
                            line.strip_prefix("  mail-relay:")
                                .is_some_and(|rest| rest.trim().is_empty())
                        })
                    {
                        expected.insert("mail-relay".to_owned());
                    }
                }
                if self.native_compose_profile(&rows)? {
                    expected.remove("functions");
                    expected.insert("mail-relay".to_owned());
                    expected.insert("removal-auth".to_owned());
                    self.runtime_profile = "native-compose-schema-5".to_owned();
                }
            }
            if actual != expected || rows.len() != expected.len() {
                return Err(BackupError::new("unreviewed_service_inventory"));
            }
            containers.extend(rows);
        }

        self.containers = containers;
        let db_name = format!("/{DB}");
        let database = self
            .containers
            .iter()
            .find(|row| row.get("Name").and_then(Value::as_str) == Some(db_name.as_str()))
            .ok_or_else(|| BackupError::new("database_not_running_on_immutable_image"))?;
        let image = database
            .pointer("/Config/Image")
            .and_then(Value::as_str)
            .ok_or_else(|| BackupError::new("database_not_running_on_immutable_image"))?
            .to_owned();
        let running = database.pointer("/State/Running").and_then(Value::as_bool) == Some(true);
        if !is_valid_postgres_image(&image) || !running {
            return Err(BackupError::new("database_not_running_on_immutable_image"));
        }
        Ok(image)
    }

    fn recovery_image_evidence_with(
        &self,
        image: &str,
        ops: &dyn SystemOps,
    ) -> Result<Option<Value>, BackupError> {
        if LEGACY_IMAGES.contains(&image) {
            return Ok(None);
        }
        let proof_path = self
            .root
            .join("source/deploy/hostinger/selfhost/postgres-candidate-proof.json");
        if !proof_path.exists() {
            return Err(BackupError::new(
                "missing_installed_postgres_recovery_proof",
            ));
        }
        let proof_meta = fs::symlink_metadata(&proof_path)
            .map_err(|_| BackupError::new("unsafe_installed_postgres_recovery_proof"))?;
        if proof_meta.file_type().is_symlink()
            || !proof_meta.is_file()
            || proof_meta.len() > 1024 * 1024
        {
            return Err(BackupError::new("unsafe_installed_postgres_recovery_proof"));
        }
        let proof_text = fs::read_to_string(&proof_path)
            .map_err(|_| BackupError::new("unsafe_installed_postgres_recovery_proof"))?;
        let proof: Value = serde_json::from_str(&proof_text)
            .map_err(|_| BackupError::new("invalid_installed_postgres_recovery_proof"))?;

        let source_commit = proof
            .get("sourceCommit")
            .and_then(Value::as_str)
            .unwrap_or("");
        let source_image = proof
            .get("sourceImage")
            .and_then(Value::as_str)
            .unwrap_or("");
        let target_image = proof
            .get("targetImage")
            .and_then(Value::as_str)
            .unwrap_or("");
        let validation = proof.get("validation").and_then(Value::as_object);
        let flags = [
            "passed",
            "migrationSourcesExact",
            "existingCredentialsAndFileExact",
            "roleAndMembershipExact",
        ];

        let valid_proof = proof.get("schemaVersion").and_then(Value::as_i64) == Some(1)
            && proof.get("postgresMajor").and_then(Value::as_i64) == Some(17)
            && proof
                .get("requiresLiveDataPreflight")
                .and_then(Value::as_bool)
                == Some(true)
            && is_lower_hex(source_commit, 40)
            && is_valid_candidate_proof_image(source_image)
            && is_valid_candidate_proof_image(target_image)
            && source_image != target_image
            && target_image == image
            && validation.is_some_and(|v| {
                v.get("kind").and_then(Value::as_str) == Some("isolated-selfhost-upgrade-fixture")
                    && flags
                        .iter()
                        .all(|f| v.get(*f).and_then(Value::as_bool) == Some(true))
            });
        if !valid_proof {
            return Err(BackupError::new(
                "invalid_installed_postgres_recovery_proof",
            ));
        }

        let history = self.rows_with("journal", ops)?;
        if history.is_empty() || history.len() > 10000 {
            return Err(BackupError::new(
                "invalid_live_migration_recovery_inventory",
            ));
        }
        let dir = self.root.join("source/supabase/migrations");
        let dir_meta = fs::symlink_metadata(&dir)
            .map_err(|_| BackupError::new("live_migration_recovery_source_differs"))?;
        if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
            return Err(BackupError::new("live_migration_recovery_source_differs"));
        }

        let mut by_version: HashMap<String, Vec<(String, PathBuf)>> = HashMap::new();
        for entry in fs::read_dir(&dir)
            .map_err(|_| BackupError::new("live_migration_recovery_source_differs"))?
        {
            let entry =
                entry.map_err(|_| BackupError::new("live_migration_recovery_source_differs"))?;
            let fname = entry.file_name().to_string_lossy().into_owned();
            if fname.ends_with(".sql") && fname.len() >= 14 {
                by_version
                    .entry(fname[..14].to_owned())
                    .or_default()
                    .push((fname, entry.path()));
            }
        }

        let mut inventory: Vec<Value> = Vec::with_capacity(history.len());
        let mut previous = String::new();
        for entry in &history {
            let version = entry.get("version").and_then(Value::as_str);
            let statements = entry.get("statements").and_then(Value::as_array);
            let (Some(version), Some(statements)) = (version, statements) else {
                return Err(BackupError::new(
                    "invalid_live_migration_recovery_inventory",
                ));
            };
            if !is_ascii_digits(version, 14)
                || version <= previous.as_str()
                || statements.len() != 1
            {
                return Err(BackupError::new(
                    "invalid_live_migration_recovery_inventory",
                ));
            }
            let Some(stmt) = statements[0].as_str() else {
                return Err(BackupError::new(
                    "invalid_live_migration_recovery_inventory",
                ));
            };

            let matches = by_version.get(version).map(Vec::as_slice).unwrap_or(&[]);
            if matches.len() != 1 {
                return Err(BackupError::new("live_migration_recovery_source_differs"));
            }
            let (ref fname, ref fpath) = matches[0];
            if !is_valid_migration_filename(fname) {
                return Err(BackupError::new("live_migration_recovery_source_differs"));
            }
            let fmeta = fs::symlink_metadata(fpath)
                .map_err(|_| BackupError::new("live_migration_recovery_source_differs"))?;
            if fmeta.file_type().is_symlink() || !fmeta.is_file() {
                return Err(BackupError::new("live_migration_recovery_source_differs"));
            }
            let file_bytes = fs::read(fpath)
                .map_err(|_| BackupError::new("live_migration_recovery_source_differs"))?;
            let data = stmt.as_bytes();
            if file_bytes != data {
                return Err(BackupError::new("live_migration_recovery_source_differs"));
            }
            inventory.push(json!({
                "path": format!("supabase/migrations/{fname}"),
                "sha256": sha256_hex(data),
            }));
            previous = version.to_owned();
        }

        let Some(proven) = proof.get("migrationInventory").and_then(Value::as_array) else {
            return Err(BackupError::new("postgres_recovery_proof_history_differs"));
        };
        if proven.is_empty()
            || proven.len() > inventory.len()
            || proven.as_slice() != &inventory[..proven.len()]
            || proven.iter().any(|e| {
                e.as_object().is_none_or(|o| {
                    o.len() != 2 || !o.contains_key("path") || !o.contains_key("sha256")
                })
            })
        {
            return Err(BackupError::new("postgres_recovery_proof_history_differs"));
        }

        let proven_bytes = serde_json::to_vec(proven)
            .map_err(|_| BackupError::new("postgres_recovery_proof_inventory_digest_differs"))?;
        if proof
            .get("migrationInventorySha256")
            .and_then(Value::as_str)
            != Some(sha256_hex(&proven_bytes).as_str())
        {
            return Err(BackupError::new(
                "postgres_recovery_proof_inventory_digest_differs",
            ));
        }

        let rel_proof = proof_path
            .strip_prefix(&self.host_root)
            .map_err(|_| BackupError::new("unsafe_installed_postgres_recovery_proof"))?;
        let rel_posix = posix_archive_name(rel_proof)?;
        Ok(Some(json!({
            "format": "luminovia-installed-postgres-recovery-proof-v1",
            "proofText": proof_text,
            "proofPath": rel_posix,
            "proofSha256": digest_file(&proof_path)?,
            "appliedMigrationInventory": inventory,
        })))
    }

    /// Capture recovery roots and writable mounts while explicitly excluding reconstructible caches.
    fn paths(&self) -> Result<RecoveryPaths, BackupError> {
        let mut paths = Vec::new();
        for name in [
            "source",
            "www",
            "private",
            "control",
            "data/storage",
            "data/mailpit",
        ] {
            paths.push(self.root.join(name));
        }
        for name in ["postgresql.auto.conf", "pg_hba.conf", "pg_ident.conf"] {
            let p = self.root.join("data/postgres").join(name);
            if p.exists() && !fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
                paths.push(p);
            }
        }
        for name in [
            "etc",
            "root",
            "home",
            "usr/local",
            "var/spool",
            "var/mail",
            "var/lib/systemd",
        ] {
            let p = self.host_root.join(name);
            if p.exists() {
                paths.push(p);
            }
        }

        let mut volumes = Vec::new();
        let mut excluded = Vec::new();
        for row in &self.containers {
            let Some(mounts) = row.get("Mounts").and_then(Value::as_array) else {
                continue;
            };
            for mount in mounts {
                let mount_type = mount.get("Type").and_then(Value::as_str).unwrap_or("");
                if mount_type == "volume" {
                    let dest = mount
                        .get("Destination")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if REBUILDABLE_VOLUMES.contains(&dest) {
                        excluded.push(json!({
                            "volume": mount.get("Name").cloned().unwrap_or(Value::Null),
                            "destination": dest,
                            "reason": "Reconstructible dependency/signature cache; pull pinned image and refresh signatures before accepting uploads.",
                        }));
                    } else {
                        let source_str = mount.get("Source").and_then(Value::as_str).unwrap_or("");
                        if !is_valid_volume_source(source_str) {
                            return Err(BackupError::new("unsafe_named_volume_source"));
                        }
                        paths.push(PathBuf::from(source_str));
                        volumes.push(json!({
                            "name": mount.get("Name").cloned().unwrap_or(Value::Null),
                            "source": source_str,
                            "destination": dest,
                            "container": row.get("Name").cloned().unwrap_or(Value::Null),
                        }));
                    }
                } else if mount.get("RW").and_then(Value::as_bool) == Some(true) {
                    let source_str = mount.get("Source").and_then(Value::as_str).unwrap_or("");
                    let source = PathBuf::from(source_str);
                    if self.runtime_profile == "native-compose-schema-5" && mount_type == "bind" {
                        let svc = row
                            .pointer("/Config/Labels/com.docker.compose.service")
                            .and_then(Value::as_str);
                        let proj = row
                            .pointer("/Config/Labels/com.docker.compose.project")
                            .and_then(Value::as_str);
                        let dest = mount
                            .get("Destination")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let is_allowed_socket = proj == Some("luminovia-supabase")
                            && matches!(
                                (svc, source_str, dest),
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
                            && source.is_dir()
                            && source.canonicalize().ok().as_ref() == Some(&source);
                        if is_allowed_socket {
                            continue;
                        }
                    }
                    if !source.starts_with(&self.root) {
                        return Err(BackupError::new("uncovered_writable_bind_mount"));
                    }
                }
            }
        }

        for path in &paths {
            let Ok(meta) = fs::symlink_metadata(path) else {
                return Err(BackupError::new("missing_or_symlinked_recovery_root"));
            };
            if meta.file_type().is_symlink() {
                return Err(BackupError::new("missing_or_symlinked_recovery_root"));
            }
        }

        let unique: BTreeSet<PathBuf> = paths.into_iter().collect();
        Ok((unique.into_iter().collect(), volumes, excluded))
    }

    /// Exclude recursive backups, recovery identities, temporary rollback state, and checkout caches.
    fn excluded(&self, path: &Path) -> bool {
        if path.extension() == Some(OsStr::new("agekey")) {
            return true;
        }
        if path == self.destination || path.starts_with(&self.destination) {
            return true;
        }
        let private = self.root.join("private");
        if let Ok(relative) = path.strip_prefix(&private) {
            let excluded_parts = [
                "update-backups",
                "complete-backups",
                "staging",
                "rollback",
                "release-cache",
            ];
            if relative.components().any(|c| {
                c.as_os_str()
                    .to_str()
                    .is_some_and(|s| excluded_parts.contains(&s))
            }) {
                return true;
            }
            if path
                .extension()
                .and_then(OsStr::to_str)
                .is_some_and(|ext| matches!(ext, "age" | "tar" | "tgz" | "zip"))
            {
                return true;
            }
        }
        if let Ok(relative) = path.strip_prefix(self.root.join("source"))
            && relative.components().any(|c| {
                c.as_os_str()
                    .to_str()
                    .is_some_and(|s| matches!(s, ".git" | ".local" | "node_modules"))
            })
        {
            return true;
        }
        if let Ok(relative) = path.strip_prefix(self.host_root.join("root"))
            && relative.components().any(|c| {
                c.as_os_str()
                    .to_str()
                    .is_some_and(|s| matches!(s, ".cache" | ".npm" | ".cargo" | ".rustup"))
            })
        {
            return true;
        }
        false
    }

    /// Walk unique inventory paths with `symlink_metadata`; skip sockets and reject special files.
    fn walk_each<F>(&self, roots: &[PathBuf], mut visit: F) -> Result<(), BackupError>
    where
        F: FnMut(&Path, &fs::Metadata) -> Result<(), BackupError>,
    {
        let mut seen = HashSet::new();
        for root in roots {
            let mut todo = vec![root.clone()];
            while let Some(path) = todo.pop() {
                if !seen.insert(path.clone()) || self.excluded(&path) {
                    continue;
                }
                let state = fs::symlink_metadata(&path)
                    .map_err(|_| BackupError::new("unsupported_recovery_file_type"))?;
                let ft = state.file_type();
                #[cfg(unix)]
                {
                    if ft.is_socket() {
                        continue;
                    }
                }
                if !(ft.is_file() || ft.is_dir() || ft.is_symlink()) {
                    return Err(BackupError::new("unsupported_recovery_file_type"));
                }
                visit(&path, &state)?;
                if ft.is_dir() {
                    let mut children: Vec<PathBuf> = fs::read_dir(&path)
                        .map_err(|_| BackupError::new("unsupported_recovery_file_type"))?
                        .filter_map(Result::ok)
                        .map(|e| e.path())
                        .collect();
                    children.sort();
                    children.reverse();
                    todo.extend(children);
                }
            }
        }
        Ok(())
    }

    /// Acquire the maintenance marker exclusively and stop only previously running known writers.
    fn quiesce_with(&mut self, ops: &dyn SystemOps) -> Result<(), BackupError> {
        if fs::symlink_metadata(&self.maintenance).is_ok() {
            return Err(BackupError::new("maintenance_already_active"));
        }
        let mut file = open_private_new(&self.maintenance, 0o600)
            .map_err(|_| BackupError::new("maintenance_already_active"))?;
        file.write_all(b"Daily encrypted recovery backup.\n")
            .and_then(|_| file.flush())
            .map_err(|_| BackupError::new("maintenance_already_active"))?;
        drop(file);
        #[cfg(unix)]
        {
            fs::set_permissions(&self.maintenance, fs::Permissions::from_mode(0o600))
                .map_err(|_| BackupError::new("maintenance_already_active"))?;
        }
        self.flag_owned = true;

        let mut ordered = self.containers.clone();
        let web_name = format!("/{WEB}");
        ordered
            .sort_by_key(|row| row.get("Name").and_then(Value::as_str) == Some(web_name.as_str()));

        let db_name = format!("/{DB}");
        let gw_name = format!("/{GW}");
        for row in &ordered {
            let name = row.get("Name").and_then(Value::as_str).unwrap_or("");
            let running = row.pointer("/State/Running").and_then(Value::as_bool) == Some(true);
            if name != db_name && name != gw_name && running {
                let svc = name.trim_start_matches('/').to_owned();
                self.stopped.push(svc.clone());
                ops.run_command(
                    &["docker", "stop", "--time", "45", &svc],
                    None,
                    Duration::from_secs(90),
                )?;
            }
        }

        let writers = self.rows_with("clients", ops)?;
        if !writers.is_empty() {
            return Err(BackupError::new("database_clients_remain_after_quiescence"));
        }
        Ok(())
    }

    /// Resume only services stopped by this backup, in dependency order, and verify their health.
    fn resume_with(&mut self, ops: &dyn SystemOps) -> Result<(), BackupError> {
        let mut failures: Vec<String> = Vec::new();
        let order = [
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
        for service in order {
            let suffix = format!("-{service}-1");
            let found = self.stopped.iter().find(|n| {
                n.ends_with(&suffix) && !(service == "auth" && n.ends_with("-removal-auth-1"))
            });
            if let Some(name) = found
                && ops
                    .run_command(&["docker", "start", name], None, Duration::from_secs(300))
                    .is_err()
            {
                failures.push(name.clone());
            }
        }

        let deadline = Instant::now() + Duration::from_secs(300);
        while !self.stopped.is_empty() && failures.is_empty() {
            let mut cmd = vec!["docker", "inspect"];
            let refs: Vec<&str> = self.stopped.iter().map(String::as_str).collect();
            cmd.extend_from_slice(&refs);
            let inspected = ops.run_command(&cmd, None, Duration::from_secs(300))?;
            let rows: Vec<Value> = serde_json::from_slice(&inspected)
                .map_err(|_| BackupError::new("previously_running_services_failed_to_resume"))?;
            let all_healthy = rows.iter().all(|row| {
                let running = row.pointer("/State/Running").and_then(Value::as_bool) == Some(true);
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
                failures.push("readiness".to_owned());
                break;
            }
            ops.sleep(Duration::from_secs(2));
        }

        if !failures.is_empty() {
            return Err(BackupError::new(
                "previously_running_services_failed_to_resume",
            ));
        }
        if self.flag_owned {
            let _ = fs::remove_file(&self.maintenance);
            self.flag_owned = false;
        }
        self.stopped.clear();
        Ok(())
    }

    /// Stream file bytes and original metadata/xattrs into the encrypted archive and catalog.
    fn archive_files_with(
        &self,
        roots: &[PathBuf],
        path: &Path,
        recipient: &str,
        ops: &dyn SystemOps,
    ) -> Result<(Value, Vec<Value>), BackupError> {
        let mut part = EncryptedPart::new(path, recipient, &self.age, self.reserve, ops)?;
        let mut files = Vec::new();

        let archive_res = (|| -> Result<(), BackupError> {
            let mut gz = GzBuilder::new()
                .mtime(0)
                .write(&mut part, Compression::fast());

            #[cfg_attr(not(unix), allow(unused_mut))]
            let mut seen_inodes: HashMap<(u64, u64), String> = HashMap::new();
            #[cfg(not(unix))]
            let _ = &seen_inodes;

            self.walk_each(roots, |source, state| {
                let name = posix_archive_name(source)?;
                let ft = state.file_type();
                let is_dir = ft.is_dir();
                let is_symlink = ft.is_symlink();
                #[cfg_attr(not(unix), allow(unused_variables))]
                let is_reg = ft.is_file();

                let (mode, uid, gid, mtime) = entry_metadata_fields(state, is_dir);
                let attributes = read_xattrs(source)?;
                let xattrs_json = serde_json::to_string(&attributes)
                    .map_err(|_| BackupError::new("extended_attribute_capture_failed"))?;

                #[cfg_attr(not(unix), allow(unused_mut))]
                let mut hardlink_target: Option<String> = None;
                #[cfg(unix)]
                if is_reg && state.nlink() > 1 {
                    let key = (state.dev(), state.ino());
                    if let Some(existing) = seen_inodes.get(&key) {
                        hardlink_target = Some(existing.clone());
                    } else {
                        seen_inodes.insert(key, name.clone());
                    }
                }
                #[cfg(not(unix))]
                let _ = &seen_inodes;

                let (kind_str, typeflag, size, link_str) = if let Some(target) = hardlink_target {
                    ("hardlink", b'1', 0u64, target)
                } else if is_dir {
                    ("directory", b'5', 0u64, String::new())
                } else if is_symlink {
                    let target = fs::read_link(source)
                        .map_err(|_| BackupError::new("unsupported_recovery_file_type"))?;
                    let link_str = target.to_string_lossy().replace('\\', "/");
                    ("symlink", b'2', 0u64, link_str)
                } else {
                    ("file", b'0', state.len(), String::new())
                };

                let entry_meta = TarEntryMeta {
                    name: &name,
                    linkname: &link_str,
                    typeflag,
                    mode,
                    uid,
                    gid,
                    size,
                    mtime,
                    xattrs_json: &xattrs_json,
                };
                write_tar_header_with_pax(&mut gz, &entry_meta).map_err(map_part_write_err)?;

                let mut item = json!({
                    "path": name,
                    "mode": mode,
                    "uid": uid,
                    "gid": gid,
                    "type": kind_str,
                    "bytes": size,
                    "link": link_str,
                    "xattrs": attributes,
                });

                if kind_str == "file" {
                    let mut src_file = File::open(source)
                        .map_err(|_| BackupError::new("source_file_changed_during_backup"))?;
                    let mut file_hash = Sha256::new();
                    let mut written = 0u64;
                    let mut buf = vec![0u8; 64 * 1024];
                    loop {
                        let n = src_file
                            .read(&mut buf)
                            .map_err(|_| BackupError::new("source_file_changed_during_backup"))?;
                        if n == 0 {
                            break;
                        }
                        written = written
                            .checked_add(n as u64)
                            .ok_or_else(|| BackupError::new("source_file_changed_during_backup"))?;
                        if written > size {
                            return Err(BackupError::new("source_file_changed_during_backup"));
                        }
                        file_hash.update(&buf[..n]);
                        gz.write_all(&buf[..n]).map_err(map_part_write_err)?;
                    }
                    if written != size {
                        return Err(BackupError::new("source_file_changed_during_backup"));
                    }
                    write_tar_padding(&mut gz, size).map_err(map_part_write_err)?;
                    let after = fs::symlink_metadata(source)
                        .map_err(|_| BackupError::new("source_file_changed_during_backup"))?;
                    if !source_snapshot_unchanged(state, &after) {
                        return Err(BackupError::new("source_file_changed_during_backup"));
                    }
                    if let Some(obj) = item.as_object_mut() {
                        obj.insert(
                            "sha256".to_owned(),
                            Value::String(format!("{:x}", file_hash.finalize())),
                        );
                    }
                }
                files.push(item);
                Ok(())
            })?;

            gz.write_all(&[0u8; 1024]).map_err(map_part_write_err)?;
            gz.finish()
                .map_err(map_part_write_err)?
                .flush()
                .map_err(map_part_write_err)?;
            Ok(())
        })();

        if let Err(err) = archive_res {
            part.abort();
            return Err(err);
        }

        let part_meta = part.finish()?;
        Ok((part_meta, files))
    }

    fn load_extension_recovery(&self) -> Result<Value, BackupError> {
        let text = fs::read_to_string(&self.extension_recovery_path)
            .map_err(|_| BackupError::new("invalid_extension_recovery_baseline"))?;
        let extension_recovery: Value = serde_json::from_str(&text)
            .map_err(|_| BackupError::new("invalid_extension_recovery_baseline"))?;
        if extension_recovery.get("format").and_then(Value::as_str)
            != Some("luminovia-extension-recovery-v1")
        {
            return Err(BackupError::new("invalid_extension_recovery_baseline"));
        }
        let files = extension_recovery
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| BackupError::new("invalid_extension_recovery_baseline"))?;
        for item in files.values() {
            let b64 = item
                .get("base64")
                .and_then(Value::as_str)
                .ok_or_else(|| BackupError::new("invalid_extension_recovery_baseline"))?;
            let expected_sha = item
                .get("sha256")
                .and_then(Value::as_str)
                .ok_or_else(|| BackupError::new("invalid_extension_recovery_baseline"))?;
            let expected_bytes = item
                .get("bytes")
                .and_then(Value::as_u64)
                .ok_or_else(|| BackupError::new("invalid_extension_recovery_baseline"))?;
            let content = BASE64_STANDARD
                .decode(b64.as_bytes())
                .map_err(|_| BackupError::new("invalid_extension_recovery_baseline"))?;
            if sha256_hex(&content) != expected_sha || content.len() as u64 != expected_bytes {
                return Err(BackupError::new(
                    "extension_recovery_baseline_checksum_differs",
                ));
            }
        }
        Ok(extension_recovery)
    }

    /// Capture the complete encrypted set under quiescence and accept it only with a completed manifest.
    fn create_with(&mut self, ops: &dyn SystemOps) -> Result<Value, BackupError> {
        self.queries = capture_plan(&self.plan_path, &self.plan_sha256)?;
        private_dir(&self.control)?;
        private_dir(&self.destination)?;
        let recipient_file = self.control.join("recipient.txt");
        private_file(&recipient_file)?;
        let recipient = fs::read_to_string(&recipient_file)
            .map_err(|_| BackupError::new("unsafe_private_file"))?
            .trim()
            .to_owned();
        if !is_valid_recipient(&recipient) {
            return Err(BackupError::new("invalid_public_age_recipient"));
        }

        let image = self.inspect_with(ops)?;
        let recovery_evidence = self.recovery_image_evidence_with(&image, ops)?;
        let (roots, volumes, excluded) = self.paths()?;
        let (mut databases, database_bytes) = self.database_inventory_with(ops)?;
        if !self.rows_with("tablespaces", ops)?.is_empty() {
            return Err(BackupError::new(
                "custom_tablespaces_require_reviewed_coverage",
            ));
        }

        let mut file_bytes = 0u64;
        self.walk_each(&roots, |_, state| {
            if state.file_type().is_file() {
                file_bytes = file_bytes.saturating_add(state.len());
            }
            Ok(())
        })?;
        let estimate = file_bytes.saturating_add(database_bytes.saturating_mul(2));
        let headroom = estimate
            .saturating_add(estimate / 10)
            .saturating_add(16 * 1024 * 1024);
        make_room(&self.destination, headroom, self.reserve, ops)?;

        let stamp = Timestamp::now().strftime("%Y%m%dT%H%M%SZ");
        let name = format!("{stamp}-{}", random_hex_12());
        let partial = self.destination.join(format!("{name}.partial"));
        let final_dir = self.destination.join(&name);
        private_dir(&partial)?;
        let started = utc();

        let extension_recovery = self.load_extension_recovery()?;
        let mut catalog_parts = Map::new();

        let quiesce_deadline = Instant::now() + Duration::from_secs(180);

        let capture_res = (|| -> Result<CaptureSnapshot, BackupError> {
            self.quiesce_with(ops)?;
            if Instant::now() > quiesce_deadline {
                return Err(BackupError::new("quiescence_time_budget_exceeded"));
            }
            let pg_config = Value::Array(self.rows_with("configuration", ops)?);
            let pg_settings = self.rows_with("settings", ops)?;
            let pkg_inv = String::from_utf8(ops.run_command(
                &[
                    "dpkg-query",
                    "-W",
                    "-f=${binary:Package}\\t${Version}\\t${Architecture}\\n",
                ],
                None,
                Duration::from_secs(300),
            )?)
            .map_err(|_| BackupError::new("command_failed_dpkg-query"))?;
            let manual_pkgs = String::from_utf8(ops.run_command(
                &["apt-mark", "showmanual"],
                None,
                Duration::from_secs(300),
            )?)
            .map_err(|_| BackupError::new("command_failed_apt-mark"))?;
            let unit_inv = String::from_utf8(ops.run_command(
                &["systemctl", "list-unit-files", "--no-pager", "--no-legend"],
                None,
                Duration::from_secs(300),
            )?)
            .map_err(|_| BackupError::new("command_failed_systemctl"))?;

            let mut images: BTreeSet<String> = BTreeSet::new();
            for row in &self.containers {
                if let Some(img) = row.get("Image").and_then(Value::as_str) {
                    images.insert(img.to_owned());
                }
            }
            let mut img_cmd = vec!["docker", "image", "inspect"];
            let img_refs: Vec<&str> = images.iter().map(String::as_str).collect();
            img_cmd.extend_from_slice(&img_refs);
            let img_inv: Value = serde_json::from_slice(&ops.run_command(
                &img_cmd,
                None,
                Duration::from_secs(300),
            )?)
            .map_err(|_| BackupError::new("command_failed_docker"))?;

            if Instant::now() > quiesce_deadline {
                return Err(BackupError::new("quiescence_time_budget_exceeded"));
            }
            let globals_meta = encrypt_command(
                &[
                    "docker",
                    "exec",
                    DB,
                    "pg_dumpall",
                    "-U",
                    "supabase_admin",
                    "--globals-only",
                ],
                &partial.join("globals.sql.age"),
                &recipient,
                &self.age,
                self.reserve,
                ops,
            )?;
            catalog_parts.insert("globals.sql.age".to_owned(), globals_meta);

            for (index, database) in databases.iter_mut().enumerate() {
                if Instant::now() > quiesce_deadline {
                    return Err(BackupError::new("quiescence_time_budget_exceeded"));
                }
                let db_name = database
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| BackupError::new("invalid_capture_database"))?
                    .to_owned();
                let part_name = format!("database-{index:03}.dump.age");
                let before_summary: Value =
                    serde_json::from_str(&self.sql_with("summary", Some(&db_name), ops)?)
                        .map_err(|_| BackupError::new("invalid_capture_response"))?;
                let part_meta = encrypt_command(
                    &[
                        "docker",
                        "exec",
                        DB,
                        "pg_dump",
                        "-U",
                        "supabase_admin",
                        "-d",
                        &db_name,
                        "--format=custom",
                        "--no-password",
                    ],
                    &partial.join(&part_name),
                    &recipient,
                    &self.age,
                    self.reserve,
                    ops,
                )?;
                let after_summary: Value =
                    serde_json::from_str(&self.sql_with("summary", Some(&db_name), ops)?)
                        .map_err(|_| BackupError::new("invalid_capture_response"))?;
                if before_summary != after_summary {
                    return Err(BackupError::new("database_changed_during_quiescent_backup"));
                }
                if let Some(obj) = database.as_object_mut() {
                    obj.insert("part".to_owned(), Value::String(part_name.clone()));
                    obj.insert("summary".to_owned(), before_summary);
                }
                catalog_parts.insert(part_name, part_meta);
            }

            if Instant::now() > quiesce_deadline {
                return Err(BackupError::new("quiescence_time_budget_exceeded"));
            }
            let (files_meta, files) = self.archive_files_with(
                &roots,
                &partial.join("files.tar.gz.age"),
                &recipient,
                ops,
            )?;
            catalog_parts.insert("files.tar.gz.age".to_owned(), files_meta);

            Ok((
                pg_config,
                pg_settings,
                pkg_inv,
                manual_pkgs,
                unit_inv,
                img_inv,
                files,
            ))
        })();

        let resume_res = self.resume_with(ops);
        let (pg_config, pg_settings, pkg_inv, manual_pkgs, unit_inv, img_inv, files) =
            match (capture_res, resume_res) {
                (Ok(val), Ok(())) => val,
                (Err(err), Ok(())) | (Ok(_), Err(err)) | (Err(_), Err(err)) => {
                    write_json(
                        &self.status,
                        &json!({
                            "format": FORMAT,
                            "status": "failed",
                            "failedAt": utc(),
                            "errorCode": err.code(),
                            "manualRecoveryRequired": !self.stopped.is_empty(),
                        }),
                    )?;
                    let _ = fs::remove_dir_all(&partial);
                    return Err(err);
                }
            };

        let catalog = json!({
            "extensionRecovery": extension_recovery,
            "postgresRecoveryEvidence": recovery_evidence,
            "format": FORMAT,
            "startedAt": started,
            "completedAt": utc(),
            "image": image,
            "databases": databases,
            "volumes": volumes,
            "excludedReconstructibleVolumes": excluded,
            "parts": Value::Object(catalog_parts.clone()),
            "containerConfiguration": self.containers,
            "postgresConfiguration": pg_config,
            "postgresEffectiveSettings": pg_settings,
            "packageInventory": pkg_inv,
            "manualPackages": manual_pkgs,
            "unitInventory": unit_inv,
            "imageInventory": img_inv,
            "files": files,
            "quiescence": "All previously-running application writers, Mailpit and Caddy stopped; PostgreSQL logical dumps only; unexpected database clients cause failure.",
            "reconstruction": "OS packages and pinned Docker images are recorded, not duplicated as OS binaries or image layers. Dependency caches must be regenerated. Non-connectable pristine template0 is recreated by the exact PostgreSQL image. No live PGDATA tar is a recovery method.",
        });

        let catalog_bytes = serde_json::to_vec(&catalog)
            .map_err(|_| BackupError::new("backup_failed_private_details_withheld"))?;
        let mut cat_part = EncryptedPart::new(
            &partial.join("catalog.json.age"),
            &recipient,
            &self.age,
            self.reserve,
            ops,
        )?;
        let cat_meta = (|| -> Result<Value, BackupError> {
            cat_part
                .write_all(&catalog_bytes)
                .map_err(map_part_write_err)?;
            cat_part.finish()
        })();
        let cat_meta = match cat_meta {
            Ok(m) => m,
            Err(e) => {
                let _ = fs::remove_dir_all(&partial);
                return Err(e);
            }
        };

        let mut parts_manifest = Map::new();
        let mut total_cipher_bytes = 0u64;
        for (part_name, item) in &catalog_parts {
            let sha = item["sha256"].clone();
            let bytes = item["bytes"].as_u64().unwrap_or(0);
            total_cipher_bytes += bytes;
            parts_manifest.insert(part_name.clone(), json!({ "sha256": sha, "bytes": bytes }));
        }
        let cat_bytes_val = cat_meta["bytes"].as_u64().unwrap_or(0);
        total_cipher_bytes += cat_bytes_val;
        parts_manifest.insert(
            "catalog.json.age".to_owned(),
            json!({ "sha256": cat_meta["sha256"], "bytes": cat_bytes_val }),
        );

        let manifest = json!({
            "format": FORMAT,
            "status": "complete",
            "startedAt": started,
            "completedAt": utc(),
            "databaseCount": databases.len(),
            "parts": Value::Object(parts_manifest.clone()),
            "encryption": "age X25519; VPS public recipient only; identity retained separately off the VPS",
            "verification": "All age producers exited successfully and ciphertext SHA256/lengths verified. Actual decrypt+restore is a separate desktop drill, not a daily VPS claim.",
            "offSite": false,
        });
        write_json(&partial.join("manifest.json"), &manifest)?;
        verify_complete(&partial)?;
        fs::rename(&partial, &final_dir)
            .map_err(|_| BackupError::new("unsafe_private_directory"))?;
        sync_directory(&self.destination)
            .map_err(|_| BackupError::new("unsafe_private_directory"))?;
        prune_after_success(&self.destination, self.reserve, ops)?;
        write_json(
            &self.status,
            &json!({
                "format": FORMAT,
                "status": "complete",
                "lastSuccessAt": utc(),
                "lastBackup": name,
                "ciphertextBytes": total_cipher_bytes,
                "manualRecoveryRequired": false,
                "offSite": false,
                "desktopDecryptRestoreVerified": false,
            }),
        )?;

        Ok(json!({
            "status": "complete",
            "backup": name,
            "parts": parts_manifest.len(),
            "offSite": false,
        }))
    }

    fn fresh_with(
        &self,
        max_age_hours: u64,
        verify_fn: &mut dyn FnMut(&Path) -> Result<Value, BackupError>,
    ) -> bool {
        if !self.destination.exists() {
            return false;
        }
        let Ok(candidates) = backup_set_candidates(&self.destination) else {
            return false;
        };
        let now = Timestamp::now();
        let max_age = SignedDuration::from_hours(max_age_hours as i64);
        let recent = |manifest: &Value| -> bool {
            let Some(completed) = manifest.get("completedAt").and_then(Value::as_str) else {
                return false;
            };
            let Ok(stamp) = completed.parse::<Timestamp>() else {
                return false;
            };
            let elapsed = stamp.duration_until(now);
            elapsed >= SignedDuration::ZERO && elapsed <= max_age
        };

        for path in candidates.into_iter().rev() {
            let Ok(manifest) = read_backup_manifest(&path) else {
                continue;
            };
            if !recent(&manifest) {
                continue;
            }
            if let Ok(verified) = verify_fn(&path)
                && recent(&verified)
            {
                return true;
            }
        }
        false
    }

    /// A recent, hash-verified set passes even when a later candidate is unusable.
    fn fresh(&self, max_age_hours: u64) -> bool {
        self.fresh_with(max_age_hours, &mut verify_complete)
    }

    /// Acquire the global lock before the updater lock; enforce reboot/space gates and resume services.
    fn execute_with(
        &mut self,
        lock_wait_secs: u64,
        ensure_fresh_hours: Option<u64>,
        #[cfg_attr(not(unix), allow(unused_variables))] ops: &dyn SystemOps,
        create_fn: &mut dyn FnMut(&mut Self) -> Result<Value, BackupError>,
    ) -> Result<Value, BackupError> {
        struct LockStack(Vec<File>);
        impl Drop for LockStack {
            fn drop(&mut self) {
                while let Some(f) = self.0.pop() {
                    drop(f);
                }
            }
        }

        let mut locks = LockStack(Vec::new());
        #[cfg_attr(not(unix), allow(unused_variables))]
        let deadline = Instant::now() + Duration::from_secs(lock_wait_secs);

        for path in [self.global_lock.clone(), self.lock.clone()] {
            let parent = path
                .parent()
                .ok_or_else(|| BackupError::new("unsafe_global_lock_directory"))?;
            if path == self.lock {
                private_dir(parent)?;
            } else {
                let pmeta = fs::symlink_metadata(parent)
                    .map_err(|_| BackupError::new("unsafe_global_lock_directory"))?;
                if !pmeta.is_dir() || pmeta.file_type().is_symlink() {
                    return Err(BackupError::new("unsafe_global_lock_directory"));
                }
            }

            let file = open_private_lock(&path)
                .map_err(|_| BackupError::new("unsafe_maintenance_lock"))?;
            let state = file
                .metadata()
                .map_err(|_| BackupError::new("unsafe_maintenance_lock"))?;
            if !state.is_file() {
                return Err(BackupError::new("unsafe_maintenance_lock"));
            }
            #[cfg(unix)]
            {
                if state.uid() != geteuid().as_raw() {
                    return Err(BackupError::new("unsafe_maintenance_lock"));
                }
                file.set_permissions(fs::Permissions::from_mode(0o600))
                    .map_err(|_| BackupError::new("unsafe_maintenance_lock"))?;

                loop {
                    match flock(&file, FlockOperation::NonBlockingLockExclusive) {
                        Ok(()) => break,
                        Err(Errno::WOULDBLOCK) => {
                            if Instant::now() >= deadline {
                                return Err(BackupError::new("coordinated_maintenance_lock_busy"));
                            }
                            ops.sleep(Duration::from_secs(2));
                        }
                        Err(_) => return Err(BackupError::new("unsafe_maintenance_lock")),
                    }
                }
            }
            locks.0.push(file);
        }

        if let Some(hours) = ensure_fresh_hours
            && self.fresh(hours)
        {
            return Ok(freshness_receipt(hours));
        }
        if fs::symlink_metadata(&self.reboot_pending).is_ok() {
            return Err(BackupError::new("reboot_pending"));
        }
        create_fn(self)
    }

    fn execute(
        &mut self,
        lock_wait_secs: u64,
        ensure_fresh_hours: Option<u64>,
    ) -> Result<Value, BackupError> {
        self.execute_with(lock_wait_secs, ensure_fresh_hours, &RealOps, &mut |this| {
            this.create_with(&RealOps)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use std::cell::RefCell;

    const GIB: u64 = 1024 * 1024 * 1024;

    type OpsHandler = Box<dyn Fn(&[&str], Option<&[u8]>) -> Result<Vec<u8>, BackupError>>;

    struct MockOps {
        handler: OpsHandler,
        free: RefCell<u64>,
        on_sleep: Option<Box<dyn Fn(Duration)>>,
    }

    impl MockOps {
        fn new(
            handler: impl Fn(&[&str], Option<&[u8]>) -> Result<Vec<u8>, BackupError> + 'static,
        ) -> Self {
            Self {
                handler: Box::new(handler),
                free: RefCell::new(64 * GIB),
                on_sleep: None,
            }
        }
    }

    impl SystemOps for MockOps {
        fn run_command(
            &self,
            arguments: &[&str],
            input: Option<&[u8]>,
            _timeout: Duration,
        ) -> Result<Vec<u8>, BackupError> {
            (self.handler)(arguments, input)
        }

        fn disk_free(&self, _path: &Path) -> Result<u64, BackupError> {
            Ok(*self.free.borrow())
        }

        fn sleep(&self, duration: Duration) {
            if let Some(ref f) = self.on_sleep {
                f(duration);
            }
        }
    }

    struct Fixture {
        _temp: tempfile::TempDir,
        root: PathBuf,
        destination: PathBuf,
        portal: PathBuf,
        backup: CompleteBackup,
    }

    impl Fixture {
        fn new() -> Self {
            let temp = tempfile::Builder::new()
                .prefix("luminovia-backup-test-")
                .tempdir()
                .unwrap();
            let root = temp.path().to_path_buf();
            let destination = root.join("sets");
            private_dir(&destination).unwrap();
            let portal = root.join("portal");
            fs::create_dir_all(portal.join("www")).unwrap();
            let backup = CompleteBackup::new(&portal, &destination, "age", 0, &root.join("host"));
            Self {
                _temp: temp,
                root,
                destination,
                portal,
                backup,
            }
        }

        fn postgres_proof_fixture(&mut self) -> (String, Value, PathBuf, Vec<Value>) {
            self.backup.host_root = self.root.join("host");
            self.backup.root = self.backup.host_root.join("opt/luminovia-portal");
            let source = self.backup.root.join("source");
            let dir = source.join("supabase/migrations");
            fs::create_dir_all(&dir).unwrap();

            let mut history = Vec::new();
            for (version, title) in [("20260101000000", "first"), ("20260102000000", "second")] {
                let text = format!("-- Fictional {title} SQL\n");
                fs::write(dir.join(format!("{version}_{title}.sql")), &text).unwrap();
                history.push(json!({ "version": version, "statements": [text] }));
            }

            let inventory = vec![json!({
                "path": "supabase/migrations/20260101000000_first.sql",
                "sha256": sha256_hex(history[0]["statements"][0].as_str().unwrap().as_bytes()),
            })];
            let target = format!("supabase/postgres:17.13.0.000@sha256:{}", "a".repeat(64));
            let inv_sha = sha256_hex(&serde_json::to_vec(&inventory).unwrap());
            let proof = json!({
                "schemaVersion": 1,
                "postgresMajor": 17,
                "requiresLiveDataPreflight": true,
                "sourceCommit": "b".repeat(40),
                "sourceImage": format!("supabase/postgres:17.12.0.000@sha256:{}", "c".repeat(64)),
                "targetImage": target,
                "migrationInventory": inventory,
                "migrationInventorySha256": inv_sha,
                "validation": {
                    "kind": "isolated-selfhost-upgrade-fixture",
                    "passed": true,
                    "migrationSourcesExact": true,
                    "existingCredentialsAndFileExact": true,
                    "roleAndMembershipExact": true,
                },
            });
            let path = source.join("deploy/hostinger/selfhost/postgres-candidate-proof.json");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, serde_json::to_string(&proof).unwrap()).unwrap();
            (target, proof, path, history)
        }
    }

    fn set_mode(path: &Path, mode: u32) {
        #[cfg(unix)]
        {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        }
        #[cfg(not(unix))]
        {
            let _ = (path, mode);
        }
    }

    fn synthetic_set(root: &Path, ordinal: u32, hours: i64) -> PathBuf {
        let dir = root.join(format!("20260101T0000{ordinal:02}Z-{ordinal:012}"));
        private_dir(&dir).unwrap();
        let mut parts = Map::new();
        for name in [
            "catalog.json.age",
            "globals.sql.age",
            "files.tar.gz.age",
            "database-000.dump.age",
            "database-001.dump.age",
        ] {
            let p = dir.join(name);
            fs::write(
                &p,
                b"age-encryption.org/v1\nSYNTHETIC-CIPHERTEXT-FOR-RETENTION-ONLY",
            )
            .unwrap();
            set_mode(&p, 0o600);
            parts.insert(
                name.to_owned(),
                json!({
                    "sha256": digest_file(&p).unwrap(),
                    "bytes": fs::metadata(&p).unwrap().len(),
                }),
            );
        }
        let stamp = Timestamp::now()
            .checked_sub(SignedDuration::from_hours(hours))
            .unwrap()
            .to_string();
        write_json(
            &dir.join("manifest.json"),
            &json!({
                "format": FORMAT,
                "status": "complete",
                "databaseCount": 2,
                "startedAt": stamp,
                "completedAt": stamp,
                "parts": Value::Object(parts),
            }),
        )
        .unwrap();
        dir
    }

    fn find_binary(env_var: &str, name: &str) -> Option<String> {
        if let Ok(val) = std::env::var(env_var)
            && !val.is_empty()
        {
            return Some(val);
        }
        let probe = if cfg!(windows) { "where" } else { "which" };
        Command::new(probe)
            .arg(name)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|s| s.lines().next().map(str::trim).map(str::to_owned))
            .filter(|s| !s.is_empty())
    }

    fn classic_keygen_options(keygen: &str) -> Vec<&'static str> {
        if let Ok(out) = Command::new(keygen).arg("--help").output() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            if stdout.contains("-pq=false") || stderr.contains("-pq=false") {
                return vec!["-pq=false"];
            }
        }
        Vec::new()
    }

    #[test]
    fn test_future_image_requires_installed_completed_proof_and_exact_live_sources() {
        let mut fix = Fixture::new();
        fix.backup
            .queries
            .insert("journal".to_owned(), "j".to_owned());
        let (target, _proof, path, mut history) = fix.postgres_proof_fixture();

        let sql_lines = |rows: &[Value]| -> Vec<u8> {
            rows.iter()
                .map(|v| serde_json::to_string(v).unwrap())
                .collect::<Vec<_>>()
                .join("\n")
                .into_bytes()
        };

        let hist_ok = sql_lines(&history);
        let ops_ok = MockOps::new(move |_, _| Ok(hist_ok.clone()));
        let witness = fix
            .backup
            .recovery_image_evidence_with(&target, &ops_ok)
            .unwrap()
            .unwrap();
        assert_eq!(
            witness["appliedMigrationInventory"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(witness["proofSha256"], digest_file(&path).unwrap());
        assert_eq!(
            witness["proofPath"],
            "opt/luminovia-portal/source/deploy/hostinger/selfhost/postgres-candidate-proof.json"
        );

        let rev = vec![history[1].clone(), history[0].clone()];
        let dup = vec![
            history[0].clone(),
            history[1].clone(),
            history[0].clone(),
            history[1].clone(),
        ];
        let mut bad_stmt = history[0].clone();
        bad_stmt["statements"] = json!(["a", "b"]);
        for invalid in [rev, dup, vec![bad_stmt]] {
            let payload = sql_lines(&invalid);
            let ops = MockOps::new(move |_, _| Ok(payload.clone()));
            let err = fix
                .backup
                .recovery_image_evidence_with(&target, &ops)
                .unwrap_err();
            assert!(
                err.code()
                    .contains("invalid_live_migration_recovery_inventory")
            );
        }

        let changed = format!("{}changed", history[1]["statements"][0].as_str().unwrap());
        history[1]["statements"][0] = Value::String(changed);
        let payload = sql_lines(&history);
        let ops = MockOps::new(move |_, _| Ok(payload.clone()));
        let err = fix
            .backup
            .recovery_image_evidence_with(&target, &ops)
            .unwrap_err();
        assert!(
            err.code()
                .contains("live_migration_recovery_source_differs")
        );
    }

    #[test]
    fn test_future_image_rejects_incomplete_or_rewritten_historical_proof() {
        let mut fix = Fixture::new();
        fix.backup
            .queries
            .insert("journal".to_owned(), "j".to_owned());
        let (target, mut proof, path, history) = fix.postgres_proof_fixture();

        proof["validation"]["passed"] = Value::Bool(false);
        fs::write(&path, serde_json::to_string(&proof).unwrap()).unwrap();
        let ops_noop = MockOps::new(|_, _| Ok(Vec::new()));
        let err = fix
            .backup
            .recovery_image_evidence_with(&target, &ops_noop)
            .unwrap_err();
        assert!(
            err.code()
                .contains("invalid_installed_postgres_recovery_proof")
        );

        proof["validation"]["passed"] = Value::Bool(true);
        proof["migrationInventory"][0]["sha256"] = Value::String("d".repeat(64));
        fs::write(&path, serde_json::to_string(&proof).unwrap()).unwrap();
        let hist_bytes = history
            .iter()
            .map(|v| serde_json::to_string(v).unwrap())
            .collect::<Vec<_>>()
            .join("\n")
            .into_bytes();
        let ops = MockOps::new(move |_, _| Ok(hist_bytes.clone()));
        let err = fix
            .backup
            .recovery_image_evidence_with(&target, &ops)
            .unwrap_err();
        assert!(
            err.code()
                .contains("postgres_recovery_proof_history_differs")
        );
    }

    #[test]
    fn test_missing_future_proof_rejects_while_original_images_remain_supported() {
        let fix = Fixture::new();
        let target = format!("supabase/postgres:17.13.0.000@sha256:{}", "a".repeat(64));
        let ops = MockOps::new(|_, _| Ok(Vec::new()));
        let err = fix
            .backup
            .recovery_image_evidence_with(&target, &ops)
            .unwrap_err();
        assert!(
            err.code()
                .contains("missing_installed_postgres_recovery_proof")
        );
        assert!(
            fix.backup
                .recovery_image_evidence_with(LEGACY_IMAGES[0], &ops)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn test_ciphertext_set_checksums_and_file_modes() {
        let fix = Fixture::new();
        let dir = synthetic_set(&fix.destination, 1, 0);
        assert_eq!(verify_complete(&dir).unwrap()["databaseCount"], 2);
        let part = dir.join("globals.sql.age");
        let mut bytes = fs::read(&part).unwrap();
        bytes.extend_from_slice(b"changed");
        fs::write(&part, bytes).unwrap();
        let err = verify_complete(&dir).unwrap_err();
        assert!(err.code().contains("checksum"));
    }

    #[cfg(unix)]
    #[test]
    fn test_world_readable_or_symlink_artifact_is_rejected() {
        let fix = Fixture::new();
        let dir = synthetic_set(&fix.destination, 1, 0);
        let part = dir.join("globals.sql.age");
        fs::set_permissions(&part, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(
            verify_complete(&dir)
                .unwrap_err()
                .code()
                .contains("unsafe_private_file")
        );
        fs::set_permissions(&part, fs::Permissions::from_mode(0o600)).unwrap();
        let data = fs::read(&part).unwrap();
        fs::remove_file(&part).unwrap();
        let external = fix.root.join("external");
        fs::write(&external, data).unwrap();
        std::os::unix::fs::symlink(&external, &part).unwrap();
        assert!(
            verify_complete(&dir)
                .unwrap_err()
                .code()
                .contains("unsafe_private_file")
        );
    }

    #[test]
    fn test_missing_database_archive_is_not_complete() {
        let fix = Fixture::new();
        let dir = synthetic_set(&fix.destination, 1, 0);
        let manifest_path = dir.join("manifest.json");
        let mut manifest: Value =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        manifest["parts"]
            .as_object_mut()
            .unwrap()
            .remove("database-001.dump.age");
        write_json(&manifest_path, &manifest).unwrap();
        assert!(
            verify_complete(&dir)
                .unwrap_err()
                .code()
                .contains("missing_database")
        );
    }

    #[test]
    fn test_adaptive_retention_keeps_last_valid_set() {
        let fix = Fixture::new();
        for n in [1, 2, 3] {
            synthetic_set(&fix.destination, n, 0);
        }
        let mut free = || {
            Ok((3u64.saturating_sub(retained_sets(&fix.destination).unwrap().len() as u64)) * 100)
        };
        make_room_with(&fix.destination, 150, 50, &mut free, &mut verify_complete).unwrap();
        assert_eq!(retained_sets(&fix.destination).unwrap().len(), 1);
        let err = make_room_with(&fix.destination, 9999, 50, &mut free, &mut verify_complete)
            .unwrap_err();
        assert!(err.code().contains("last_valid"));
        assert_eq!(retained_sets(&fix.destination).unwrap().len(), 1);
    }

    #[test]
    fn test_retention_preserves_unknown_corrupt_and_external_evidence() {
        let fix = Fixture::new();
        let good = synthetic_set(&fix.destination, 1, 0);
        let bad = synthetic_set(&fix.destination, 2, 0);
        fs::write(bad.join("globals.sql.age"), "CORRUPT").unwrap();
        let foreign = fix.destination.join("foreign-evidence");
        fs::create_dir(&foreign).unwrap();
        fs::write(foreign.join("keep"), "keep").unwrap();
        #[cfg(unix)]
        let linked = {
            let l = fix.destination.join("20260101T000003Z-000000000003");
            std::os::unix::fs::symlink(&foreign, &l).unwrap();
            l
        };
        let err = make_room_with(
            &fix.destination,
            100,
            50,
            &mut || Ok(0),
            &mut verify_complete,
        )
        .unwrap_err();
        assert!(!err.code().is_empty());
        assert!(good.exists() && bad.exists() && foreign.join("keep").exists());
        #[cfg(unix)]
        assert!(
            fs::symlink_metadata(&linked)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn test_retention_caps_at_three_valid_sets() {
        let fix = Fixture::new();
        for n in [1, 2, 3, 4, 5] {
            synthetic_set(&fix.destination, n, 0);
        }
        prune_after_success_with(&fix.destination, 0, &mut || Ok(64 * GIB)).unwrap();
        let ordinals: Vec<String> = retained_sets(&fix.destination)
            .unwrap()
            .into_iter()
            .map(|p| p.file_name().unwrap().to_string_lossy()[13..15].to_owned())
            .collect();
        assert_eq!(ordinals, ["03", "04", "05"]);
    }

    #[test]
    fn test_freshness_is_verified_ciphertext_not_just_status_timestamp() {
        let fix = Fixture::new();
        let dir = synthetic_set(&fix.destination, 1, 25);
        assert!(fix.backup.fresh(26));
        assert!(!fix.backup.fresh(24));
        fs::write(dir.join("database-000.dump.age"), b"broken").unwrap();
        assert!(!fix.backup.fresh(26));
    }

    #[test]
    fn test_freshness_verifies_each_candidate_at_most_once_newest_first() {
        let fix = Fixture::new();
        let oldest = synthetic_set(&fix.destination, 1, 0);
        let previous = synthetic_set(&fix.destination, 2, 0);
        let newest = synthetic_set(&fix.destination, 3, 0);

        let mut calls = Vec::new();
        assert!(fix.backup.fresh_with(26, &mut |p| {
            calls.push(p.to_path_buf());
            verify_complete(p)
        }));
        assert_eq!(calls, vec![newest.clone()]);

        calls.clear();
        fs::write(newest.join("database-000.dump.age"), b"corrupt").unwrap();
        assert!(fix.backup.fresh_with(26, &mut |p| {
            calls.push(p.to_path_buf());
            verify_complete(p)
        }));
        assert_eq!(calls, vec![newest.clone(), previous]);
        assert!(oldest.exists() && newest.exists());
    }

    #[test]
    fn test_sufficient_disk_space_needs_no_retention_verification() {
        let fix = Fixture::new();
        synthetic_set(&fix.destination, 1, 0);
        let mut called = false;
        make_room_with(&fix.destination, 100, 50, &mut || Ok(150), &mut |_| {
            called = true;
            unreachable!("verify_complete should not be called")
        })
        .unwrap();
        assert!(!called);
    }

    #[test]
    fn test_freshness_rejects_malformed_manifest_and_invalid_completion_times() {
        let now = Timestamp::now();
        let future = now
            .checked_add(SignedDuration::from_mins(5))
            .unwrap()
            .to_string();
        type CompletionCase<'a> = (&'a str, Option<Result<&'a str, &'a [u8]>>);
        let cases: [CompletionCase<'_>; 5] = [
            ("malformed-json", Some(Err(b"{not-json"))),
            ("missing-time", None),
            ("invalid-time", Some(Ok("not-a-timestamp"))),
            ("unzoned-time", Some(Ok("2026-01-01T00:00:00"))),
            ("future-time", Some(Ok(future.as_str()))),
        ];

        for (idx, (name, completion)) in cases.iter().enumerate() {
            let fix = Fixture::new();
            let dir = synthetic_set(&fix.destination, (idx + 1) as u32, 0);
            let manifest_path = dir.join("manifest.json");
            match completion {
                Some(Err(raw)) => fs::write(&manifest_path, raw).unwrap(),
                None => {
                    let mut m: Value =
                        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
                    m.as_object_mut().unwrap().remove("completedAt");
                    write_json(&manifest_path, &m).unwrap();
                }
                Some(Ok(ts)) => {
                    let mut m: Value =
                        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
                    m["completedAt"] = Value::String((*ts).to_owned());
                    write_json(&manifest_path, &m).unwrap();
                }
            }
            assert!(!fix.backup.fresh(26), "case {name} must not be fresh");
        }
    }

    #[test]
    fn test_bad_latest_timestamp_does_not_hide_an_earlier_fresh_set() {
        let fix = Fixture::new();
        let previous = synthetic_set(&fix.destination, 1, 1);
        let newest = synthetic_set(&fix.destination, 2, 0);
        let future = Timestamp::now()
            .checked_add(SignedDuration::from_hours(1))
            .unwrap()
            .to_string();

        for ts in ["invalid-time", future.as_str()] {
            let manifest_path = newest.join("manifest.json");
            let mut m: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
            m["completedAt"] = Value::String(ts.to_owned());
            write_json(&manifest_path, &m).unwrap();

            let mut calls = Vec::new();
            assert!(fix.backup.fresh_with(26, &mut |p| {
                calls.push(p.to_path_buf());
                verify_complete(p)
            }));
            assert_eq!(calls, vec![previous.clone()]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn test_ensure_fresh_reuses_a_capture_completed_while_waiting_for_real_lock() {
        use std::rc::Rc;
        let mut fix = Fixture::new();
        let lock_file = open_private_lock(&fix.backup.global_lock).unwrap();
        assert!(!fix.backup.fresh(26));
        flock(&lock_file, FlockOperation::NonBlockingLockExclusive).unwrap();

        let dest = fix.destination.clone();
        let slept = Rc::new(RefCell::new(0usize));
        let slept_clone = Rc::clone(&slept);
        let lock_cell = RefCell::new(Some(lock_file));
        let ops = MockOps {
            handler: Box::new(|_, _| Ok(Vec::new())),
            free: RefCell::new(64 * GIB),
            on_sleep: Some(Box::new(move |_| {
                *slept_clone.borrow_mut() += 1;
                synthetic_set(&dest, 1, 0);
                if let Some(f) = lock_cell.borrow_mut().take() {
                    let _ = flock(&f, FlockOperation::Unlock);
                    drop(f);
                }
            })),
        };

        let mut create_calls = 0usize;
        let res = fix
            .backup
            .execute_with(1800, Some(26), &ops, &mut |_| {
                create_calls += 1;
                Ok(json!({"status": "complete"}))
            })
            .unwrap();
        assert_eq!(res, freshness_receipt(26));
        assert_eq!(*slept.borrow(), 1);
        assert_eq!(create_calls, 0);

        let _ = fix
            .backup
            .execute_with(1800, None, &ops, &mut |_| {
                create_calls += 1;
                Ok(json!({"status": "complete"}))
            })
            .unwrap();
        assert_eq!(create_calls, 1);
    }

    #[cfg(unix)]
    #[test]
    fn test_shared_updater_lock_excludes_backup_without_stopping_services() {
        let mut fix = Fixture::new();
        private_dir(fix.backup.lock.parent().unwrap()).unwrap();
        let lock_file = open_private_lock(&fix.backup.lock).unwrap();
        flock(&lock_file, FlockOperation::NonBlockingLockExclusive).unwrap();

        let ops = MockOps::new(|_, _| Ok(Vec::new()));
        let mut create_calls = 0usize;
        let err = fix
            .backup
            .execute_with(0, None, &ops, &mut |_| {
                create_calls += 1;
                Ok(json!({}))
            })
            .unwrap_err();
        assert!(err.code().contains("lock_busy"));
        assert_eq!(create_calls, 0);
    }

    #[cfg(unix)]
    #[test]
    fn test_global_lock_is_first_and_blocks_all_backup_mutation() {
        let mut fix = Fixture::new();
        let lock_file = open_private_lock(&fix.backup.global_lock).unwrap();
        flock(&lock_file, FlockOperation::NonBlockingLockExclusive).unwrap();

        let ops = MockOps::new(|_, _| Ok(Vec::new()));
        let mut create_calls = 0usize;
        let err = fix
            .backup
            .execute_with(0, None, &ops, &mut |_| {
                create_calls += 1;
                Ok(json!({}))
            })
            .unwrap_err();
        assert!(err.code().contains("lock_busy"));
        assert_eq!(create_calls, 0);
        assert!(!fix.backup.maintenance.exists());
    }

    #[cfg(unix)]
    #[test]
    fn test_updater_contention_releases_earlier_global_lock() {
        let mut fix = Fixture::new();
        private_dir(fix.backup.lock.parent().unwrap()).unwrap();
        let lock_file = open_private_lock(&fix.backup.lock).unwrap();
        flock(&lock_file, FlockOperation::NonBlockingLockExclusive).unwrap();

        let ops = MockOps::new(|_, _| Ok(Vec::new()));
        assert!(
            fix.backup
                .execute_with(0, None, &ops, &mut |_| Ok(json!({})))
                .is_err()
        );
        let probe = open_private_lock(&fix.backup.global_lock).unwrap();
        flock(&probe, FlockOperation::NonBlockingLockExclusive).unwrap();
    }

    #[test]
    fn test_pending_reboot_refuses_new_backup_before_mutation() {
        let mut fix = Fixture::new();
        fs::create_dir_all(fix.backup.reboot_pending.parent().unwrap()).unwrap();
        fs::write(&fix.backup.reboot_pending, "coordinated reboot").unwrap();

        let ops = MockOps::new(|_, _| Ok(Vec::new()));
        let mut create_calls = 0usize;
        let err = fix
            .backup
            .execute_with(0, None, &ops, &mut |_| {
                create_calls += 1;
                Ok(json!({}))
            })
            .unwrap_err();
        assert!(err.code().contains("reboot_pending"));
        assert_eq!(create_calls, 0);
        assert!(!fix.backup.maintenance.exists());
        assert_eq!(
            fs::read_to_string(&fix.backup.reboot_pending).unwrap(),
            "coordinated reboot"
        );
    }

    #[test]
    fn test_existing_maintenance_is_never_overwritten_or_removed() {
        let mut fix = Fixture::new();
        fs::write(&fix.backup.maintenance, "operator maintenance").unwrap();
        let ops = MockOps::new(|_, _| Ok(Vec::new()));
        let err = fix.backup.quiesce_with(&ops).unwrap_err();
        assert!(err.code().contains("maintenance_already"));
        fix.backup.resume_with(&ops).unwrap();
        assert_eq!(
            fs::read_to_string(&fix.backup.maintenance).unwrap(),
            "operator maintenance"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_symlinked_maintenance_flag_is_not_followed() {
        let mut fix = Fixture::new();
        let target = fix.root.join("unrelated");
        fs::write(&target, "untouched").unwrap();
        std::os::unix::fs::symlink(&target, &fix.backup.maintenance).unwrap();
        let ops = MockOps::new(|_, _| Ok(Vec::new()));
        assert!(fix.backup.quiesce_with(&ops).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "untouched");
    }

    #[test]
    fn test_only_previously_running_services_are_stopped_and_resumed() {
        use std::rc::Rc;
        let mut fix = Fixture::new();
        fix.backup.containers = vec![
            json!({"Name": format!("/{DB}"), "State": {"Running": true}}),
            json!({"Name": "/luminovia-supabase-auth-1", "State": {"Running": true}}),
            json!({"Name": "/luminovia-supabase-rest-1", "State": {"Running": false}}),
        ];

        let commands = Rc::new(RefCell::new(Vec::<Vec<String>>::new()));
        let cmds_clone = Rc::clone(&commands);
        let ops = MockOps::new(move |args, _| {
            cmds_clone
                .borrow_mut()
                .push(args.iter().map(|s| (*s).to_owned()).collect());
            if args.starts_with(&["docker", "inspect"]) {
                Ok(serde_json::to_vec(&json!([{
                    "State": {"Running": true, "Health": {"Status": "healthy"}}
                }]))
                .unwrap())
            } else {
                Ok(Vec::new())
            }
        });

        fix.backup
            .queries
            .insert("clients".to_owned(), "c".to_owned());
        fix.backup.quiesce_with(&ops).unwrap();
        assert!(fix.backup.flag_owned);
        #[cfg(unix)]
        assert_eq!(
            fs::symlink_metadata(&fix.backup.maintenance)
                .unwrap()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(fix.backup.stopped, vec!["luminovia-supabase-auth-1"]);
        fix.backup.resume_with(&ops).unwrap();

        let recorded = commands.borrow();
        let stops: Vec<String> = recorded
            .iter()
            .filter(|c| c.len() >= 2 && c[0] == "docker" && c[1] == "stop")
            .map(|c| c.last().unwrap().clone())
            .collect();
        let starts: Vec<String> = recorded
            .iter()
            .filter(|c| c.len() >= 2 && c[0] == "docker" && c[1] == "start")
            .map(|c| c.last().unwrap().clone())
            .collect();
        assert_eq!(stops, vec!["luminovia-supabase-auth-1"]);
        assert_eq!(starts, stops);
        assert!(!fix.backup.maintenance.exists());
        assert!(!fix.backup.flag_owned);
    }

    #[test]
    fn test_resume_starts_auth_before_its_mail_relay() {
        use std::rc::Rc;
        let mut fix = Fixture::new();
        let auth = "luminovia-supabase-auth-1";
        let relay = "luminovia-supabase-mail-relay-1";
        fix.backup.stopped = vec![relay.to_owned(), auth.to_owned()];

        let starts = Rc::new(RefCell::new(Vec::<String>::new()));
        let starts_clone = Rc::clone(&starts);
        let ops = MockOps::new(move |args, _| {
            if args.starts_with(&["docker", "start"]) {
                starts_clone
                    .borrow_mut()
                    .push((*args.last().unwrap()).to_owned());
            } else if args.starts_with(&["docker", "inspect"]) {
                return Ok(serde_json::to_vec(&json!([
                    {"State": {"Running": true}},
                    {"State": {"Running": true}},
                ]))
                .unwrap());
            }
            Ok(Vec::new())
        });

        fix.backup.resume_with(&ops).unwrap();
        assert_eq!(*starts.borrow(), vec![auth.to_owned(), relay.to_owned()]);
    }

    #[test]
    fn test_recovery_roots_exclude_recursive_backups_keys_caches_and_live_pgdata() {
        let fix = Fixture::new();
        assert!(
            fix.backup
                .excluded(&fix.portal.join("private/update-backups/old/storage.tar"))
        );
        assert!(
            fix.backup
                .excluded(&fix.portal.join("private/updates/staging/release/file"))
        );
        assert!(
            fix.backup
                .excluded(&fix.portal.join("source/.local/ACCOUNTS.txt"))
        );
        assert!(
            fix.backup
                .excluded(&fix.portal.join("private/backups/recovery.agekey"))
        );
        assert!(
            !fix.backup
                .excluded(&fix.portal.join("data/storage/legitimate-document.zip"))
        );
        assert!(
            !fix.backup
                .excluded(&fix.portal.join("private/selfhost.env"))
        );
        assert!(
            !fix.backup
                .excluded(&fix.portal.join("private/selfhost.env.notification.env"))
        );
    }

    #[test]
    fn test_capture_plan_requires_exact_installed_bytes_before_maintenance() {
        let mut fix = Fixture::new();
        let path = fix.root.join("database-queries.json");
        let payload = serde_json::to_vec(&json!({
            "clients": "clients",
            "configuration": "configuration",
            "settings": "settings",
            "databases": "databases",
            "tablespaces": "tablespaces",
            "journal": "journal",
            "summary": "summary",
        }))
        .unwrap();
        fix.backup.plan_path = path.clone();
        fix.backup.plan_sha256 = sha256_hex(&payload);

        let ops = MockOps::new(|_, _| panic!("quiesce/docker should not be called"));
        let err = fix.backup.create_with(&ops).unwrap_err();
        assert!(err.code().contains("capture_plan_unavailable"));

        let mut bad_payload = payload.clone();
        bad_payload.push(b' ');
        fs::write(&path, &bad_payload).unwrap();
        let err = fix.backup.create_with(&ops).unwrap_err();
        assert!(err.code().contains("capture_plan_integrity_failed"));

        fs::write(&path, &payload).unwrap();
        let loaded = capture_plan(&path, &fix.backup.plan_sha256).unwrap();
        assert_eq!(loaded.get("summary").map(String::as_str), Some("summary"));

        #[cfg(unix)]
        {
            let target = fix.root.join("other");
            fs::rename(&path, &target).unwrap();
            std::os::unix::fs::symlink(&target, &path).unwrap();
            let err = fix.backup.create_with(&ops).unwrap_err();
            assert!(err.code().contains("capture_plan_unavailable"));
        }
    }

    #[test]
    fn test_capture_rejects_bad_rows_and_unsafe_connection_names_before_dump() {
        let mut fix = Fixture::new();
        fix.backup
            .queries
            .insert("databases".to_owned(), "fixture".to_owned());
        let ops_fail = MockOps::new(|_, _| panic!("run should not be called"));

        let err = fix
            .backup
            .sql_with("unreviewed", Some("postgres"), &ops_fail)
            .unwrap_err();
        assert!(err.code().contains("unknown_capture_operation"));

        let long_utf8 = "ü".repeat(32);
        for name in [
            None,
            Some(""),
            Some("host=elsewhere"),
            Some("postgresql://remote/db"),
            Some("bad\nname"),
            Some(long_utf8.as_str()),
        ] {
            let err = fix
                .backup
                .sql_with("databases", name, &ops_fail)
                .unwrap_err();
            assert!(err.code().contains("invalid_capture_database"));
        }

        let dup = format!(
            "{}\n{}",
            r#"{"name":"postgres","sizeBytes":0}"#, r#"{"name":"postgres","sizeBytes":0}"#
        );
        for bad in [
            "null",
            "[]",
            "{",
            r#"{"sizeBytes":0}"#,
            r#"{"name":"postgres","sizeBytes":true}"#,
            r#"{"name":"postgres","sizeBytes":-1}"#,
            dup.as_str(),
        ] {
            let bytes = bad.trim().as_bytes().to_vec();
            let ops = MockOps::new(move |_, _| Ok(bytes.clone()));
            assert!(fix.backup.database_inventory_with(&ops).is_err());
        }
    }

    #[test]
    fn test_failed_quiescence_resumes_and_preserves_existing_valid_backup() {
        use std::rc::Rc;
        let mut fix = Fixture::new();
        let valid = synthetic_set(&fix.destination, 1, 0);
        private_dir(&fix.backup.control).unwrap();
        let recipient_path = fix.backup.control.join("recipient.txt");
        fs::write(&recipient_path, format!("age1{}", "a".repeat(58))).unwrap();
        set_mode(&recipient_path, 0o600);

        let plan_path = fix.root.join("database-queries.json");
        let plan_bytes = serde_json::to_vec(&json!({
            "summary": "s",
            "clients": "c",
            "configuration": "c",
            "settings": "s",
            "databases": "d",
            "tablespaces": "t",
            "journal": "j",
        }))
        .unwrap();
        fs::write(&plan_path, &plan_bytes).unwrap();
        fix.backup.plan_path = plan_path;
        fix.backup.plan_sha256 = sha256_hex(&plan_bytes);

        let ext_path = fix.root.join("extension-recovery.json");
        fs::write(
            &ext_path,
            serde_json::to_vec(&json!({
                "format": "luminovia-extension-recovery-v1",
                "files": {},
            }))
            .unwrap(),
        )
        .unwrap();
        fix.backup.extension_recovery_path = ext_path;

        // Pre-populate roots so `paths()` succeeds.
        for name in [
            "source",
            "private",
            "control",
            "data/storage",
            "data/mailpit",
        ] {
            fs::create_dir_all(fix.portal.join(name)).unwrap();
        }

        let stop_called = Rc::new(RefCell::new(false));
        let start_called = Rc::new(RefCell::new(false));
        let stop_clone = Rc::clone(&stop_called);
        let start_clone = Rc::clone(&start_called);

        let ops = MockOps::new(move |args, input| {
            if args.starts_with(&["docker", "ps"]) {
                if args.iter().any(|a| a.contains("luminovia-supabase")) {
                    return Ok(b"luminovia-supabase-db-1\nluminovia-supabase-auth-1\nluminovia-supabase-rest-1\nluminovia-supabase-realtime-1\nluminovia-supabase-storage-1\nluminovia-supabase-functions-1\nluminovia-supabase-api-gw-1\nluminovia-supabase-mailpit-1\n".to_vec());
                }
                return Ok(b"luminovia-portal-web-1\n".to_vec());
            }
            if args.starts_with(&["docker", "inspect"]) {
                if *stop_clone.borrow() && !*start_clone.borrow() {
                    return Ok(serde_json::to_vec(&json!([{
                        "State": {"Running": true, "Health": {"Status": "healthy"}}
                    }]))
                    .unwrap());
                }
                let rows: Vec<Value> = args[2..]
                    .iter()
                    .map(|name| {
                        let svc = if *name == DB {
                            "db"
                        } else if *name == WEB {
                            "web"
                        } else {
                            name.trim_start_matches("luminovia-supabase-")
                                .trim_end_matches("-1")
                        };
                        json!({
                            "Name": format!("/{name}"),
                            "Config": {
                                "Image": LEGACY_IMAGES[0],
                                "Labels": {"com.docker.compose.service": svc},
                            },
                            "State": {"Running": true},
                            "Mounts": [],
                        })
                    })
                    .collect();
                return Ok(serde_json::to_vec(&rows).unwrap());
            }
            if args.starts_with(&["docker", "stop"]) {
                *stop_clone.borrow_mut() = true;
                return Err(BackupError::new("controlled_failure"));
            }
            if args.starts_with(&["docker", "start"]) {
                *start_clone.borrow_mut() = true;
                return Ok(Vec::new());
            }
            if args.starts_with(&["docker", "exec"]) {
                let sql = std::str::from_utf8(input.unwrap_or(&[])).unwrap_or("");
                if sql == "d" {
                    return Ok(
                        b"{\"name\":\"postgres\",\"sizeBytes\":0}\n{\"name\":\"_supabase\",\"sizeBytes\":0}\n{\"name\":\"template1\",\"sizeBytes\":0}"
                            .to_vec(),
                    );
                }
                return Ok(Vec::new());
            }
            Ok(Vec::new())
        });

        let err = fix.backup.create_with(&ops).unwrap_err();
        assert_eq!(err.code(), "controlled_failure");
        assert!(
            *start_called.borrow(),
            "resume must start previously stopped service"
        );
        assert!(valid.exists());
        assert!(
            !fs::read_dir(&fix.destination)
                .unwrap()
                .filter_map(Result::ok)
                .any(|e| e.file_name().to_string_lossy().ends_with(".partial"))
        );
        let status: Value = serde_json::from_slice(&fs::read(&fix.backup.status).unwrap()).unwrap();
        assert_eq!(status["status"], "failed");
    }

    #[test]
    fn test_real_authenticated_roundtrip_and_no_plaintext_dump_file() {
        let Some(age) = find_binary("AGE_TEST_BINARY", "age") else {
            return;
        };
        let Some(keygen) = find_binary("AGE_KEYGEN_TEST_BINARY", "age-keygen") else {
            return;
        };
        let temp = tempfile::Builder::new()
            .prefix("luminovia-age-test-")
            .tempdir()
            .unwrap();
        let root = temp.path();
        let identity = root.join("test.agekey");
        let mut kg = Command::new(&keygen);
        kg.args(classic_keygen_options(&keygen))
            .arg("-o")
            .arg(&identity)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        assert!(kg.status().unwrap().success());
        let pub_out = Command::new(&keygen)
            .args(["-y", identity.to_str().unwrap()])
            .stderr(Stdio::null())
            .output()
            .unwrap();
        assert!(pub_out.status.success());
        let recipient = String::from_utf8(pub_out.stdout).unwrap().trim().to_owned();

        let path = root.join("globals.sql.age");
        let content = b"FICTIONAL-ROLE-PASSWORD-HASH-AND-PRIVATE-CONFIG\n";
        let ops = MockOps::new(|_, _| Ok(Vec::new()));
        let mut part = EncryptedPart::new(&path, &recipient, &age, 0, &ops).unwrap();
        part.write_all(content).unwrap();
        let result = part.finish().unwrap();

        assert_eq!(result["plaintextSha256"], sha256_hex(content));
        let cipher_bytes = fs::read(&path).unwrap();
        assert!(!cipher_bytes.windows(content.len()).any(|w| w == content));

        let dec = Command::new(&age)
            .args([
                "-d",
                "-i",
                identity.to_str().unwrap(),
                path.to_str().unwrap(),
            ])
            .stderr(Stdio::null())
            .output()
            .unwrap();
        assert!(dec.status.success());
        assert_eq!(dec.stdout, content);

        let entries: BTreeSet<String> = fs::read_dir(root)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            entries,
            BTreeSet::from(["test.agekey".to_owned(), "globals.sql.age".to_owned()])
        );

        let mut tampered = cipher_bytes;
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        fs::write(&path, &tampered).unwrap();
        let bad_dec = Command::new(&age)
            .args([
                "-d",
                "-i",
                identity.to_str().unwrap(),
                path.to_str().unwrap(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(!bad_dec.success());
    }

    #[test]
    fn test_producer_failure_leaves_no_accepted_part() {
        let Some(age) = find_binary("AGE_TEST_BINARY", "age") else {
            return;
        };
        let Some(keygen) = find_binary("AGE_KEYGEN_TEST_BINARY", "age-keygen") else {
            return;
        };
        let temp = tempfile::Builder::new()
            .prefix("luminovia-age-test-")
            .tempdir()
            .unwrap();
        let root = temp.path();
        let identity = root.join("test.agekey");
        assert!(
            Command::new(&keygen)
                .args(classic_keygen_options(&keygen))
                .arg("-o")
                .arg(&identity)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success()
        );
        let recipient = String::from_utf8(
            Command::new(&keygen)
                .args(["-y", identity.to_str().unwrap()])
                .stderr(Stdio::null())
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_owned();

        let path = root.join("failed.age");
        let ops = MockOps::new(|_, _| Ok(Vec::new()));
        let args: Vec<&str> = if cfg!(windows) {
            vec!["cmd", "/C", "echo partial & exit /b 3"]
        } else {
            vec!["sh", "-c", "printf partial; exit 3"]
        };
        assert!(encrypt_command(&args, &path, &recipient, &age, 0, &ops).is_err());
        let mut partial_os = path.as_os_str().to_os_string();
        partial_os.push(".partial");
        assert!(!path.exists() && !PathBuf::from(partial_os).exists());
    }

    #[test]
    fn test_file_archive_preserves_bytes_modes_links_and_secret_hashes() {
        let Some(age) = find_binary("AGE_TEST_BINARY", "age") else {
            return;
        };
        let Some(keygen) = find_binary("AGE_KEYGEN_TEST_BINARY", "age-keygen") else {
            return;
        };
        let temp = tempfile::Builder::new()
            .prefix("luminovia-age-test-")
            .tempdir()
            .unwrap();
        let root = temp.path();
        let identity = root.join("test.agekey");
        assert!(
            Command::new(&keygen)
                .args(classic_keygen_options(&keygen))
                .arg("-o")
                .arg(&identity)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success()
        );
        let recipient = String::from_utf8(
            Command::new(&keygen)
                .args(["-y", identity.to_str().unwrap()])
                .stderr(Stdio::null())
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_owned();

        let source = root.join("files");
        fs::create_dir(&source).unwrap();
        let secret = source.join("selfhost.env");
        let secret_bytes = b"FICTIONAL_SECRET=never-print-this\n";
        fs::write(&secret, secret_bytes).unwrap();
        set_mode(&secret, 0o600);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("selfhost.env", source.join("link")).unwrap();
            fs::hard_link(&secret, source.join("hardlink")).unwrap();
        }

        let backup = CompleteBackup::new(
            &root.join("portal"),
            &root.join("backups"),
            &age,
            0,
            &root.join("host"),
        );
        let path = root.join("files.tar.gz.age");
        let ops = MockOps::new(|_, _| Ok(Vec::new()));
        let (metadata, inventory) = backup
            .archive_files_with(&[source], &path, &recipient, &ops)
            .unwrap();

        let dec = Command::new(&age)
            .args([
                "-d",
                "-i",
                identity.to_str().unwrap(),
                path.to_str().unwrap(),
            ])
            .stderr(Stdio::null())
            .output()
            .unwrap();
        assert!(dec.status.success());
        let decrypted = dec.stdout;
        assert_eq!(metadata["plaintextSha256"], sha256_hex(&decrypted));

        let cipher_bytes = fs::read(&path).unwrap();
        assert!(
            !cipher_bytes
                .windows(b"FICTIONAL_SECRET".len())
                .any(|w| w == b"FICTIONAL_SECRET")
        );

        let mut tar_bytes = Vec::new();
        GzDecoder::new(&decrypted[..])
            .read_to_end(&mut tar_bytes)
            .unwrap();

        let parsed = parse_tar_entries(&tar_bytes);
        for item in &inventory {
            let item_path = item["path"].as_str().unwrap();
            let member = parsed.get(item_path).expect("tar entry exists");
            assert_eq!(member.mode as u64, item["mode"].as_u64().unwrap());
            if member.typeflag == b'0' {
                assert_eq!(sha256_hex(&member.data), item["sha256"].as_str().unwrap());
            }
        }
        let types: BTreeSet<&str> = inventory
            .iter()
            .map(|i| i["type"].as_str().unwrap())
            .collect();
        #[cfg(unix)]
        assert_eq!(
            types,
            BTreeSet::from(["directory", "file", "symlink", "hardlink"])
        );
        #[cfg(not(unix))]
        assert_eq!(types, BTreeSet::from(["directory", "file"]));
    }

    struct ParsedTarEntry {
        typeflag: u8,
        mode: u32,
        data: Vec<u8>,
    }

    fn parse_tar_entries(tar_bytes: &[u8]) -> HashMap<String, ParsedTarEntry> {
        let mut out = HashMap::new();
        let mut pos = 0usize;
        let mut pax_path: Option<String> = None;
        let mut pax_size: Option<u64> = None;

        while pos + 512 <= tar_bytes.len() {
            let block = &tar_bytes[pos..pos + 512];
            pos += 512;
            if block.iter().all(|&b| b == 0) {
                break;
            }
            let typeflag = block[156];
            let parse_oct = |slice: &[u8]| -> u64 {
                let end = slice
                    .iter()
                    .position(|&b| b == 0 || b == b' ')
                    .unwrap_or(slice.len());
                let s = std::str::from_utf8(&slice[..end]).unwrap().trim();
                if s.is_empty() {
                    0
                } else {
                    u64::from_str_radix(s, 8).unwrap()
                }
            };
            let mode = parse_oct(&block[100..108]) as u32;
            let raw_size = parse_oct(&block[124..136]);

            if typeflag == b'x' {
                let payload = &tar_bytes[pos..pos + raw_size as usize];
                let pad = (512 - (raw_size as usize % 512)) % 512;
                pos += raw_size as usize + pad;
                let mut p = 0;
                while p < payload.len() {
                    let sp = payload[p..].iter().position(|&b| b == b' ').unwrap();
                    let rec_len: usize = std::str::from_utf8(&payload[p..p + sp])
                        .unwrap()
                        .parse()
                        .unwrap();
                    let rec = std::str::from_utf8(&payload[p + sp + 1..p + rec_len - 1]).unwrap();
                    if let Some((k, v)) = rec.split_once('=') {
                        if k == "path" {
                            pax_path = Some(v.to_owned());
                        } else if k == "size" {
                            pax_size = Some(v.parse().unwrap());
                        }
                    }
                    p += rec_len;
                }
                continue;
            }

            let size = pax_size.take().unwrap_or(raw_size);
            let name = if let Some(p) = pax_path.take() {
                p
            } else {
                let end_n = block[..100].iter().position(|&b| b == 0).unwrap_or(100);
                let short = std::str::from_utf8(&block[..end_n]).unwrap();
                let end_p = block[345..500].iter().position(|&b| b == 0).unwrap_or(155);
                let prefix = std::str::from_utf8(&block[345..345 + end_p]).unwrap();
                if prefix.is_empty() {
                    short.to_owned()
                } else {
                    format!("{prefix}/{short}")
                }
            };
            let data = tar_bytes[pos..pos + size as usize].to_vec();
            let pad = (512 - (size as usize % 512)) % 512;
            pos += size as usize + pad;
            out.insert(
                name,
                ParsedTarEntry {
                    typeflag,
                    mode,
                    data,
                },
            );
        }
        out
    }

    #[test]
    fn test_cli_argument_validation() {
        assert!(parse_cli_args(&[]).is_err());
        assert!(parse_cli_args(&[OsString::from("--unknown")]).is_err());
        assert!(
            parse_cli_args(&[OsString::from("--run"), OsString::from("--check-fresh"),]).is_err()
        );
        assert_eq!(
            parse_cli_args(&[
                OsString::from("--check-fresh"),
                OsString::from("--max-age-hours"),
                OsString::from("49"),
            ])
            .err(),
            Some(BackupError::new("invalid_backup_freshness_limit"))
        );
        assert!(
            parse_cli_args(&[
                OsString::from("--verify-ciphertext=/tmp/test"),
                OsString::from("--max-age-hours=26"),
            ])
            .is_ok()
        );
    }
}
