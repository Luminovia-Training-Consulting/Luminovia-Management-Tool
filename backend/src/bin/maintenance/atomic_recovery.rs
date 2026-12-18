//! Private, quiescent physical rollback before a deployment opens the API.
//!
//! Deliberately limited to the known Compose installation and same-device
//! mount layout. The caller retains the maintenance lock and owns source
//! rollback, old-image activation, private health checks and the eventual
//! public unblock.
//!
//! Behavioral parity with `deploy/hostinger/maintenance/atomic_recovery.py`.

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    collections::BTreeSet,
    ffi::OsString,
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[cfg(unix)]
use rustix::{fs::statvfs, process::geteuid};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};

const FORMAT: &str = "luminovia-atomic-runtime-checkpoint-v1";
const DEFAULT_ROOT: &str = "/opt/luminovia-portal";
const WRITERS: [&str; 6] = ["auth", "rest", "realtime", "storage", "api-gw", "functions"];
const MIN_FREE: u64 = 2 * 1024 * 1024 * 1024;
const BACKEND: &str = "luminovia-supabase";
const WEB: &str = "luminovia-portal";
const BACKUP_MAX_AGE_SECS: i64 = 1200;
const MAX_METADATA_BYTES: u64 = 16 * 1024 * 1024;

const MOUNTS: [(&str, &str, &str, &str, &str, &str); 7] = [
    (
        "postgres",
        BACKEND,
        "db",
        "/var/lib/postgresql/data",
        "bind",
        "data/postgres",
    ),
    (
        "postgres-keys",
        BACKEND,
        "db",
        "/etc/postgresql-custom",
        "volume",
        "db-config",
    ),
    (
        "storage",
        BACKEND,
        "storage",
        "/var/lib/storage",
        "bind",
        "data/storage",
    ),
    (
        "mailpit",
        BACKEND,
        "mailpit",
        "/data",
        "bind",
        "data/mailpit",
    ),
    (
        "deno-cache",
        BACKEND,
        "functions",
        "/root/.cache/deno",
        "volume",
        "deno-cache",
    ),
    ("caddy-data", WEB, "web", "/data", "volume", "caddy_data"),
    (
        "caddy-config",
        WEB,
        "web",
        "/config",
        "volume",
        "caddy_config",
    ),
];

/// Stable operator reason, without file contents or subprocess output.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RecoveryError(Cow<'static, str>);

impl RecoveryError {
    const fn new(reason: &'static str) -> Self {
        Self(Cow::Borrowed(reason))
    }

    fn reason(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RecoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RecoveryError {}

impl From<RecoveryError> for String {
    fn from(err: RecoveryError) -> Self {
        err.0.into_owned()
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct NativeProfile {
    no_edge: bool,
    all_edge_handlers_native: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Fingerprint {
    sha256: String,
    bytes: u64,
    entries: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct MountIdentity {
    id: String,
    project: String,
    service: String,
    destination: String,
    kind: String,
    source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct MountEntry {
    id: String,
    project: String,
    service: String,
    destination: String,
    kind: String,
    source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    fingerprint: Option<Fingerprint>,
}

impl MountEntry {
    fn identity(&self) -> MountIdentity {
        MountIdentity {
            id: self.id.clone(),
            project: self.project.clone(),
            service: self.service.clone(),
            destination: self.destination.clone(),
            kind: self.kind.clone(),
            source: self.source.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckpointManifest {
    format: String,
    id: String,
    status: String,
    root: String,
    backup: String,
    created_at: String,
    mounts: Vec<MountEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    restore_started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    failed_data_preserved: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    restored_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RestoreResult {
    status: String,
    checkpoint: String,
    failed_data_preserved: bool,
    public_api_still_closed: bool,
}

#[derive(Debug, Deserialize)]
struct DockerMountRow {
    #[serde(rename = "Destination")]
    destination: Option<String>,
    #[serde(rename = "Type")]
    kind: Option<String>,
    #[serde(rename = "Source")]
    source: Option<String>,
    #[serde(rename = "Name")]
    name: Option<String>,
}

trait RecoveryUpdater {
    fn root(&self) -> &Path;
    fn state(&self) -> &Value;
    fn native_only(&self) -> Option<NativeProfile>;
    fn command(&self, args: &[&str], timeout_secs: Option<u64>) -> Result<Vec<u8>, RecoveryError>;
    fn compose(&self, kind: &str, args: &[&str]) -> Result<(), RecoveryError>;
    fn disk_free_bytes(&self, path: &Path) -> Result<u64, RecoveryError>;
    fn rename(&self, source: &Path, destination: &Path) -> io::Result<()> {
        fs::rename(source, destination)
    }
}

struct HostUpdater {
    root: PathBuf,
    state: Value,
    native_only: Option<NativeProfile>,
}

impl HostUpdater {
    fn load(root: PathBuf, native_only: Option<NativeProfile>) -> Self {
        let state_path = root.join("private/updates/state.json");
        let state = fs::read_to_string(&state_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .unwrap_or_else(|| json!({}));
        Self {
            root,
            state,
            native_only,
        }
    }

    fn restart_old_runtime(&self) -> Result<bool, RecoveryError> {
        let writers = writers(self)?;
        let mut backend_args = vec![
            "up",
            "-d",
            "--wait",
            "--force-recreate",
            "--no-deps",
            "db",
            "mailpit",
        ];
        backend_args.extend(writers);
        self.compose("backend", &backend_args)?;
        self.compose(
            "web",
            &["up", "-d", "--wait", "--force-recreate", "--no-deps", "web"],
        )?;
        Ok(true)
    }

    fn verify_health(&self) -> Result<bool, RecoveryError> {
        let running = inspect(self, WEB, "web", "{{.State.Running}}")?;
        let paused = inspect(self, WEB, "web", "{{.State.Paused}}")?;
        if running != "true" || paused != "false" {
            return Ok(false);
        }
        let writers = writers(self)?;
        for service in ["db", "mailpit"].into_iter().chain(writers.iter().copied()) {
            if inspect(self, BACKEND, service, "{{.State.Running}}")? != "true" {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

impl RecoveryUpdater for HostUpdater {
    fn root(&self) -> &Path {
        &self.root
    }

    fn state(&self) -> &Value {
        &self.state
    }

    fn native_only(&self) -> Option<NativeProfile> {
        self.native_only
    }

    fn command(&self, args: &[&str], timeout_secs: Option<u64>) -> Result<Vec<u8>, RecoveryError> {
        let Some((&program, rest)) = args.split_first() else {
            return Err(RecoveryError::new("recovery_command_failed"));
        };
        let mut cmd = Command::new(program);
        cmd.args(rest)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|_| RecoveryError::new("recovery_command_failed"))?;
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let deadline = Instant::now() + Duration::from_secs(timeout_secs.unwrap_or(60));

        std::thread::scope(|scope| {
            let stdout_handle = scope.spawn(move || -> io::Result<Vec<u8>> {
                let mut buf = Vec::new();
                if let Some(mut pipe) = stdout_pipe {
                    pipe.read_to_end(&mut buf)?;
                }
                Ok(buf)
            });
            let stderr_handle = scope.spawn(move || -> io::Result<Vec<u8>> {
                let mut buf = Vec::new();
                if let Some(mut pipe) = stderr_pipe {
                    pipe.read_to_end(&mut buf)?;
                }
                Ok(buf)
            });

            let status = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break Ok(status),
                    Ok(None) => {
                        if Instant::now() >= deadline {
                            let _ = child.kill();
                            let _ = child.wait();
                            break Err(RecoveryError::new("recovery_command_failed"));
                        }
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    Err(_) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Err(RecoveryError::new("recovery_command_failed"));
                    }
                }
            }?;

            let stdout = stdout_handle
                .join()
                .map_err(|_| RecoveryError::new("recovery_command_failed"))?
                .map_err(|_| RecoveryError::new("recovery_command_failed"))?;
            let _stderr = stderr_handle
                .join()
                .map_err(|_| RecoveryError::new("recovery_command_failed"))?
                .map_err(|_| RecoveryError::new("recovery_command_failed"))?;
            if !status.success() {
                return Err(RecoveryError::new("recovery_command_failed"));
            }
            Ok(stdout)
        })
    }

    fn compose(&self, kind: &str, args: &[&str]) -> Result<(), RecoveryError> {
        let hostinger = self.root.join("source/deploy/hostinger");
        let (directory, env_file) = match kind {
            "backend" => (
                hostinger.join("selfhost"),
                self.root.join("private/selfhost.env"),
            ),
            "web" => (
                hostinger.join("portal"),
                self.root.join("private/portal.env"),
            ),
            _ => return Err(RecoveryError::new("recovery_command_failed")),
        };
        let compose_file = directory.join("compose.yml");
        let mut cmd_args: Vec<String> = vec![
            "docker".into(),
            "compose".into(),
            "--project-directory".into(),
            directory.to_string_lossy().into_owned(),
            "--env-file".into(),
            env_file.to_string_lossy().into_owned(),
            "-f".into(),
            compose_file.to_string_lossy().into_owned(),
        ];
        if kind == "backend" && self.native_only.is_some_and(|p| p.no_edge) {
            let native_file = directory.join("compose.native.yml");
            cmd_args.push("-f".into());
            cmd_args.push(native_file.to_string_lossy().into_owned());
        }
        cmd_args.extend(args.iter().map(|s| (*s).to_owned()));
        let refs: Vec<&str> = cmd_args.iter().map(String::as_str).collect();
        self.command(&refs, Some(600))?;
        Ok(())
    }

    #[cfg(unix)]
    fn disk_free_bytes(&self, path: &Path) -> Result<u64, RecoveryError> {
        let stats = statvfs(path)
            .map_err(|_| RecoveryError::new("insufficient_space_for_atomic_runtime_recovery"))?;
        Ok(u64::from(stats.f_bavail).saturating_mul(u64::from(stats.f_frsize)))
    }

    #[cfg(not(unix))]
    fn disk_free_bytes(&self, _path: &Path) -> Result<u64, RecoveryError> {
        Err(RecoveryError::new(
            "insufficient_space_for_atomic_runtime_recovery",
        ))
    }
}

/// Return UTC ISO-8601 timestamp for recorded recovery state.
fn now_iso() -> String {
    Timestamp::now().to_string()
}

fn random_hex_32() -> String {
    format!("{:032x}", rand::random::<u128>())
}

fn has_no_symlink_ancestors(path: &Path) -> bool {
    for ancestor in path.ancestors().skip(1) {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        match fs::symlink_metadata(ancestor) {
            Ok(meta) if !meta.file_type().is_symlink() => {}
            _ => return false,
        }
    }
    true
}

/// Reject symlinks in the target and ancestor directories before using a recovery path.
fn plain_directory(path: &Path) -> Result<PathBuf, RecoveryError> {
    let info =
        fs::symlink_metadata(path).map_err(|_| RecoveryError::new("unsafe_recovery_directory"))?;
    if info.file_type().is_symlink() || !info.is_dir() || !has_no_symlink_ancestors(path) {
        return Err(RecoveryError::new("unsafe_recovery_directory"));
    }
    Ok(path.to_path_buf())
}

/// Create and validate a private recovery directory.
fn private_directory(path: &Path) -> Result<(), RecoveryError> {
    #[cfg(unix)]
    {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)
            .map_err(|_| RecoveryError::new("unsafe_recovery_directory"))?;
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(path).map_err(|_| RecoveryError::new("unsafe_recovery_directory"))?;
    }
    plain_directory(path)?;
    #[cfg(unix)]
    {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|_| RecoveryError::new("unsafe_recovery_directory"))?;
    }
    Ok(())
}

/// Accept only private regular recovery metadata owned by the current user.
fn private_file(path: &Path) -> Result<PathBuf, RecoveryError> {
    let info = fs::symlink_metadata(path)
        .map_err(|_| RecoveryError::new("unsafe_private_recovery_metadata"))?;
    if info.file_type().is_symlink() || !info.is_file() {
        return Err(RecoveryError::new("unsafe_private_recovery_metadata"));
    }
    #[cfg(unix)]
    {
        if info.mode() & 0o077 != 0 || info.uid() != geteuid().as_raw() {
            return Err(RecoveryError::new("unsafe_private_recovery_metadata"));
        }
    }
    Ok(path.to_path_buf())
}

fn read_private_bytes(path: &Path) -> Result<Vec<u8>, RecoveryError> {
    let checked = private_file(path)?;
    let mut file = open_nofollow_readonly(&checked)
        .map_err(|_| RecoveryError::new("unsafe_private_recovery_metadata"))?;
    let info = file
        .metadata()
        .map_err(|_| RecoveryError::new("unsafe_private_recovery_metadata"))?;
    if !info.is_file() || info.len() > MAX_METADATA_BYTES {
        return Err(RecoveryError::new("unsafe_private_recovery_metadata"));
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(MAX_METADATA_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| RecoveryError::new("unsafe_private_recovery_metadata"))?;
    if bytes.len() as u64 > MAX_METADATA_BYTES {
        return Err(RecoveryError::new("unsafe_private_recovery_metadata"));
    }
    Ok(bytes)
}

#[cfg(unix)]
fn open_nofollow_readonly(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(not(unix))]
fn open_nofollow_readonly(path: &Path) -> io::Result<File> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "symlink or non-file",
        ));
    }
    File::open(path)
}

#[cfg(unix)]
fn open_exclusive_private(path: &Path, mode: u32) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
}

#[cfg(not(unix))]
fn open_exclusive_private(path: &Path, _mode: u32) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// Flush and fsync new private metadata before atomically replacing the destination.
fn save_json<T: Serialize>(path: &Path, value: &T) -> Result<(), RecoveryError> {
    let parent = path
        .parent()
        .ok_or_else(|| RecoveryError::new("unsafe_private_recovery_metadata"))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| RecoveryError::new("unsafe_private_recovery_metadata"))?;
    let temporary = parent.join(format!(".{name}.{}", random_hex_32()));
    let mut file = open_exclusive_private(&temporary, 0o600)
        .map_err(|_| RecoveryError::new("unsafe_private_recovery_metadata"))?;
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
        return Err(RecoveryError::new("unsafe_private_recovery_metadata"));
    }
    if fs::rename(&temporary, path).is_err() {
        let _ = fs::remove_file(&temporary);
        return Err(RecoveryError::new("unsafe_private_recovery_metadata"));
    }
    Ok(())
}

/// Derive the expected container name from the fixed Compose project and service.
fn container(project: &str, service: &str) -> String {
    format!("{project}-{service}-1")
}

/// Confirm the actual Compose project label before treating container metadata as ownership evidence.
fn inspect(
    updater: &(impl RecoveryUpdater + ?Sized),
    project: &str,
    service: &str,
    expression: &str,
) -> Result<String, RecoveryError> {
    let name = container(project, service);
    let owner_bytes = updater.command(
        &[
            "docker",
            "inspect",
            "--format",
            r#"{{index .Config.Labels "com.docker.compose.project"}}"#,
            &name,
        ],
        None,
    )?;
    let owner = String::from_utf8(owner_bytes)
        .map_err(|_| RecoveryError::new("recovery_container_ownership_mismatch"))?;
    if owner.trim() != project {
        return Err(RecoveryError::new("recovery_container_ownership_mismatch"));
    }
    let output = updater.command(&["docker", "inspect", "--format", expression, &name], None)?;
    let text = String::from_utf8(output)
        .map_err(|_| RecoveryError::new("recovery_container_ownership_mismatch"))?;
    Ok(text.trim().to_owned())
}

/// Require the public API fence to be active under the known installation root.
fn gate(updater: &(impl RecoveryUpdater + ?Sized)) -> Result<PathBuf, RecoveryError> {
    let abs_root = std::path::absolute(updater.root())
        .map_err(|_| RecoveryError::new("unsafe_recovery_directory"))?;
    let root = plain_directory(&abs_root)?;
    let maintenance = root.join("www/maintenance.enabled");
    let info = fs::symlink_metadata(&maintenance)
        .map_err(|_| RecoveryError::new("recovery_requires_closed_public_api"))?;
    if info.file_type().is_symlink() || !info.is_file() {
        return Err(RecoveryError::new("recovery_requires_closed_public_api"));
    }
    Ok(root)
}

fn writers(updater: &(impl RecoveryUpdater + ?Sized)) -> Result<Vec<&'static str>, RecoveryError> {
    let Some(profile) = updater.native_only() else {
        return Ok(WRITERS.to_vec());
    };
    if !profile.no_edge {
        return Ok(WRITERS.to_vec());
    }
    let project_filter = format!("label=com.docker.compose.project={BACKEND}");
    let service_filter = "label=com.docker.compose.service=functions";
    let ps_out = updater.command(
        &[
            "docker",
            "ps",
            "-aq",
            "--filter",
            &project_filter,
            "--filter",
            service_filter,
        ],
        None,
    )?;
    if !profile.all_edge_handlers_native || !String::from_utf8_lossy(&ps_out).trim().is_empty() {
        return Err(RecoveryError::new("unexpected_edge_container"));
    }
    Ok(WRITERS
        .into_iter()
        .filter(|&service| service != "functions")
        .collect())
}

/// Check each backend writer is stopped; issuing a stop command alone does not establish quiescence.
fn stopped_writers(updater: &(impl RecoveryUpdater + ?Sized)) -> Result<(), RecoveryError> {
    for service in writers(updater)? {
        if inspect(updater, BACKEND, service, "{{.State.Running}}")? != "false" {
            return Err(RecoveryError::new(
                "recovery_requires_stopped_backend_writers",
            ));
        }
    }
    Ok(())
}

/// Require a fresh complete private update backup in the expected owned path.
fn backup(
    updater: &(impl RecoveryUpdater + ?Sized),
    root: &Path,
) -> Result<PathBuf, RecoveryError> {
    let raw = updater
        .state()
        .get("lastBackup")
        .and_then(Value::as_str)
        .ok_or_else(|| RecoveryError::new("recovery_requires_fresh_complete_backup"))?;
    let backup = plain_directory(Path::new(raw))?;
    if backup.parent() != Some(root.join("private/update-backups").as_path()) {
        return Err(RecoveryError::new("unexpected_recovery_backup_path"));
    }
    let info = fs::symlink_metadata(&backup)
        .map_err(|_| RecoveryError::new("unsafe_private_recovery_backup"))?;
    #[cfg(unix)]
    {
        if info.mode() & 0o077 != 0 || info.uid() != geteuid().as_raw() {
            return Err(RecoveryError::new("unsafe_private_recovery_backup"));
        }
    }
    #[cfg(not(unix))]
    {
        if !info.is_dir() {
            return Err(RecoveryError::new("unsafe_private_recovery_backup"));
        }
    }
    let manifest_bytes = read_private_bytes(&backup.join("manifest.json"))?;
    let metadata: Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| RecoveryError::new("recovery_requires_fresh_complete_backup"))?;
    let created_str = metadata
        .get("createdAt")
        .and_then(Value::as_str)
        .ok_or_else(|| RecoveryError::new("recovery_requires_fresh_complete_backup"))?;
    let stamp: Timestamp = created_str
        .parse()
        .map_err(|_| RecoveryError::new("recovery_requires_fresh_complete_backup"))?;
    let now = Timestamp::now();
    let age = stamp.duration_until(now);
    let status = metadata.get("status").and_then(Value::as_str);
    if status != Some("complete")
        || stamp > now
        || age >= SignedDuration::from_secs(BACKUP_MAX_AGE_SECS)
    {
        return Err(RecoveryError::new(
            "recovery_requires_fresh_complete_backup",
        ));
    }
    Ok(backup)
}

/// Verify exact bind/volume paths and Docker labels; reject overlapping recovery sources.
fn mounts(
    updater: &(impl RecoveryUpdater + ?Sized),
    root: &Path,
) -> Result<Vec<MountEntry>, RecoveryError> {
    let docker_root_raw =
        updater.command(&["docker", "info", "--format", "{{.DockerRootDir}}"], None)?;
    let docker_root_str = String::from_utf8(docker_root_raw)
        .map_err(|_| RecoveryError::new("unsafe_recovery_directory"))?;
    let docker_root = plain_directory(Path::new(docker_root_str.trim()))?;

    let mut result = Vec::new();
    let active_writers = writers(updater)?;
    for &(identity, project, service, destination, kind, value) in &MOUNTS {
        if service == "functions" && !active_writers.contains(&"functions") {
            continue;
        }
        let raw_mounts = inspect(updater, project, service, "{{json .Mounts}}")?;
        let rows: Vec<DockerMountRow> = serde_json::from_str(&raw_mounts)
            .map_err(|_| RecoveryError::new("unexpected_recovery_service_mount"))?;
        let matches: Vec<&DockerMountRow> = rows
            .iter()
            .filter(|row| row.destination.as_deref() == Some(destination))
            .collect();
        if matches.len() != 1 || matches[0].kind.as_deref() != Some(kind) {
            return Err(RecoveryError::new("unexpected_recovery_service_mount"));
        }
        let row = matches[0];
        let raw_source = row
            .source
            .as_deref()
            .ok_or_else(|| RecoveryError::new("unexpected_recovery_service_mount"))?;
        let source = plain_directory(Path::new(raw_source))?;
        if kind == "bind" {
            if source != root.join(value) {
                return Err(RecoveryError::new("unexpected_recovery_bind_path"));
            }
        } else {
            let volume = format!("{project}_{value}");
            let expected_source = docker_root.join("volumes").join(&volume).join("_data");
            if row.name.as_deref() != Some(volume.as_str()) || source != expected_source {
                return Err(RecoveryError::new("unexpected_recovery_volume_path"));
            }
            for (label, expected) in [("project", project), ("volume", value)] {
                let format_expr = format!(r#"{{{{index .Labels "com.docker.compose.{label}"}}}}"#);
                let actual_bytes = updater.command(
                    &[
                        "docker",
                        "volume",
                        "inspect",
                        "--format",
                        &format_expr,
                        &volume,
                    ],
                    None,
                )?;
                let actual = String::from_utf8(actual_bytes)
                    .map_err(|_| RecoveryError::new("recovery_volume_ownership_mismatch"))?;
                if actual.trim() != expected {
                    return Err(RecoveryError::new("recovery_volume_ownership_mismatch"));
                }
            }
        }
        result.push(MountEntry {
            id: identity.to_owned(),
            project: project.to_owned(),
            service: service.to_owned(),
            destination: destination.to_owned(),
            kind: kind.to_owned(),
            source: source.to_string_lossy().into_owned(),
            fingerprint: None,
        });
    }

    let unique_sources: BTreeSet<&str> = result.iter().map(|row| row.source.as_str()).collect();
    if unique_sources.len() != result.len() {
        return Err(RecoveryError::new("overlapping_recovery_mounts"));
    }
    for (idx, left) in result.iter().enumerate() {
        let left_path = Path::new(&left.source);
        for (other_idx, right) in result.iter().enumerate() {
            if idx != other_idx && left_path.starts_with(&right.source) {
                return Err(RecoveryError::new("overlapping_recovery_mounts"));
            }
        }
    }
    Ok(result)
}

fn ensure_link_is_inside(root: &Path, link: &Path) -> Result<(), RecoveryError> {
    let mut current = link
        .parent()
        .ok_or_else(|| RecoveryError::new("recovery_external_symlink_requires_review"))?
        .to_path_buf();
    let mut remaining = vec![
        link.file_name()
            .ok_or_else(|| RecoveryError::new("recovery_external_symlink_requires_review"))?
            .to_os_string(),
    ];
    let mut hops = 0usize;
    while let Some(part) = remaining.pop() {
        if part == "." {
            continue;
        }
        if part == ".." {
            if current == root || !current.pop() {
                return Err(RecoveryError::new(
                    "recovery_external_symlink_requires_review",
                ));
            }
            continue;
        }
        let next = current.join(part);
        match fs::symlink_metadata(&next) {
            Ok(meta) if meta.file_type().is_symlink() => {
                hops += 1;
                if hops > 40 {
                    return Err(RecoveryError::new("recovery_symlink_cycle_requires_review"));
                }
                let target = fs::read_link(&next)
                    .map_err(|_| RecoveryError::new("recovery_fingerprint_failed"))?;
                if target.is_absolute() {
                    return Err(RecoveryError::new(
                        "recovery_absolute_symlink_requires_review",
                    ));
                }
                remaining.extend(
                    target
                        .components()
                        .rev()
                        .map(|c| c.as_os_str().to_os_string()),
                );
            }
            Ok(_) => current = next,
            Err(err) if err.kind() == io::ErrorKind::NotFound => current = next,
            Err(_) => return Err(RecoveryError::new("recovery_fingerprint_failed")),
        }
    }
    Ok(())
}

fn python_json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{0009}' => out.push_str("\\t"),
            '\u{000a}' => out.push_str("\\n"),
            '\u{000c}' => out.push_str("\\f"),
            '\u{000d}' => out.push_str("\\r"),
            ch if (ch as u32) < 0x20 || (ch as u32) >= 0x7f => {
                let code = ch as u32;
                if code <= 0xffff {
                    out.push_str(&format!("\\u{code:04x}"));
                } else {
                    let scalar = code - 0x10000;
                    let high = 0xd800 + (scalar >> 10);
                    let low = 0xdc00 + (scalar & 0x3ff);
                    out.push_str(&format!("\\u{high:04x}\\u{low:04x}"));
                }
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn relative_name(root: &Path, path: &Path) -> Result<String, RecoveryError> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| RecoveryError::new("recovery_fingerprint_failed"))?;
    if relative.as_os_str().is_empty() {
        return Ok(".".to_owned());
    }
    let mut name = String::new();
    for component in relative.components() {
        let Component::Normal(part) = component else {
            return Err(RecoveryError::new("recovery_fingerprint_failed"));
        };
        if !name.is_empty() {
            name.push('/');
        }
        name.push_str(
            part.to_str()
                .ok_or_else(|| RecoveryError::new("recovery_fingerprint_failed"))?,
        );
    }
    Ok(name)
}

#[cfg(unix)]
fn metadata_fields(meta: &fs::Metadata) -> (u32, u32, u32) {
    (meta.mode() & 0o7777, meta.uid(), meta.gid())
}

#[cfg(not(unix))]
fn metadata_fields(meta: &fs::Metadata) -> (u32, u32, u32) {
    let mode = if meta.is_dir() {
        0o755
    } else if meta.permissions().readonly() {
        0o444
    } else {
        0o644
    };
    (mode, 0, 0)
}

fn sha_file(path: &Path) -> Result<(u64, String), RecoveryError> {
    let mut file = open_nofollow_readonly(path)
        .map_err(|_| RecoveryError::new("recovery_fingerprint_failed"))?;
    let meta = file
        .metadata()
        .map_err(|_| RecoveryError::new("recovery_fingerprint_failed"))?;
    if !meta.is_file() {
        return Err(RecoveryError::new("recovery_special_file_requires_review"));
    }
    let size = meta.len();
    let mut digest = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buf)
            .map_err(|_| RecoveryError::new("recovery_fingerprint_failed"))?;
        if read == 0 {
            break;
        }
        digest.update(&buf[..read]);
    }
    Ok((size, format!("{:x}", digest.finalize())))
}

/// Hash bytes and file metadata without following any symbolic link.
fn tree_fingerprint(root: &Path) -> Result<Fingerprint, RecoveryError> {
    let root = plain_directory(root)?;
    let mut records: Vec<(String, String)> = Vec::new();
    let mut byte_count = 0u64;
    let mut pending = vec![root.clone()];

    while let Some(path) = pending.pop() {
        let info = fs::symlink_metadata(&path)
            .map_err(|_| RecoveryError::new("recovery_fingerprint_failed"))?;
        let name = relative_name(&root, &path)?;
        let (mode, uid, gid) = metadata_fields(&info);
        let prefix = format!("[{},{mode},{uid},{gid}", python_json_string(&name));

        if info.file_type().is_symlink() {
            let target = fs::read_link(&path)
                .map_err(|_| RecoveryError::new("recovery_fingerprint_failed"))?;
            if target.is_absolute() {
                return Err(RecoveryError::new(
                    "recovery_absolute_symlink_requires_review",
                ));
            }
            ensure_link_is_inside(&root, &path)?;
            let target_str = target
                .to_str()
                .ok_or_else(|| RecoveryError::new("recovery_fingerprint_failed"))?;
            records.push((
                name,
                format!("{prefix},\"link\",{}]", python_json_string(target_str)),
            ));
        } else if info.is_dir() {
            let entries = fs::read_dir(&path)
                .map_err(|_| RecoveryError::new("recovery_fingerprint_failed"))?;
            for entry in entries {
                let entry = entry.map_err(|_| RecoveryError::new("recovery_fingerprint_failed"))?;
                pending.push(entry.path());
            }
            records.push((name, format!("{prefix},\"directory\"]")));
        } else if info.is_file() {
            let (size, sha) = sha_file(&path)?;
            byte_count = byte_count
                .checked_add(size)
                .ok_or_else(|| RecoveryError::new("recovery_fingerprint_failed"))?;
            records.push((
                name,
                format!("{prefix},\"file\",{size},{}]", python_json_string(&sha)),
            ));
        } else {
            return Err(RecoveryError::new("recovery_special_file_requires_review"));
        }
    }

    records.sort_by(|left, right| left.0.cmp(&right.0));
    let mut encoded = Sha256::new();
    encoded.update(b"[");
    for (idx, (_, record)) in records.iter().enumerate() {
        if idx > 0 {
            encoded.update(b",");
        }
        encoded.update(record.as_bytes());
    }
    encoded.update(b"]");

    Ok(Fingerprint {
        sha256: format!("{:x}", encoded.finalize()),
        bytes: byte_count,
        entries: records.len(),
    })
}

/// Estimate copy size from live data; compute the exact fingerprint only after stopping writers.
fn live_size(root: &Path) -> Result<u64, RecoveryError> {
    let mut total = 0u64;
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return Err(RecoveryError::new("unsafe_recovery_directory")),
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => return Err(RecoveryError::new("unsafe_recovery_directory")),
            };
            let path = entry.path();
            let info = match fs::symlink_metadata(&path) {
                Ok(info) => info,
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => return Err(RecoveryError::new("unsafe_recovery_directory")),
            };
            if info.is_dir() && !info.file_type().is_symlink() {
                pending.push(path);
            } else if info.is_file() && !info.file_type().is_symlink() {
                total = total.checked_add(info.len()).ok_or_else(|| {
                    RecoveryError::new("insufficient_space_for_atomic_runtime_recovery")
                })?;
            }
        }
    }
    Ok(total)
}

#[cfg(unix)]
fn same_device(left: &Path, right: &Path) -> Result<bool, RecoveryError> {
    let ml = fs::metadata(left).map_err(|_| RecoveryError::new("unsafe_recovery_directory"))?;
    let mr = fs::metadata(right).map_err(|_| RecoveryError::new("unsafe_recovery_directory"))?;
    Ok(ml.dev() == mr.dev())
}

#[cfg(not(unix))]
fn same_device(left: &Path, right: &Path) -> Result<bool, RecoveryError> {
    let _ = (
        fs::metadata(left).map_err(|_| RecoveryError::new("unsafe_recovery_directory"))?,
        fs::metadata(right).map_err(|_| RecoveryError::new("unsafe_recovery_directory"))?,
    );
    Ok(true)
}

/// Copy metadata and bytes through a controlled process with a timeout.
fn copy_tree(
    updater: &(impl RecoveryUpdater + ?Sized),
    source: &Path,
    target: &Path,
) -> Result<(), RecoveryError> {
    #[cfg(unix)]
    {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(target)
            .map_err(|_| RecoveryError::new("unsafe_recovery_directory"))?;
    }
    #[cfg(not(unix))]
    {
        fs::create_dir(target).map_err(|_| RecoveryError::new("unsafe_recovery_directory"))?;
    }
    let source_dot = format!("{}/.", source.to_string_lossy());
    let target_str = target.to_string_lossy();
    updater.command(
        &["cp", "-a", "--reflink=auto", &source_dot, &target_str],
        Some(1800),
    )?;
    Ok(())
}

/// Capture hashed physical copies of the approved mounts after ownership, lock and space checks.
fn create_checkpoint(updater: &(impl RecoveryUpdater + ?Sized)) -> Result<PathBuf, RecoveryError> {
    let root = gate(updater)?;
    stopped_writers(updater)?;
    let backup = backup(updater, &root)?;
    let mut mounts = mounts(updater, &root)?;
    let checkpoint = backup.join("rollback-state");
    if checkpoint.symlink_metadata().is_ok() {
        return Err(RecoveryError::new("recovery_checkpoint_already_exists"));
    }

    let mut size = 0u64;
    for item in &mounts {
        let source = Path::new(&item.source);
        if !same_device(source, &backup)? {
            return Err(RecoveryError::new(
                "recovery_cross_filesystem_mount_requires_review",
            ));
        }
        size = size
            .checked_add(live_size(source)?)
            .ok_or_else(|| RecoveryError::new("insufficient_space_for_atomic_runtime_recovery"))?;
    }
    let required = size
        .checked_mul(2)
        .and_then(|v| v.checked_add(MIN_FREE))
        .ok_or_else(|| RecoveryError::new("insufficient_space_for_atomic_runtime_recovery"))?;
    if updater.disk_free_bytes(&backup)? < required {
        return Err(RecoveryError::new(
            "insufficient_space_for_atomic_runtime_recovery",
        ));
    }

    private_directory(&checkpoint)?;
    private_directory(&checkpoint.join("copies"))?;
    let identity = random_hex_32();
    let mut owner_file = open_exclusive_private(&checkpoint.join(".owner"), 0o600)
        .map_err(|_| RecoveryError::new("unsafe_private_recovery_metadata"))?;
    owner_file
        .write_all(identity.as_bytes())
        .map_err(|_| RecoveryError::new("unsafe_private_recovery_metadata"))?;
    owner_file
        .sync_all()
        .map_err(|_| RecoveryError::new("unsafe_private_recovery_metadata"))?;

    let mut metadata = CheckpointManifest {
        format: FORMAT.to_owned(),
        id: identity,
        status: "incomplete".to_owned(),
        root: root.to_string_lossy().into_owned(),
        backup: backup.to_string_lossy().into_owned(),
        created_at: now_iso(),
        mounts: mounts.clone(),
        restore_started_at: None,
        failed_data_preserved: None,
        restored_at: None,
    };
    save_json(&checkpoint.join("manifest.json"), &metadata)?;

    let mut paused: Vec<String> = Vec::new();
    let mut stopped = false;

    let capture_result: Result<(), RecoveryError> = (|| {
        let service = "web";
        if inspect(updater, WEB, service, "{{.State.Running}}")? != "true"
            || inspect(updater, WEB, service, "{{.State.Paused}}")? != "false"
        {
            return Err(RecoveryError::new(
                "recovery_requires_running_unpaused_web_services",
            ));
        }
        let name = container(WEB, service);
        paused.push(name.clone());
        updater.command(&["docker", "pause", &name], None)?;
        stopped = true;
        updater.compose("backend", &["stop", "db", "mailpit"])?;

        let mut fingerprints = Vec::with_capacity(mounts.len());
        let mut exact_size = 0u64;
        for item in &mounts {
            let fp = tree_fingerprint(Path::new(&item.source))?;
            exact_size = exact_size.checked_add(fp.bytes).ok_or_else(|| {
                RecoveryError::new("insufficient_space_for_atomic_runtime_recovery")
            })?;
            fingerprints.push(fp);
        }
        let exact_required = exact_size
            .checked_mul(2)
            .and_then(|v| v.checked_add(MIN_FREE))
            .ok_or_else(|| RecoveryError::new("insufficient_space_for_atomic_runtime_recovery"))?;
        if updater.disk_free_bytes(&backup)? < exact_required {
            return Err(RecoveryError::new(
                "insufficient_space_for_atomic_runtime_recovery",
            ));
        }

        for (item, fp) in mounts.iter_mut().zip(fingerprints) {
            let source = Path::new(&item.source);
            let target = checkpoint.join("copies").join(&item.id);
            copy_tree(updater, source, &target)?;
            if tree_fingerprint(&target)? != fp {
                return Err(RecoveryError::new("recovery_checkpoint_copy_mismatch"));
            }
            item.fingerprint = Some(fp);
        }

        metadata.status = "complete".to_owned();
        metadata.mounts = mounts;
        save_json(&checkpoint.join("manifest.json"), &metadata)?;
        Ok(())
    })();

    let mut resume_failures = false;
    if stopped
        && updater
            .compose("backend", &["up", "-d", "--wait", "db", "mailpit"])
            .is_err()
    {
        resume_failures = true;
    }
    for name in paused.iter().rev() {
        if updater.command(&["docker", "unpause", name], None).is_err() {
            resume_failures = true;
        }
    }
    if resume_failures {
        return Err(RecoveryError::new(
            "recovery_original_services_resume_failed",
        ));
    }

    capture_result?;
    Ok(checkpoint)
}

/// Reject rollback after public access resumes; preserve both data states and recovery evidence during directory swaps.
fn restore_checkpoint(
    updater: &(impl RecoveryUpdater + ?Sized),
    checkpoint: &Path,
    public_unblocked: bool,
    mut restart_old_runtime: impl FnMut() -> Result<bool, RecoveryError>,
    mut verify_health: impl FnMut() -> Result<bool, RecoveryError>,
) -> Result<RestoreResult, RecoveryError> {
    if public_unblocked {
        return Err(RecoveryError::new(
            "automatic_data_restore_forbidden_after_public_unblock",
        ));
    }
    let root = gate(updater)?;
    let last_backup = updater
        .state()
        .get("lastBackup")
        .and_then(Value::as_str)
        .unwrap_or("");
    let backup = plain_directory(Path::new(last_backup))?;
    let checkpoint = plain_directory(checkpoint)?;
    if checkpoint != backup.join("rollback-state")
        || backup.parent() != Some(root.join("private/update-backups").as_path())
    {
        return Err(RecoveryError::new("unexpected_recovery_checkpoint_path"));
    }

    let manifest_bytes = read_private_bytes(&checkpoint.join("manifest.json"))?;
    let mut metadata: CheckpointManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| RecoveryError::new("invalid_or_consumed_runtime_checkpoint"))?;
    let owner_bytes = read_private_bytes(&checkpoint.join(".owner"))?;
    let owner = String::from_utf8(owner_bytes)
        .map_err(|_| RecoveryError::new("invalid_or_consumed_runtime_checkpoint"))?;

    if metadata.format != FORMAT
        || metadata.status != "complete"
        || metadata.root != root.to_string_lossy()
        || metadata.backup != backup.to_string_lossy()
        || owner != metadata.id
    {
        return Err(RecoveryError::new("invalid_or_consumed_runtime_checkpoint"));
    }

    let current = mounts(updater, &root)?;
    let current_identities: Vec<MountIdentity> = current.iter().map(MountEntry::identity).collect();
    let expected_identities: Vec<MountIdentity> =
        metadata.mounts.iter().map(MountEntry::identity).collect();
    if current_identities != expected_identities {
        return Err(RecoveryError::new(
            "runtime_recovery_mount_identity_changed",
        ));
    }

    let mut total_bytes = 0u64;
    for item in &metadata.mounts {
        if !same_device(Path::new(&item.source), &checkpoint)? {
            return Err(RecoveryError::new(
                "recovery_cross_filesystem_mount_requires_review",
            ));
        }
        let expected_fp = item
            .fingerprint
            .as_ref()
            .ok_or_else(|| RecoveryError::new("runtime_recovery_checkpoint_corrupted"))?;
        let copy_fp = tree_fingerprint(&checkpoint.join("copies").join(&item.id))?;
        if &copy_fp != expected_fp {
            return Err(RecoveryError::new("runtime_recovery_checkpoint_corrupted"));
        }
        total_bytes = total_bytes
            .checked_add(expected_fp.bytes)
            .ok_or_else(|| RecoveryError::new("insufficient_space_for_runtime_restore"))?;
    }

    let prepared = checkpoint.join("restore-prepared");
    let failed = checkpoint.join("failed-state");
    if prepared.symlink_metadata().is_ok() || failed.symlink_metadata().is_ok() {
        return Err(RecoveryError::new(
            "runtime_recovery_previous_attempt_requires_review",
        ));
    }

    let required = total_bytes
        .checked_add(MIN_FREE)
        .ok_or_else(|| RecoveryError::new("insufficient_space_for_runtime_restore"))?;
    if updater.disk_free_bytes(&backup)? < required {
        return Err(RecoveryError::new("insufficient_space_for_runtime_restore"));
    }

    private_directory(&prepared)?;
    private_directory(&failed)?;
    for item in &metadata.mounts {
        let target = prepared.join(&item.id);
        copy_tree(updater, &checkpoint.join("copies").join(&item.id), &target)?;
        let expected_fp = item
            .fingerprint
            .as_ref()
            .ok_or_else(|| RecoveryError::new("prepared_runtime_restore_mismatch"))?;
        if &tree_fingerprint(&target)? != expected_fp {
            return Err(RecoveryError::new("prepared_runtime_restore_mismatch"));
        }
    }

    let active_writers = writers(updater)?;
    let mut stop_args = vec!["stop"];
    stop_args.extend(active_writers);
    stop_args.push("db");
    stop_args.push("mailpit");
    updater.compose("backend", &stop_args)?;
    updater.compose("web", &["stop", "web"])?;
    stopped_writers(updater)?;

    metadata.status = "restoring".to_owned();
    metadata.restore_started_at = Some(now_iso());
    save_json(&checkpoint.join("manifest.json"), &metadata)?;

    let mut moved: Vec<&MountEntry> = Vec::new();
    let swap_res: Result<(), RecoveryError> = (|| {
        for item in &metadata.mounts {
            let source = Path::new(&item.source);
            plain_directory(source)?;
            updater
                .rename(source, &failed.join(&item.id))
                .map_err(|_| RecoveryError::new("runtime_restore_swap_failed"))?;
            moved.push(item);
            updater
                .rename(&prepared.join(&item.id), source)
                .map_err(|_| RecoveryError::new("runtime_restore_swap_failed"))?;
        }
        Ok(())
    })();

    if swap_res.is_err() {
        let mut rollback_errors = Vec::new();
        for item in moved.into_iter().rev() {
            let source = Path::new(&item.source);
            if source.symlink_metadata().is_ok()
                && let Err(err) = updater.rename(source, &prepared.join(&item.id))
            {
                eprintln!(
                    "failed to undo prepared restore rename for {}: {err}",
                    item.id
                );
                rollback_errors.push(format!("{}:rollback_prepared:{err}", item.id));
            }
            if let Err(err) = updater.rename(&failed.join(&item.id), source) {
                eprintln!(
                    "failed to restore original data rename for {}: {err}",
                    item.id
                );
                rollback_errors.push(format!("{}:rollback_failed:{err}", item.id));
            }
        }
        metadata.status = "restore_swap_failed".to_owned();
        save_json(&checkpoint.join("manifest.json"), &metadata)?;
        if rollback_errors.is_empty() {
            return Err(RecoveryError::new("runtime_restore_swap_failed"));
        }
        return Err(RecoveryError(Cow::Owned(format!(
            "runtime_restore_swap_failed ({})",
            rollback_errors.join("; ")
        ))));
    }

    metadata.status = "data_restored_pending_health".to_owned();
    metadata.failed_data_preserved = Some(true);
    save_json(&checkpoint.join("manifest.json"), &metadata)?;

    if !restart_old_runtime()? {
        return Err(RecoveryError::new("old_runtime_restart_failed"));
    }
    if !verify_health()? {
        return Err(RecoveryError::new("old_runtime_private_health_failed"));
    }

    gate(updater)?;
    metadata.status = "restored".to_owned();
    metadata.restored_at = Some(now_iso());
    save_json(&checkpoint.join("manifest.json"), &metadata)?;

    Ok(RestoreResult {
        status: "restored".to_owned(),
        checkpoint: checkpoint.to_string_lossy().into_owned(),
        failed_data_preserved: true,
        public_api_still_closed: true,
    })
}

enum CliAction {
    Fingerprint(PathBuf),
    Create {
        root: PathBuf,
        native_only: Option<NativeProfile>,
    },
    Restore {
        root: PathBuf,
        checkpoint: PathBuf,
        public_unblocked: bool,
        native_only: Option<NativeProfile>,
    },
}

fn usage_error() -> String {
    "expected --fingerprint PATH, --create-checkpoint [--root DIR] [--no-edge] [--all-edge-handlers-native] or --restore-checkpoint --checkpoint DIR [--root DIR] [--public-unblocked] [--no-edge] [--all-edge-handlers-native]".to_owned()
}

fn parse_cli_args(args: &[OsString]) -> Result<CliAction, String> {
    let Some((first, rest)) = args.split_first() else {
        return Err(usage_error());
    };
    if first == "--fingerprint" {
        if rest.len() != 1 {
            return Err(usage_error());
        }
        return Ok(CliAction::Fingerprint(PathBuf::from(&rest[0])));
    }
    let is_create = if first == "--create-checkpoint" {
        true
    } else if first == "--restore-checkpoint" {
        false
    } else {
        return Err(usage_error());
    };

    let mut root = PathBuf::from(DEFAULT_ROOT);
    let mut checkpoint: Option<PathBuf> = None;
    let mut public_unblocked = false;
    let mut no_edge = false;
    let mut all_edge_handlers_native = false;

    let mut iter = rest.iter();
    while let Some(arg) = iter.next() {
        if arg == "--root" {
            let val = iter.next().ok_or_else(usage_error)?;
            root = PathBuf::from(val);
        } else if arg == "--checkpoint" && !is_create {
            let val = iter.next().ok_or_else(usage_error)?;
            checkpoint = Some(PathBuf::from(val));
        } else if arg == "--public-unblocked" && !is_create {
            public_unblocked = true;
        } else if arg == "--no-edge" {
            no_edge = true;
        } else if arg == "--all-edge-handlers-native" {
            all_edge_handlers_native = true;
        } else {
            return Err(usage_error());
        }
    }

    let native_only = if no_edge || all_edge_handlers_native {
        Some(NativeProfile {
            no_edge,
            all_edge_handlers_native,
        })
    } else {
        None
    };

    if is_create {
        Ok(CliAction::Create { root, native_only })
    } else {
        let checkpoint = checkpoint.ok_or_else(usage_error)?;
        Ok(CliAction::Restore {
            root,
            checkpoint,
            public_unblocked,
            native_only,
        })
    }
}

pub(crate) fn run(args: &[OsString]) -> Result<(), String> {
    let action = parse_cli_args(args)?;
    match action {
        CliAction::Fingerprint(path) => {
            let fp = tree_fingerprint(&path)?;
            let encoded = serde_json::to_string(&fp)
                .map_err(|_| RecoveryError::new("recovery_fingerprint_failed").to_string())?;
            println!("{encoded}");
            Ok(())
        }
        CliAction::Create { root, native_only } => {
            let updater = HostUpdater::load(root, native_only);
            let checkpoint = create_checkpoint(&updater)?;
            let encoded = serde_json::to_string(&json!({
                "status": "complete",
                "checkpoint": checkpoint.to_string_lossy(),
            }))
            .map_err(|_| RecoveryError::new("unsafe_private_recovery_metadata").to_string())?;
            println!("{encoded}");
            Ok(())
        }
        CliAction::Restore {
            root,
            checkpoint,
            public_unblocked,
            native_only,
        } => {
            let updater = HostUpdater::load(root, native_only);
            let result = restore_checkpoint(
                &updater,
                &checkpoint,
                public_unblocked,
                || updater.restart_old_runtime(),
                || updater.verify_health(),
            )?;
            let encoded = serde_json::to_string(&result)
                .map_err(|_| RecoveryError::new("unsafe_private_recovery_metadata").to_string())?;
            println!("{encoded}");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    const GIB: u64 = 1024 * 1024 * 1024;

    struct Installation {
        _temp: tempfile::TempDir,
        root: PathBuf,
        state: Value,
        docker: PathBuf,
        calls: RefCell<Vec<Vec<String>>>,
        running: RefCell<BTreeMap<String, bool>>,
        paused: RefCell<BTreeMap<String, bool>>,
        mounts: BTreeMap<String, Vec<Value>>,
        paths: BTreeMap<String, PathBuf>,
        volume_labels: BTreeMap<String, (String, String)>,
        wrong_owner: RefCell<bool>,
        fail_copy: RefCell<bool>,
        free_bytes: RefCell<u64>,
        fail_rename_source: RefCell<Option<PathBuf>>,
        failed_rename_once: RefCell<bool>,
    }

    impl Installation {
        fn new() -> Self {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().join("instance");
            #[cfg(unix)]
            {
                fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
            }
            #[cfg(not(unix))]
            {
                fs::create_dir(&root).unwrap();
            }
            fs::create_dir_all(root.join("www")).unwrap();
            fs::write(
                root.join("www/maintenance.enabled"),
                "closed for fictional test",
            )
            .unwrap();

            let backup = root.join("private/update-backups/fictional");
            #[cfg(unix)]
            {
                fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(&backup)
                    .unwrap();
                fs::set_permissions(&backup, fs::Permissions::from_mode(0o700)).unwrap();
            }
            #[cfg(not(unix))]
            {
                fs::create_dir_all(&backup).unwrap();
            }
            let manifest = backup.join("manifest.json");
            fs::write(
                &manifest,
                serde_json::to_string(&json!({
                    "status": "complete",
                    "createdAt": Timestamp::now().to_string(),
                }))
                .unwrap(),
            )
            .unwrap();
            #[cfg(unix)]
            fs::set_permissions(&manifest, fs::Permissions::from_mode(0o600)).unwrap();

            let state = json!({ "lastBackup": backup.to_string_lossy() });
            let docker = root.join("docker");
            fs::create_dir(&docker).unwrap();

            let mut running = BTreeMap::new();
            for name in WRITERS {
                running.insert(container(BACKEND, name), false);
            }
            let mut paused = BTreeMap::new();
            let mut mounts: BTreeMap<String, Vec<Value>> = BTreeMap::new();
            let mut paths = BTreeMap::new();
            let mut volume_labels = BTreeMap::new();

            for &(identity, project, service, destination, kind, value) in &MOUNTS {
                let name = container(project, service);
                running.entry(name.clone()).or_insert(true);
                paused.insert(name.clone(), false);
                let source = if kind == "bind" {
                    root.join(value)
                } else {
                    docker
                        .join("volumes")
                        .join(format!("{project}_{value}"))
                        .join("_data")
                };
                fs::create_dir_all(&source).unwrap();
                fs::write(
                    source.join("state.bin"),
                    format!("fictional preupdate {identity}").as_bytes(),
                )
                .unwrap();

                let mut entry = serde_json::Map::new();
                entry.insert("Destination".into(), json!(destination));
                entry.insert("Source".into(), json!(source.to_string_lossy()));
                entry.insert("Type".into(), json!(kind));
                if kind == "volume" {
                    let volume = format!("{project}_{value}");
                    entry.insert("Name".into(), json!(volume));
                    volume_labels.insert(volume, (project.to_owned(), value.to_owned()));
                }
                mounts.entry(name).or_default().push(Value::Object(entry));
                paths.insert(identity.to_owned(), source);
            }

            Self {
                _temp: temp,
                root,
                state,
                docker,
                calls: RefCell::new(Vec::new()),
                running: RefCell::new(running),
                paused: RefCell::new(paused),
                mounts,
                paths,
                volume_labels,
                wrong_owner: RefCell::new(false),
                fail_copy: RefCell::new(false),
                free_bytes: RefCell::new(64 * GIB),
                fail_rename_source: RefCell::new(None),
                failed_rename_once: RefCell::new(false),
            }
        }

        fn set_last_backup(&mut self, path: &Path) {
            self.state = json!({ "lastBackup": path.to_string_lossy() });
        }

        fn last_backup(&self) -> PathBuf {
            PathBuf::from(self.state["lastBackup"].as_str().unwrap())
        }

        fn restart_old(&self) -> Result<bool, RecoveryError> {
            let mut backend_args = vec![
                "up",
                "-d",
                "--wait",
                "--force-recreate",
                "--no-deps",
                "db",
                "mailpit",
            ];
            backend_args.extend(WRITERS);
            self.compose("backend", &backend_args)?;
            self.compose(
                "web",
                &["up", "-d", "--wait", "--force-recreate", "--no-deps", "web"],
            )?;
            Ok(true)
        }

        fn is_running(&self, project: &str, service: &str) -> bool {
            *self
                .running
                .borrow()
                .get(&container(project, service))
                .unwrap()
        }

        fn is_paused(&self, project: &str, service: &str) -> bool {
            *self
                .paused
                .borrow()
                .get(&container(project, service))
                .unwrap()
        }

        fn has_cp_or_compose_calls(&self) -> bool {
            self.calls
                .borrow()
                .iter()
                .any(|call| matches!(call.first().map(String::as_str), Some("cp" | "compose")))
        }
    }

    fn copy_dir_contents(src: &Path, dst: &Path) -> io::Result<()> {
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let src_path = entry.path();
            let dst_path = dst.join(entry.file_name());
            let meta = fs::symlink_metadata(&src_path)?;
            if meta.file_type().is_symlink() {
                let target = fs::read_link(&src_path)?;
                #[cfg(unix)]
                std::os::unix::fs::symlink(target, &dst_path)?;
                #[cfg(not(unix))]
                let _ = target;
            } else if meta.is_dir() {
                fs::create_dir(&dst_path)?;
                copy_dir_contents(&src_path, &dst_path)?;
                #[cfg(unix)]
                fs::set_permissions(&dst_path, meta.permissions())?;
            } else {
                fs::copy(&src_path, &dst_path)?;
                #[cfg(unix)]
                fs::set_permissions(&dst_path, meta.permissions())?;
            }
        }
        #[cfg(unix)]
        {
            let src_meta = fs::metadata(src)?;
            fs::set_permissions(dst, src_meta.permissions())?;
        }
        Ok(())
    }

    impl RecoveryUpdater for Installation {
        fn root(&self) -> &Path {
            &self.root
        }

        fn state(&self) -> &Value {
            &self.state
        }

        fn native_only(&self) -> Option<NativeProfile> {
            None
        }

        fn command(
            &self,
            args: &[&str],
            _timeout_secs: Option<u64>,
        ) -> Result<Vec<u8>, RecoveryError> {
            self.calls
                .borrow_mut()
                .push(args.iter().map(|s| (*s).to_owned()).collect());
            if args.starts_with(&["docker", "info"]) {
                return Ok(self.docker.to_string_lossy().as_bytes().to_vec());
            }
            if args.starts_with(&["docker", "inspect"]) {
                let expression = args[args.len() - 2];
                let name = args[args.len() - 1];
                if expression.contains("com.docker.compose.project") {
                    let owner = if *self.wrong_owner.borrow() {
                        "unexpected-project"
                    } else if name.starts_with(&format!("{BACKEND}-")) {
                        BACKEND
                    } else {
                        WEB
                    };
                    return Ok(owner.as_bytes().to_vec());
                }
                if expression == "{{json .Mounts}}" {
                    let rows = &self.mounts[name];
                    return Ok(serde_json::to_vec(rows).unwrap());
                }
                if expression == "{{.State.Running}}" {
                    let val = self.running.borrow()[name];
                    return Ok(val.to_string().into_bytes());
                }
                if expression == "{{.State.Paused}}" {
                    let val = self.paused.borrow()[name];
                    return Ok(val.to_string().into_bytes());
                }
            }
            if args.starts_with(&["docker", "volume", "inspect"]) {
                let expression = args[args.len() - 2];
                let volume = args[args.len() - 1];
                let (project, vol) = &self.volume_labels[volume];
                let value = if expression.contains(".project") {
                    project.as_bytes()
                } else {
                    vol.as_bytes()
                };
                return Ok(value.to_vec());
            }
            if args.starts_with(&["docker", "pause"]) {
                let name = args[args.len() - 1];
                self.paused.borrow_mut().insert(name.to_owned(), true);
                return Ok(Vec::new());
            }
            if args.starts_with(&["docker", "unpause"]) {
                let name = args[args.len() - 1];
                self.paused.borrow_mut().insert(name.to_owned(), false);
                return Ok(Vec::new());
            }
            if args.first() == Some(&"cp") {
                if *self.fail_copy.borrow() {
                    return Err(RecoveryError::new("recovery_command_failed"));
                }
                let src_arg = args[args.len() - 2];
                let dst_arg = args[args.len() - 1];
                let src_path = Path::new(src_arg.strip_suffix("/.").unwrap_or(src_arg));
                if let Ok(resolved) = src_path.canonicalize()
                    && self
                        .paths
                        .values()
                        .filter_map(|p| p.canonicalize().ok())
                        .any(|p| p == resolved)
                {
                    assert!(!self.is_running(BACKEND, "db"));
                    assert!(!self.is_running(BACKEND, "mailpit"));
                    assert!(self.is_paused(WEB, "web"));
                }
                copy_dir_contents(src_path, Path::new(dst_arg))
                    .map_err(|_| RecoveryError::new("recovery_command_failed"))?;
                return Ok(Vec::new());
            }
            panic!("Unexpected fake command: {args:?}");
        }

        fn compose(&self, kind: &str, args: &[&str]) -> Result<(), RecoveryError> {
            let mut recorded = vec!["compose".to_owned(), kind.to_owned()];
            recorded.extend(args.iter().map(|s| (*s).to_owned()));
            self.calls.borrow_mut().push(recorded);

            let project = if kind == "backend" { BACKEND } else { WEB };
            let up = args.first() == Some(&"up");
            let mut running = self.running.borrow_mut();
            for &name in &args[1..] {
                if !name.starts_with('-') {
                    running.insert(container(project, name), up);
                }
            }
            Ok(())
        }

        fn disk_free_bytes(&self, _path: &Path) -> Result<u64, RecoveryError> {
            Ok(*self.free_bytes.borrow())
        }

        fn rename(&self, source: &Path, destination: &Path) -> io::Result<()> {
            if let Some(fail_src) = self.fail_rename_source.borrow().as_ref()
                && source == fail_src
                && !*self.failed_rename_once.borrow()
            {
                *self.failed_rename_once.borrow_mut() = true;
                return Err(io::Error::other("fictional swap failure"));
            }
            fs::rename(source, destination)
        }
    }

    #[test]
    fn real_copy_and_directory_swap_restore_pg_keys_storage_mailpit_and_preserve_failed_data() {
        let updater = Installation::new();
        let initial: BTreeMap<String, Fingerprint> = updater
            .paths
            .iter()
            .map(|(name, path)| (name.clone(), tree_fingerprint(path).unwrap()))
            .collect();

        let checkpoint = create_checkpoint(&updater).unwrap();
        assert_eq!(checkpoint, updater.last_backup().join("rollback-state"));
        #[cfg(unix)]
        {
            assert_eq!(
                fs::metadata(checkpoint.join("manifest.json"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert_eq!(
                fs::metadata(&checkpoint).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        assert!(updater.is_running(BACKEND, "db"));
        assert!(updater.is_running(BACKEND, "mailpit"));
        assert!(!updater.is_paused(WEB, "web"));

        for path in updater.paths.values() {
            fs::write(path.join("state.bin"), b"failed candidate data").unwrap();
            fs::write(
                path.join("candidate-only.bin"),
                b"preserve this private failure evidence",
            )
            .unwrap();
        }

        let calls = std::cell::RefCell::new(Vec::<&'static str>::new());
        let result = restore_checkpoint(
            &updater,
            &checkpoint,
            false,
            || {
                calls.borrow_mut().push("restart");
                updater.restart_old()
            },
            || {
                assert_eq!(*calls.borrow(), vec!["restart"]);
                for (name, path) in &updater.paths {
                    assert_eq!(tree_fingerprint(path).unwrap(), initial[name]);
                }
                calls.borrow_mut().push("health");
                Ok(true)
            },
        )
        .unwrap();

        assert_eq!(result.status, "restored");
        assert_eq!(*calls.borrow(), vec!["restart", "health"]);
        assert!(updater.root.join("www/maintenance.enabled").exists());
        for name in initial.keys() {
            assert_eq!(
                fs::read(checkpoint.join("failed-state").join(name).join("state.bin")).unwrap(),
                b"failed candidate data"
            );
            assert!(
                checkpoint
                    .join("failed-state")
                    .join(name)
                    .join("candidate-only.bin")
                    .exists()
            );
        }
    }

    #[test]
    fn public_unblock_corrupt_checkpoint_and_consumed_checkpoint_fail_closed() {
        let updater = Installation::new();
        let checkpoint = create_checkpoint(&updater).unwrap();
        updater.calls.borrow_mut().clear();

        let err =
            restore_checkpoint(&updater, &checkpoint, true, || Ok(true), || Ok(true)).unwrap_err();
        assert!(err.reason().contains("forbidden_after_public"));
        assert!(updater.calls.borrow().is_empty());

        fs::write(
            checkpoint.join("copies/storage/state.bin"),
            b"corrupted snapshot",
        )
        .unwrap();
        let err =
            restore_checkpoint(&updater, &checkpoint, false, || Ok(true), || Ok(true)).unwrap_err();
        assert!(err.reason().contains("checkpoint_corrupted"));
        assert!(!updater.has_cp_or_compose_calls());
    }

    #[test]
    fn forward_retry_restores_only_the_checkpoint_that_contains_public_writes() {
        let mut updater = Installation::new();
        let original_backup = updater.last_backup();
        let original_checkpoint = create_checkpoint(&updater).unwrap();

        let gate_path = updater.root.join("www/maintenance.enabled");
        fs::remove_file(&gate_path).unwrap();
        let public_writes: [(&str, &[u8]); 2] = [
            ("postgres", b"fictional invoice entered after release"),
            ("storage", b"fictional PDF bytes uploaded after release"),
        ];
        for (mount, content) in public_writes {
            fs::write(updater.paths[mount].join("external-write.bin"), content).unwrap();
        }
        fs::write(&gate_path, "Closed for forward recovery.").unwrap();

        let err = restore_checkpoint(
            &updater,
            &original_checkpoint,
            true,
            || updater.restart_old(),
            || Ok(true),
        )
        .unwrap_err();
        assert!(err.reason().contains("forbidden_after_public"));

        let retry_backup = original_backup.with_file_name("fictional-forward-retry");
        #[cfg(unix)]
        {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&retry_backup)
                .unwrap();
            fs::set_permissions(&retry_backup, fs::Permissions::from_mode(0o700)).unwrap();
        }
        #[cfg(not(unix))]
        {
            fs::create_dir(&retry_backup).unwrap();
        }
        fs::copy(
            original_backup.join("manifest.json"),
            retry_backup.join("manifest.json"),
        )
        .unwrap();
        #[cfg(unix)]
        fs::set_permissions(
            retry_backup.join("manifest.json"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();

        updater.set_last_backup(&retry_backup);
        let retry_checkpoint = create_checkpoint(&updater).unwrap();
        for (mount, content) in public_writes {
            assert!(
                !original_checkpoint
                    .join("copies")
                    .join(mount)
                    .join("external-write.bin")
                    .exists()
            );
            assert_eq!(
                fs::read(
                    retry_checkpoint
                        .join("copies")
                        .join(mount)
                        .join("external-write.bin")
                )
                .unwrap(),
                content
            );
            fs::write(
                updater.paths[mount].join("external-write.bin"),
                b"failed forward retry",
            )
            .unwrap();
        }

        let verify_retained = || -> Result<bool, RecoveryError> {
            assert!(gate_path.exists());
            for (mount, content) in public_writes {
                assert_eq!(
                    fs::read(updater.paths[mount].join("external-write.bin")).unwrap(),
                    content
                );
            }
            Ok(true)
        };

        let result = restore_checkpoint(
            &updater,
            &retry_checkpoint,
            false,
            || updater.restart_old(),
            verify_retained,
        )
        .unwrap();
        assert_eq!(result.status, "restored");
        verify_retained().unwrap();
    }

    #[test]
    fn snapshot_rejects_wrong_owner_running_writers_stale_backup_and_disk_pressure() {
        for reason in ["owner", "writers", "backup", "disk"] {
            let updater = Installation::new();
            match reason {
                "owner" => *updater.wrong_owner.borrow_mut() = true,
                "writers" => {
                    updater
                        .running
                        .borrow_mut()
                        .insert("luminovia-supabase-auth-1".to_owned(), true);
                }
                "backup" => {
                    let manifest = updater.last_backup().join("manifest.json");
                    fs::write(
                        &manifest,
                        serde_json::to_string(&json!({
                            "status": "complete",
                            "createdAt": "2000-01-01T00:00:00+00:00",
                        }))
                        .unwrap(),
                    )
                    .unwrap();
                    #[cfg(unix)]
                    fs::set_permissions(&manifest, fs::Permissions::from_mode(0o600)).unwrap();
                }
                "disk" => *updater.free_bytes.borrow_mut() = 0,
                _ => unreachable!(),
            }
            assert!(create_checkpoint(&updater).is_err(), "reason={reason}");
            assert!(!updater.has_cp_or_compose_calls());
        }
    }

    #[test]
    fn external_symlink_copy_failure_resume_old_services_without_modifying_live_data() {
        for failure in ["symlink", "copy"] {
            let updater = Installation::new();
            if failure == "symlink" {
                let link_path = updater.paths["postgres"].join("external");
                #[cfg(unix)]
                std::os::unix::fs::symlink("../../outside", &link_path).unwrap();
                #[cfg(windows)]
                {
                    if std::os::windows::fs::symlink_file("../../outside", &link_path).is_err() {
                        continue;
                    }
                }
                #[cfg(all(not(unix), not(windows)))]
                continue;
            } else {
                *updater.fail_copy.borrow_mut() = true;
            }
            let original = fs::read(updater.paths["postgres"].join("state.bin")).unwrap();
            assert!(create_checkpoint(&updater).is_err());
            assert_eq!(
                fs::read(updater.paths["postgres"].join("state.bin")).unwrap(),
                original
            );
            assert!(updater.is_running(BACKEND, "db"));
            assert!(updater.is_running(BACKEND, "mailpit"));
            assert!(!updater.is_paused(WEB, "web"));
            assert!(updater.root.join("www/maintenance.enabled").exists());
        }
    }

    #[test]
    fn private_health_failure_keeps_restored_data_and_failed_data_with_gate_closed() {
        let updater = Installation::new();
        let checkpoint = create_checkpoint(&updater).unwrap();
        let original = fs::read(updater.paths["postgres"].join("state.bin")).unwrap();
        fs::write(
            updater.paths["postgres"].join("state.bin"),
            b"failed engine data",
        )
        .unwrap();

        let err = restore_checkpoint(
            &updater,
            &checkpoint,
            false,
            || updater.restart_old(),
            || Ok(false),
        )
        .unwrap_err();
        assert!(err.reason().contains("private_health_failed"));
        assert_eq!(
            fs::read(updater.paths["postgres"].join("state.bin")).unwrap(),
            original
        );
        assert_eq!(
            fs::read(checkpoint.join("failed-state/postgres/state.bin")).unwrap(),
            b"failed engine data"
        );
        assert!(updater.root.join("www/maintenance.enabled").exists());

        let err = restore_checkpoint(
            &updater,
            &checkpoint,
            false,
            || updater.restart_old(),
            || Ok(true),
        )
        .unwrap_err();
        assert!(err.reason().contains("consumed_runtime_checkpoint"));
    }

    #[test]
    fn failed_midway_directory_swap_undoes_moves_without_losing_either_data_tree() {
        let updater = Installation::new();
        let checkpoint = create_checkpoint(&updater).unwrap();
        for path in updater.paths.values() {
            fs::write(path.join("state.bin"), b"preserve failed candidate").unwrap();
        }
        *updater.fail_rename_source.borrow_mut() =
            Some(checkpoint.join("restore-prepared/storage"));

        let err = restore_checkpoint(
            &updater,
            &checkpoint,
            false,
            || panic!("must not restart partial swap"),
            || panic!("must not verify partial swap"),
        )
        .unwrap_err();
        assert!(err.reason().contains("restore_swap_failed"));

        for (name, path) in &updater.paths {
            assert_eq!(
                fs::read(path.join("state.bin")).unwrap(),
                b"preserve failed candidate"
            );
            let copy_bytes =
                fs::read(checkpoint.join("copies").join(name).join("state.bin")).unwrap();
            assert!(copy_bytes.starts_with(b"fictional preupdate"));
        }
        let manifest: Value =
            serde_json::from_slice(&fs::read(checkpoint.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["status"], "restore_swap_failed");
        assert!(updater.root.join("www/maintenance.enabled").exists());
    }

    #[test]
    fn cli_entry_handles_fingerprint_and_rejects_invalid_arguments() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("sample.txt"), b"hello").unwrap();
        assert!(run(&[OsString::from("--fingerprint"), temp.path().into()]).is_ok());
        assert!(run(&[]).is_err());
        assert!(run(&[OsString::from("--unknown")]).is_err());
    }
}
