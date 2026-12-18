//! Academy CLI B operational commands and shared helpers.
//!
//! Ported from:
//! - `scripts/academy-operator-bin.mjs`
//! - `scripts/native-maintenance.mjs`
//! - `scripts/extract-git-archive.mjs`
//! - `scripts/academy-registry-operator.mjs`
//! - `scripts/academy-mail-profile.mjs`
//! - `scripts/academy-target.mjs`
//! - `scripts/academy-licence.mjs`
//! - `scripts/academy-runtime-handoff.mjs`
//! - `scripts/academy-runtime-config.mjs`
//! - `scripts/academy-staging-plan.mjs`
//! - `scripts/academy-course-material-http-check.mjs`
//! - `scripts/academy-course-material-rehearsal.mjs`
//! - `scripts/academy-swagger-http-check.mjs`

pub mod licence;
pub mod mail_target;
pub mod rehearsal;
pub mod rehearsal_env;
pub mod rehearsal_handover;
pub mod rehearsal_http;
pub mod rehearsal_stack;
pub mod rehearsal_swagger;
pub mod rehearsal_swagger_js;
pub mod runtime_config;
pub mod staging;
pub mod staging_schema;
pub mod tools;

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// Structured error carrying a canonical error code and process exit status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliError {
    pub code: String,
    pub exit_code: u8,
}

impl CliError {
    pub fn new(code: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            exit_code: 1,
        }
    }

    pub fn with_exit(code: impl Into<String>, exit_code: u8) -> Self {
        Self {
            code: code.into(),
            exit_code,
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.code)
    }
}

impl std::error::Error for CliError {}

#[cfg(unix)]
pub fn current_uid() -> u32 {
    rustix::process::getuid().as_raw()
}

#[cfg(not(unix))]
pub fn current_uid() -> u32 {
    0
}

#[cfg(unix)]
pub fn same_canonical_path(path: &Path) -> bool {
    fs::canonicalize(path).is_ok_and(|canon| canon == path)
}

#[cfg(not(unix))]
pub fn same_canonical_path(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_symlink())
        && fs::canonicalize(path).is_ok()
}

#[cfg(unix)]
pub fn open_nofollow_readonly(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(not(unix))]
pub fn open_nofollow_readonly(path: &Path) -> io::Result<File> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "refusing symbolic link",
        ));
    }
    OpenOptions::new().read(true).open(path)
}

#[cfg(unix)]
pub fn open_private_new(path: &Path, mode: u32) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(mode)
        .open(path)
}

#[cfg(not(unix))]
pub fn open_private_new(path: &Path, _mode: u32) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

#[cfg(unix)]
pub fn set_mode(path: &Path, mode: u32) -> Result<(), CliError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|e| CliError::new(format!("chmod_failed: {e}")))
}

#[cfg(not(unix))]
pub fn set_mode(_path: &Path, _mode: u32) -> Result<(), CliError> {
    Ok(())
}

#[cfg(unix)]
pub fn metadata_identity(meta: &fs::Metadata) -> (u64, u64, i64, i64) {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino(), meta.mtime_nsec(), meta.ctime_nsec())
}

#[cfg(not(unix))]
pub fn metadata_identity(meta: &fs::Metadata) -> (u64, u64, i64, i64) {
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    (meta.len(), 0, modified, modified)
}

#[cfg(unix)]
pub fn check_owned_metadata(meta: &fs::Metadata, allow_root: bool, strict_private: bool) -> bool {
    use std::os::unix::fs::MetadataExt;
    let uid = current_uid();
    let owner_ok = meta.uid() == uid || (allow_root && meta.uid() == 0);
    let mode_ok = !strict_private || (meta.mode() & 0o077) == 0;
    owner_ok && mode_ok
}

#[cfg(not(unix))]
pub fn check_owned_metadata(
    _meta: &fs::Metadata,
    _allow_root: bool,
    _strict_private: bool,
) -> bool {
    true
}

#[cfg(unix)]
pub fn check_regular_owned_single_link(meta: &fs::Metadata, strict_private: bool) -> bool {
    use std::os::unix::fs::MetadataExt;
    let uid = current_uid();
    meta.is_file()
        && meta.uid() == uid
        && meta.nlink() == 1
        && (!strict_private || (meta.mode() & 0o077) == 0)
}

#[cfg(not(unix))]
pub fn check_regular_owned_single_link(meta: &fs::Metadata, _strict_private: bool) -> bool {
    meta.is_file()
}

/// Read up to `max_bytes` from stdin, rejecting oversized streams.
pub fn read_bounded_stdin(max_bytes: usize) -> Result<Vec<u8>, CliError> {
    let mut buf = Vec::new();
    io::stdin()
        .lock()
        .take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| CliError::new("stdin_read_failed"))?;
    if buf.len() > max_bytes {
        return Err(CliError::new("stdin_limit_exceeded"));
    }
    Ok(buf)
}

/// Read a bounded, single-link, non-symlink regular file owned by the operator.
pub fn read_academy_operator_input(path: &Path, limit: usize) -> Result<Vec<u8>, CliError> {
    if !path.is_absolute() {
        return Err(CliError::new("academy_staging_absolute_input"));
    }
    let mut file =
        open_nofollow_readonly(path).map_err(|_| CliError::new("academy_staging_input_file"))?;
    let before = file
        .metadata()
        .map_err(|_| CliError::new("academy_staging_input_file"))?;
    #[cfg(unix)]
    let single_link = {
        use std::os::unix::fs::MetadataExt;
        before.nlink() == 1
    };
    #[cfg(not(unix))]
    let single_link = true;
    if !before.is_file() || !single_link || before.len() < 1 || before.len() > limit as u64 {
        return Err(CliError::new("academy_staging_input_file"));
    }
    let mut buf = Vec::with_capacity(before.len() as usize);
    file.read_to_end(&mut buf)
        .map_err(|_| CliError::new("academy_staging_input_changed"))?;
    let after = file
        .metadata()
        .map_err(|_| CliError::new("academy_staging_input_changed"))?;
    #[cfg(unix)]
    let after_single = {
        use std::os::unix::fs::MetadataExt;
        after.nlink() == 1
    };
    #[cfg(not(unix))]
    let after_single = true;
    if buf.len() != before.len() as usize
        || !after_single
        || metadata_identity(&before) != metadata_identity(&after)
    {
        return Err(CliError::new("academy_staging_input_changed"));
    }
    Ok(buf)
}

/// Validate and read a bounded runtime handoff or trust anchor file.
pub fn read_runtime_handoff_file(path: &Path, private_file: bool) -> Result<Vec<u8>, CliError> {
    if !path.is_absolute() || !same_canonical_path(path) {
        return Err(CliError::new("academy_runtime_handoff_path"));
    }
    let mut file =
        open_nofollow_readonly(path).map_err(|_| CliError::new("academy_runtime_handoff_file"))?;
    let before = file
        .metadata()
        .map_err(|_| CliError::new("academy_runtime_handoff_file"))?;
    #[cfg(unix)]
    let perm_ok = {
        use std::os::unix::fs::MetadataExt;
        let uid = current_uid();
        if private_file {
            before.uid() == uid && (before.mode() & 0o077) == 0
        } else {
            (before.uid() == uid || before.uid() == 0) && (before.mode() & 0o022) == 0
        }
    };
    #[cfg(not(unix))]
    let perm_ok = {
        let _ = private_file;
        true
    };
    #[cfg(unix)]
    let single_link = {
        use std::os::unix::fs::MetadataExt;
        before.nlink() == 1
    };
    #[cfg(not(unix))]
    let single_link = true;
    if !before.is_file() || !single_link || before.len() < 1 || before.len() > 16_384 || !perm_ok {
        return Err(CliError::new("academy_runtime_handoff_file"));
    }
    let mut buf = Vec::with_capacity(before.len() as usize);
    file.read_to_end(&mut buf)
        .map_err(|_| CliError::new("academy_runtime_handoff_changed"))?;
    let after = file
        .metadata()
        .map_err(|_| CliError::new("academy_runtime_handoff_changed"))?;
    if buf.len() != before.len() as usize || metadata_identity(&before) != metadata_identity(&after)
    {
        return Err(CliError::new("academy_runtime_handoff_changed"));
    }
    Ok(buf)
}

/// Validate that `binary` is an absolute canonical regular executable with safe permissions.
pub fn require_academy_operator(binary: &Path) -> Result<(), CliError> {
    if !binary.is_absolute() || !same_canonical_path(binary) {
        return Err(CliError::new("academy_native_operator_required"));
    }
    let meta = fs::symlink_metadata(binary)
        .map_err(|_| CliError::new("academy_native_operator_required"))?;
    if !meta.is_file() {
        return Err(CliError::new("academy_native_operator_required"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let uid = current_uid();
        if (meta.mode() & 0o6022) != 0 || (meta.uid() != 0 && meta.uid() != uid) {
            return Err(CliError::new("academy_native_operator_required"));
        }
    }
    Ok(())
}

/// Locate the repository checkout root from `CARGO_MANIFEST_DIR` or `current_dir`.
pub fn repo_root() -> Result<PathBuf, CliError> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(parent) = manifest_dir.parent()
        && parent.join("backend/Cargo.toml").is_file()
    {
        return Ok(parent.to_path_buf());
    }
    let cwd = std::env::current_dir().map_err(|_| CliError::new("repo_root_unavailable"))?;
    if cwd.join("backend/Cargo.toml").is_file() {
        return Ok(cwd);
    }
    Err(CliError::new("repo_root_unavailable"))
}

/// Run a child process asynchronously with an explicit clean environment and timeout.
pub async fn run_clean_cmd(
    program: &Path,
    args: &[&str],
    cwd: Option<&Path>,
    env: &[(&str, &str)],
    stdin_bytes: Option<&[u8]>,
    timeout_ms: u64,
) -> Result<(i32, Vec<u8>, Vec<u8>), CliError> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .env_clear()
        .stdin(if stdin_bytes.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| CliError::new(format!("spawn_failed: {e}")))?;
    if let Some(bytes) = stdin_bytes
        && let Some(mut stdin) = child.stdin.take()
    {
        stdin
            .write_all(bytes)
            .await
            .map_err(|_| CliError::new("stdin_write_failed"))?;
        drop(stdin);
    }
    let output = tokio::time::timeout(Duration::from_millis(timeout_ms), child.wait_with_output())
        .await
        .map_err(|_| CliError::new("command_timeout"))?
        .map_err(|e| CliError::new(format!("wait_failed: {e}")))?;
    Ok((
        output.status.code().unwrap_or(-1),
        output.stdout,
        output.stderr,
    ))
}

/// Validate a canonical lowercase UUID string.
pub fn is_canonical_uuid(value: &str) -> bool {
    luminovia_backend::identifiers::canonical_uuid(value)
}

/// Validate a dedicated Academy edition identifier.
pub fn is_valid_edition(value: &str) -> bool {
    matches!(value, "customer-self-hosted" | "customer-managed")
}
