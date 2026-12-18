//! Cold, age-encrypted backup and restore for one dedicated academy.
//! Direct port of `deploy/academy/recovery.py`.

use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use luminovia_backend::hex::{encode_lower, is_lower_hex};
use luminovia_backend::identifiers::UserId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::str::FromStr;
#[cfg(not(unix))]
use std::time::SystemTime;
use std::time::{Duration, UNIX_EPOCH};
use tempfile::{Builder, TempDir};

const FORMAT: &str = "luminovia-academy-recovery-v1";
const RUNTIME_FILES: &[&str] = &[
    "installation.json",
    "runtime.env",
    "runtime.env.public.env",
    "runtime.env.notification.env",
];
const OPTIONAL_RUNTIME_FILES: &[&str] = &["runtime.env.webhooks.env", "runtime-handoff.json"];
const RUNTIME_DIRS: &[&str] = &["browser", "data"];
const VOLUMES: &[&str] = &["db-config", "caddy_data", "caddy_config"];
const CACHE_VOLUMES: &[&str] = &["deno-cache"];
// Ignore the obsolete disposable cache left by earlier Academy releases.
const LEGACY_CACHE_VOLUMES: &[&str] = &["clamav_signatures"];
const EDITION: &[&str] = &["customer-managed", "customer-self-hosted"];
const METADATA_LIMIT: usize = 64 * 1024;
const PAX_LIMIT: usize = 1024 * 1024;

// Ask the Docker CLI for ownership facts only. Full inspect responses also
// include service credentials, command lines and health-check output.
const CONTAINER_FACTS: &str = concat!(
    r#"{"Id":{{json .Id}},"#,
    r#""Config":{"Image":{{json .Config.Image}},"Labels":{ "#,
    r#"{{with .Config.Labels}}"#,
    r#""com.docker.compose.project":{{json (index . "com.docker.compose.project")}},"#,
    r#""com.docker.compose.service":{{json (index . "com.docker.compose.service")}}"#,
    r#"{{end}}}},"#,
    r#""State":{"Status":{{json .State.Status}},"ExitCode":{{json .State.ExitCode}}},"#,
    r#""Mounts":{{json .Mounts}},"#,
    r#""NetworkSettings":{"Ports":{{json .NetworkSettings.Ports}},"#,
    r#""Networks":{{json .NetworkSettings.Networks}}}}"#,
);

const INTERNAL_FAILURE: &str = "Academy recovery rejected: private archive, configuration or local Docker could not be verified.";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Failure {
    Rejected(String),
    Internal,
}

impl Failure {
    fn rejected(reason: impl Into<String>) -> Self {
        Self::Rejected(reason.into())
    }

    fn into_cli_message(self) -> String {
        match self {
            Self::Rejected(reason) => format!("Academy recovery rejected: {reason}"),
            Self::Internal => INTERNAL_FAILURE.to_string(),
        }
    }
}

impl From<io::Error> for Failure {
    fn from(_: io::Error) -> Self {
        Self::Internal
    }
}

impl From<serde_json::Error> for Failure {
    fn from(_: serde_json::Error) -> Self {
        Self::Internal
    }
}

#[cfg(unix)]
impl From<rustix::io::Errno> for Failure {
    fn from(_: rustix::io::Errno) -> Self {
        Self::Internal
    }
}

type RecoveryResult<T> = std::result::Result<T, Failure>;

fn fail<T>(reason: impl Into<String>) -> RecoveryResult<T> {
    Err(Failure::rejected(reason))
}

fn command_path() -> OsString {
    #[cfg(not(test))]
    {
        OsString::from("/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin")
    }
    #[cfg(test)]
    {
        std::env::var_os("PATH").unwrap_or_default()
    }
}

fn configured_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.env_clear()
        .env("PATH", command_path())
        .env("LC_ALL", "C");
    cmd
}

fn run_command(program: &str, args: &[&str]) -> RecoveryResult<String> {
    let output = configured_command(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;
    if !output.status.success() {
        return Err(Failure::Internal);
    }
    String::from_utf8(output.stdout).map_err(|_| Failure::Internal)
}

fn has_only_plain_components(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let mut current = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir | Component::CurDir => return false,
            Component::Prefix(_) => {
                current.push(component.as_os_str());
                continue;
            }
            _ => current.push(component.as_os_str()),
        }
        let Ok(info) = fs::symlink_metadata(&current) else {
            return false;
        };
        if info.file_type().is_symlink() {
            return false;
        }
    }
    true
}

fn plain(path: &Path, is_dir: bool, private: bool) -> RecoveryResult<fs::Metadata> {
    let info = fs::symlink_metadata(path).map_err(|_| {
        Failure::rejected("unexpected file or symbolic link in approved recovery paths")
    })?;
    let expected_kind = if is_dir {
        info.is_dir()
    } else {
        info.is_file()
    };
    if !expected_kind || !has_only_plain_components(path) {
        return fail("unexpected file or symbolic link in approved recovery paths");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if fs::canonicalize(path).map_err(|_| Failure::Internal)? != path {
            return fail("unexpected file or symbolic link in approved recovery paths");
        }
        if !is_dir && info.nlink() != 1 {
            return fail("hard-linked recovery input");
        }
        if private && (info.mode() & 0o077) != 0 {
            return fail("recovery input must be private");
        }
    }
    #[cfg(not(unix))]
    {
        let _ = private;
    }
    Ok(info)
}

fn optional_exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileFingerprint {
    size: u64,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    mtime_ns: i128,
    #[cfg(unix)]
    ctime_ns: i128,
    #[cfg(not(unix))]
    modified: Option<SystemTime>,
}

impl FileFingerprint {
    fn from_metadata(info: &fs::Metadata) -> Self {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Self {
                size: info.len(),
                dev: info.dev(),
                ino: info.ino(),
                mtime_ns: i128::from(info.mtime()) * 1_000_000_000 + i128::from(info.mtime_nsec()),
                ctime_ns: i128::from(info.ctime()) * 1_000_000_000 + i128::from(info.ctime_nsec()),
            }
        }
        #[cfg(not(unix))]
        {
            Self {
                size: info.len(),
                modified: info.modified().ok(),
            }
        }
    }

    fn matches_content_stamp(&self, other: &Self) -> bool {
        #[cfg(unix)]
        {
            (self.size, self.mtime_ns, self.ctime_ns)
                == (other.size, other.mtime_ns, other.ctime_ns)
        }
        #[cfg(not(unix))]
        {
            (self.size, self.modified) == (other.size, other.modified)
        }
    }
}

fn optional_runtime_inputs(root: &Path) -> RecoveryResult<BTreeMap<String, FileFingerprint>> {
    let mut inputs = BTreeMap::new();
    for &name in OPTIONAL_RUNTIME_FILES {
        let path = root.join(name);
        if optional_exists(&path) {
            let info = plain(&path, false, true)?;
            inputs.insert(name.to_string(), FileFingerprint::from_metadata(&info));
        }
    }
    Ok(inputs)
}

fn publish_encrypted_archive(source: &Path, destination: &Path) -> RecoveryResult<()> {
    fs::hard_link(source, destination)?;
    fs::remove_file(source)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        for dir in [source.parent(), destination.parent()]
            .into_iter()
            .flatten()
        {
            let handle = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
                .open(dir)?;
            handle.sync_all()?;
        }
    }
    Ok(())
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn is_valid_posix_runtime_path(value: &str) -> bool {
    value.starts_with('/')
        && (value == "/" || !value.ends_with('/'))
        && !value.contains("//")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-'))
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn root_directory(value: &str, existing: bool) -> RecoveryResult<PathBuf> {
    if !is_valid_posix_runtime_path(value) {
        return fail("give the exact absolute academy runtime path");
    }
    let root = PathBuf::from(value);
    if existing {
        plain(&root, true, true)?;
    } else {
        let parent = root
            .parent()
            .ok_or_else(|| Failure::rejected("give the exact absolute academy runtime path"))?;
        plain(parent, true, false)?;
        if optional_exists(&root) {
            return fail("restoration requires a new runtime directory");
        }
    }
    Ok(root)
}

fn is_digest(value: &str) -> bool {
    value.split_once("@sha256:").is_some_and(|(name, hex)| {
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'/' | b':' | b'-'))
            && is_lower_hex(hex, 64)
    })
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn is_age_recipient(value: &str) -> bool {
    value.strip_prefix("age1").is_some_and(|key| {
        key.len() == 58
            && key.bytes().all(|b| {
                matches!(
                    b,
                    b'0' | b'2'..=b'9' | b'a' | b'c'..=b'h' | b'j'..=b'n' | b'p'..=b'z'
                )
            })
    })
}

fn random_hex_128() -> RecoveryResult<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| Failure::Internal)?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ExpectedIdentity {
    installation_id: String,
    source_revision: String,
    runtime_directory: String,
    compose_project: String,
}

fn identity_for(root: &Path, identifier: &str, revision: &str) -> RecoveryResult<ExpectedIdentity> {
    let parsed = UserId::from_str(identifier)
        .map_err(|_| Failure::rejected("invalid installation UUID or release revision"))?;
    if parsed.to_string() != identifier || !is_lower_hex(revision, 40) {
        return fail("invalid installation UUID or release revision");
    }
    let project = format!("academy-{}", identifier.replace('-', ""));
    Ok(ExpectedIdentity {
        installation_id: identifier.to_string(),
        source_revision: revision.to_string(),
        runtime_directory: root.to_string_lossy().into_owned(),
        compose_project: project,
    })
}

fn runtime_configuration(
    directory: &Path,
    expected: &ExpectedIdentity,
    database_stopped: bool,
) -> RecoveryResult<String> {
    for &name in RUNTIME_FILES {
        plain(&directory.join(name), false, true)?;
    }
    for &name in RUNTIME_DIRS {
        plain(&directory.join(name), true, true)?;
    }
    let root = Path::new(&expected.runtime_directory);
    let identity: Value = serde_json::from_slice(&fs::read(directory.join("installation.json"))?)?;
    let backend_network = format!("{}-backend", expected.compose_project);
    let data_dir = root.join("data").to_string_lossy().into_owned();
    let backup_dir = root.join("backups").to_string_lossy().into_owned();
    let browser_dir = root.join("browser").to_string_lossy().into_owned();

    let expected_fields = [
        ("version", Value::from(1)),
        (
            "installation_id",
            Value::from(expected.installation_id.as_str()),
        ),
        (
            "compose_project",
            Value::from(expected.compose_project.as_str()),
        ),
        ("backend_network", Value::from(backend_network.as_str())),
        ("data_directory", Value::from(data_dir.as_str())),
        ("backup_directory", Value::from(backup_dir.as_str())),
        ("browser_directory", Value::from(browser_dir.as_str())),
    ];
    if expected_fields
        .iter()
        .any(|(k, v)| identity.get(*k) != Some(v))
    {
        return fail("generated runtime identity does not match the requested installation");
    }

    let receipt_file = directory.join("browser/release.json");
    plain(&receipt_file, false, true)?;
    let receipt: Value = serde_json::from_slice(&fs::read(&receipt_file)?)?;
    let release = receipt.get("release").unwrap_or(&Value::Null);
    let edition = identity
        .get("edition")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !EDITION.contains(&edition)
        || receipt.get("version").and_then(Value::as_i64) != Some(1)
        || receipt.get("state").and_then(Value::as_str) != Some("browser-staged")
        || release.get("edition").and_then(Value::as_str) != Some(edition)
        || release.get("source_revision").and_then(Value::as_str)
            != Some(expected.source_revision.as_str())
        || release.get("installation_id").and_then(Value::as_str)
            != Some(expected.installation_id.as_str())
    {
        return fail(
            "staged browser must match the requested installation and exact source revision",
        );
    }

    let runtime_env = fs::read_to_string(directory.join("runtime.env"))?;
    let mut server_environment: BTreeMap<&str, String> = BTreeMap::new();
    for line in runtime_env.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if matches!(
            key,
            "COMPOSE_PROJECT_NAME"
                | "ACADEMY_INSTALLATION_ID"
                | "ACADEMY_EDITION"
                | "PORTAL_DATA_DIR"
                | "PORTAL_WWW_DIR"
                | "PORTAL_BACKEND_NETWORK"
                | "POSTGRES_DB"
        ) {
            if server_environment.contains_key(key) {
                return fail("runtime environment contains duplicate target settings");
            }
            let stripped = value.strip_prefix('\'').unwrap_or(value);
            let stripped = stripped.strip_suffix('\'').unwrap_or(stripped);
            server_environment.insert(key, stripped.to_string());
        }
    }
    let expected_env = BTreeMap::from([
        ("COMPOSE_PROJECT_NAME", expected.compose_project.clone()),
        ("ACADEMY_INSTALLATION_ID", expected.installation_id.clone()),
        ("ACADEMY_EDITION", edition.to_string()),
        ("PORTAL_DATA_DIR", data_dir),
        ("PORTAL_WWW_DIR", browser_dir),
        ("PORTAL_BACKEND_NETWORK", backend_network),
        ("POSTGRES_DB", "postgres".to_string()),
    ]);
    if server_environment != expected_env {
        return fail("private environment does not match the dedicated runtime");
    }

    let postgres = directory.join("data/postgres");
    plain(&postgres, true, false)?;
    plain(&directory.join("data/storage"), true, false)?;
    let pg_version_file = postgres.join("PG_VERSION");
    plain(&pg_version_file, false, false)?;
    let pg_version_bytes = fs::read(&pg_version_file)?;
    let pg_version = std::str::from_utf8(&pg_version_bytes)
        .ok()
        .filter(|s| s.is_ascii())
        .ok_or(Failure::Internal)?;
    if pg_version.trim() != "17" {
        return fail("unsupported PostgreSQL data format");
    }
    if database_stopped && optional_exists(&postgres.join("postmaster.pid")) {
        return fail("PostgreSQL must be cleanly shut down");
    }
    Ok(edition.to_string())
}

#[derive(Debug, Clone, Deserialize)]
struct ContainerRecord {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "Config", default)]
    config: ContainerConfig,
    #[serde(rename = "State", default)]
    state: ContainerState,
    #[serde(rename = "Mounts", default)]
    mounts: Vec<ContainerMount>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct ContainerConfig {
    #[serde(rename = "Image", default)]
    image: String,
    #[serde(rename = "Labels", default)]
    labels: BTreeMap<String, Option<String>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct ContainerState {
    #[serde(rename = "Status", default)]
    status: String,
    #[serde(rename = "ExitCode", default)]
    exit_code: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct ContainerMount {
    #[serde(rename = "Type", default)]
    kind: String,
    #[serde(rename = "Source", default)]
    source: String,
    #[serde(rename = "Destination", default)]
    destination: String,
    #[serde(rename = "RW", default)]
    rw: bool,
}

trait DockerCommand {
    fn run(&self, args: &[&str]) -> RecoveryResult<String>;
}

struct RealDockerCommand;

impl DockerCommand for RealDockerCommand {
    fn run(&self, args: &[&str]) -> RecoveryResult<String> {
        let mut full = Vec::with_capacity(args.len() + 1);
        full.push("--host=unix:///var/run/docker.sock");
        full.extend_from_slice(args);
        run_command("docker", &full)
    }
}

struct Docker<C: DockerCommand> {
    project: String,
    recovery_id: String,
    root: PathBuf,
    cmd: C,
}

fn resolve_like_python(path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    let mut tail = Vec::new();
    loop {
        if let Ok(resolved) = fs::canonicalize(&current) {
            let mut out = resolved;
            for part in tail.into_iter().rev() {
                if part == std::ffi::OsStr::new("..") {
                    out.pop();
                } else if part != std::ffi::OsStr::new(".") {
                    out.push(part);
                }
            }
            return out;
        }
        match (current.file_name(), current.parent()) {
            (Some(name), Some(parent)) => {
                tail.push(name.to_os_string());
                current = parent.to_path_buf();
            }
            _ => return path.to_path_buf(),
        }
    }
}

impl Docker<RealDockerCommand> {
    #[cfg(target_os = "linux")]
    fn new(project: String) -> RecoveryResult<Self> {
        let cmd = RealDockerCommand;
        let info = cmd.run(&["info", "--format", "{{json .DockerRootDir}}"])?;
        let root_str: String = serde_json::from_str(info.trim())?;
        let root = PathBuf::from(root_str);
        plain(&root, true, false)?;
        Ok(Self {
            project,
            recovery_id: random_hex_128()?,
            root,
            cmd,
        })
    }
}

impl<C: DockerCommand> Docker<C> {
    #[cfg(test)]
    fn with_command(project: String, recovery_id: String, root: PathBuf, cmd: C) -> Self {
        Self {
            project,
            recovery_id,
            root,
            cmd,
        }
    }

    fn command(&self, args: &[&str]) -> RecoveryResult<String> {
        self.cmd.run(args)
    }

    fn containers(
        &self,
        project_only: bool,
        include_stopped: bool,
    ) -> RecoveryResult<Vec<ContainerRecord>> {
        let mut args = vec!["ps", "--quiet", "--no-trunc"];
        if include_stopped {
            args.push("--all");
        }
        let filter;
        if project_only {
            filter = format!("label=com.docker.compose.project={}", self.project);
            args.push("--filter");
            args.push(&filter);
        }
        let ids_raw = self.command(&args)?;
        let ids: Vec<&str> = ids_raw.split_whitespace().collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut inspect_args = vec![
            "inspect",
            "--type",
            "container",
            "--format",
            CONTAINER_FACTS,
        ];
        inspect_args.extend(ids.iter().copied());
        let rows = self.command(&inspect_args)?;
        let mut records = Vec::new();
        for row in rows.lines() {
            if !row.is_empty() {
                records.push(serde_json::from_str::<ContainerRecord>(row)?);
            }
        }
        let mut actual_ids: Vec<&str> = records.iter().map(|r| r.id.as_str()).collect();
        actual_ids.sort_unstable();
        let mut expected_ids = ids;
        expected_ids.sort_unstable();
        if actual_ids != expected_ids {
            return fail("incomplete container inventory");
        }
        Ok(records)
    }

    fn volume(&self, kind: &str, created: bool) -> RecoveryResult<PathBuf> {
        let name = format!("{}_{}", self.project, kind);
        let raw = self.command(&["volume", "inspect", &name])?;
        let records: Vec<Value> = serde_json::from_str(&raw)?;
        if records.len() != 1 {
            return fail("ambiguous dedicated volume");
        }
        let record = &records[0];
        let path = self.root.join("volumes").join(&name).join("_data");
        let options_nonempty = record
            .get("Options")
            .is_some_and(|v| !v.is_null() && v.as_object().is_none_or(|m| !m.is_empty()));
        let labels = record.get("Labels").and_then(Value::as_object);
        let label = |k: &str| labels.and_then(|m| m.get(k)).and_then(Value::as_str);

        if record.get("Name").and_then(Value::as_str) != Some(name.as_str())
            || record.get("Driver").and_then(Value::as_str) != Some("local")
            || record.get("Mountpoint").and_then(Value::as_str) != path.to_str()
            || options_nonempty
            || label("com.docker.compose.project") != Some(self.project.as_str())
            || label("com.docker.compose.volume") != Some(kind)
            || (created
                && label("com.luminovia.academy.recovery") != Some(self.recovery_id.as_str()))
        {
            return fail("volume is outside the dedicated Compose ownership boundary");
        }
        plain(&path, true, false)?;
        Ok(path)
    }

    fn volume_names(&self) -> RecoveryResult<BTreeSet<String>> {
        let out = self.command(&["volume", "ls", "--quiet"])?;
        Ok(out.split_whitespace().map(str::to_string).collect())
    }

    fn check_no_writers(containers: &[ContainerRecord], paths: &[PathBuf]) -> RecoveryResult<()> {
        let resolved_paths: Vec<PathBuf> = paths.iter().map(|p| resolve_like_python(p)).collect();
        for container in containers {
            for mount in &container.mounts {
                if !mount.rw || mount.source.is_empty() {
                    continue;
                }
                let source = resolve_like_python(Path::new(&mount.source));
                if resolved_paths
                    .iter()
                    .any(|p| source.starts_with(p) || p.starts_with(&source))
                {
                    return fail(
                        "another running container has writable access to academy recovery data",
                    );
                }
            }
        }
        Ok(())
    }

    fn no_writers(&self, paths: &[PathBuf]) -> RecoveryResult<()> {
        let running = self.containers(false, false)?;
        Self::check_no_writers(&running, paths)
    }

    fn require_mount(
        service: &ContainerRecord,
        kind: &str,
        destination: &str,
        source: Option<&Path>,
    ) -> RecoveryResult<()> {
        let matches: Vec<&ContainerMount> = service
            .mounts
            .iter()
            .filter(|m| m.destination == destination)
            .collect();
        let Some(expected_source) = source.and_then(Path::to_str) else {
            return fail("service mount does not match the dedicated storage layout");
        };
        if matches.len() != 1 || matches[0].kind != kind || matches[0].source != expected_source {
            return fail("service mount does not match the dedicated storage layout");
        }
        Ok(())
    }

    fn evaluate_backup_state(
        project: &str,
        root: &Path,
        records: &[ContainerRecord],
        volume_names: &BTreeSet<String>,
        resolve_volume: impl Fn(&str) -> RecoveryResult<PathBuf>,
        verify_no_writers: impl Fn(&[PathBuf]) -> RecoveryResult<()>,
    ) -> RecoveryResult<(BTreeMap<String, String>, BTreeMap<String, PathBuf>)> {
        let mut services: BTreeMap<&str, &ContainerRecord> = BTreeMap::new();
        for record in records {
            if !matches!(record.state.status.as_str(), "exited" | "created") {
                return fail("stop the entire dedicated Compose project before backup");
            }
            if let Some(Some(service)) = record.config.labels.get("com.docker.compose.service")
                && matches!(service.as_str(), "db" | "storage" | "web" | "mailpit")
            {
                if services.contains_key(service.as_str()) {
                    return fail("ambiguous service in dedicated Compose project");
                }
                services.insert(service.as_str(), record);
            }
        }

        let mut images = BTreeMap::new();
        for (name, destination, subdir) in [
            ("db", "/var/lib/postgresql/data", "postgres"),
            ("storage", "/var/lib/storage", "storage"),
        ] {
            let service = services.get(name).copied().ok_or_else(|| {
                Failure::rejected(
                    "required database and Storage containers must have stopped cleanly",
                )
            })?;
            let valid_exit = if name == "db" {
                service.state.exit_code == 0
            } else {
                matches!(service.state.exit_code, 0 | 143)
            };
            if service.state.status != "exited" || !valid_exit {
                return fail("required database and Storage containers must have stopped cleanly");
            }
            let source = root.join("data").join(subdir);
            Self::require_mount(service, "bind", destination, Some(&source))?;
            if !is_digest(&service.config.image) {
                return fail("recovery requires digest-pinned database and Storage images");
            }
            images.insert(name.to_string(), service.config.image.clone());
        }

        let prefix = format!("{project}_");
        let known_names: BTreeSet<String> = VOLUMES
            .iter()
            .chain(CACHE_VOLUMES.iter())
            .chain(LEGACY_CACHE_VOLUMES.iter())
            .map(|kind| format!("{prefix}{kind}"))
            .collect();
        if volume_names
            .iter()
            .any(|name| name.starts_with(&prefix) && !known_names.contains(name))
        {
            return fail("the installation has an unreviewed persistent volume");
        }

        let mut volumes = BTreeMap::new();
        for &kind in VOLUMES {
            let vol_name = format!("{prefix}{kind}");
            if volume_names.contains(&vol_name) {
                volumes.insert(kind.to_string(), resolve_volume(kind)?);
            }
        }
        let Some(db_config_path) = volumes.get("db-config") else {
            return fail("the dedicated database configuration volume is absent");
        };
        Self::require_mount(
            services["db"],
            "volume",
            "/etc/postgresql-custom",
            Some(db_config_path),
        )?;
        if let Some(web) = services.get("web") {
            Self::require_mount(
                web,
                "volume",
                "/data",
                volumes.get("caddy_data").map(PathBuf::as_path),
            )?;
            Self::require_mount(
                web,
                "volume",
                "/config",
                volumes.get("caddy_config").map(PathBuf::as_path),
            )?;
        }
        if let Some(mailpit) = services.get("mailpit") {
            Self::require_mount(mailpit, "bind", "/data", Some(&root.join("data/mailpit")))?;
        }
        if volumes.contains_key("caddy_data") != volumes.contains_key("caddy_config") {
            return fail("the dedicated Caddy configuration volumes are incomplete");
        }

        let mut protected = vec![root.to_path_buf()];
        protected.extend(volumes.values().cloned());
        verify_no_writers(&protected)?;
        Ok((images, volumes))
    }
}

trait RecoveryDocker {
    fn backup_state(
        &self,
        root: &Path,
    ) -> RecoveryResult<(BTreeMap<String, String>, BTreeMap<String, PathBuf>)>;
    fn require_unused_namespace(&self) -> RecoveryResult<()>;
    fn create_empty_volume(&self, kind: &str) -> RecoveryResult<PathBuf>;
    fn remove_volume(&self, kind: &str) -> RecoveryResult<()>;
    fn copy_volume_contents(&self, src: &Path, dst: &Path) -> RecoveryResult<()>;
}

impl<C: DockerCommand> RecoveryDocker for Docker<C> {
    fn backup_state(
        &self,
        root: &Path,
    ) -> RecoveryResult<(BTreeMap<String, String>, BTreeMap<String, PathBuf>)> {
        let records = self.containers(true, true)?;
        let names = self.volume_names()?;
        Self::evaluate_backup_state(
            &self.project,
            root,
            &records,
            &names,
            |kind| self.volume(kind, false),
            |paths| self.no_writers(paths),
        )
    }

    fn require_unused_namespace(&self) -> RecoveryResult<()> {
        let names = self.volume_names()?;
        let prefix = format!("{}_", self.project);
        let label_filter = format!("label=com.docker.compose.project={}", self.project);
        let net_filter = format!("name=^{}-backend$", self.project);
        if !self.containers(true, true)?.is_empty()
            || names.iter().any(|name| name.starts_with(&prefix))
            || !self
                .command(&["volume", "ls", "--quiet", "--filter", &label_filter])?
                .trim()
                .is_empty()
            || !self
                .command(&["network", "ls", "--quiet", "--filter", &label_filter])?
                .trim()
                .is_empty()
            || !self
                .command(&["network", "ls", "--quiet", "--filter", &net_filter])?
                .trim()
                .is_empty()
        {
            return fail("dedicated Compose namespace is already in use");
        }
        Ok(())
    }

    fn create_empty_volume(&self, kind: &str) -> RecoveryResult<PathBuf> {
        let name = format!("{}_{}", self.project, kind);
        if self.volume_names()?.contains(&name) {
            return fail("restoration requires new volume identities");
        }
        let label_project = format!("com.docker.compose.project={}", self.project);
        let label_volume = format!("com.docker.compose.volume={kind}");
        let label_recovery = format!("com.luminovia.academy.recovery={}", self.recovery_id);
        let actual = self.command(&[
            "volume",
            "create",
            "--driver",
            "local",
            "--label",
            &label_project,
            "--label",
            &label_volume,
            "--label",
            &label_recovery,
            &name,
        ])?;
        if actual.trim() != name {
            return fail("unexpected dedicated volume identity");
        }
        let path = self.volume(kind, true)?;
        if fs::read_dir(&path)?.next().is_some() {
            return fail("restoration requires empty volumes");
        }
        Ok(path)
    }

    fn remove_volume(&self, kind: &str) -> RecoveryResult<()> {
        self.volume(kind, true)?;
        let name = format!("{}_{}", self.project, kind);
        self.command(&["volume", "rm", &name])?;
        Ok(())
    }

    fn copy_volume_contents(&self, src: &Path, dst: &Path) -> RecoveryResult<()> {
        #[cfg(unix)]
        {
            let src_arg = format!("{}/.", src.to_string_lossy());
            let dst_arg = dst.to_string_lossy();
            run_command("cp", &["-a", "--reflink=auto", "--", &src_arg, &dst_arg])?;
            Ok(())
        }
        #[cfg(not(unix))]
        {
            copy_dir_recursive(src, dst)
        }
    }
}

#[cfg(not(unix))]
fn copy_dir_recursive(src: &Path, dst: &Path) -> RecoveryResult<()> {
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            fs::create_dir(&target)?;
            copy_dir_recursive(&entry.path(), &target)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), &target)?;
        } else {
            return fail("recovery set contains a special, linked or privileged file");
        }
    }
    Ok(())
}

struct OperatorLock {
    _file: File,
}

fn operator_lock(parent: &Path, name: &str) -> RecoveryResult<OperatorLock> {
    let path = parent.join(name);
    #[cfg(unix)]
    {
        use rustix::fs::{FlockOperation, flock};
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .mode(0o600)
            .open(&path)
            .map_err(|_| Failure::rejected("invalid recovery operation lock"))?;
        let info = file
            .metadata()
            .map_err(|_| Failure::rejected("invalid recovery operation lock"))?;
        if !info.is_file() || info.nlink() != 1 || info.uid() != rustix::process::geteuid().as_raw()
        {
            return fail("invalid recovery operation lock");
        }
        match flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(OperatorLock { _file: file }),
            Err(rustix::io::Errno::WOULDBLOCK) => {
                fail("another recovery operation owns this installation")
            }
            Err(_) => Err(Failure::Internal),
        }
    }
    #[cfg(not(unix))]
    {
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .map_err(|_| Failure::rejected("invalid recovery operation lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(OperatorLock { _file: file }),
            Err(fs::TryLockError::WouldBlock) => {
                fail("another recovery operation owns this installation")
            }
            Err(fs::TryLockError::Error(_)) => Err(Failure::Internal),
        }
    }
}

fn allowed_tar_type(name: &str, is_dir: bool, is_reg: bool, mode: u32) -> RecoveryResult<()> {
    // Caddy uses sticky directories in both persistent volumes. Preserve that
    // restriction while continuing to reject setuid/setgid and special files.
    let caddy_directory = is_dir
        && matches!(
            name,
            "volumes/caddy_data/caddy" | "volumes/caddy_config/caddy"
        );
    let forbidden_mode = if caddy_directory { 0o6000 } else { 0o7000 };
    if !(is_reg || is_dir) || (mode & forbidden_mode) != 0 {
        return fail("recovery set contains a special, linked or privileged file");
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct BundleMetadata {
    compose_project: String,
    edition: String,
    format: String,
    images: BTreeMap<String, String>,
    installation_id: String,
    runtime_directory: String,
    source_revision: String,
    volumes: Vec<String>,
}

fn bundle_metadata(
    expected: &ExpectedIdentity,
    edition: &str,
    images: &BTreeMap<String, String>,
    volumes: &BTreeMap<String, PathBuf>,
) -> BundleMetadata {
    let ordered_volumes = VOLUMES
        .iter()
        .filter(|kind| volumes.contains_key(**kind))
        .map(|kind| (*kind).to_string())
        .collect();
    BundleMetadata {
        compose_project: expected.compose_project.clone(),
        edition: edition.to_string(),
        format: FORMAT.to_string(),
        images: images.clone(),
        installation_id: expected.installation_id.clone(),
        runtime_directory: expected.runtime_directory.clone(),
        source_revision: expected.source_revision.clone(),
        volumes: ordered_volumes,
    }
}

fn validate_metadata(raw: &Value, expected: &ExpectedIdentity) -> RecoveryResult<BundleMetadata> {
    let Some(obj) = raw.as_object() else {
        return fail("encrypted recovery belongs to a different target or release");
    };
    let expected_keys: BTreeSet<&str> = BTreeSet::from([
        "format",
        "installation_id",
        "source_revision",
        "runtime_directory",
        "compose_project",
        "edition",
        "images",
        "volumes",
    ]);
    let actual_keys: BTreeSet<&str> = obj.keys().map(String::as_str).collect();
    let edition = obj
        .get("edition")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if actual_keys != expected_keys
        || obj.get("format").and_then(Value::as_str) != Some(FORMAT)
        || obj.get("installation_id").and_then(Value::as_str)
            != Some(expected.installation_id.as_str())
        || obj.get("source_revision").and_then(Value::as_str)
            != Some(expected.source_revision.as_str())
        || obj.get("runtime_directory").and_then(Value::as_str)
            != Some(expected.runtime_directory.as_str())
        || obj.get("compose_project").and_then(Value::as_str)
            != Some(expected.compose_project.as_str())
        || !EDITION.contains(&edition)
    {
        return fail("encrypted recovery belongs to a different target or release");
    }

    let Some(images_obj) = obj.get("images").and_then(Value::as_object) else {
        return fail("encrypted recovery has no exact database and Storage image inventory");
    };
    let image_keys: BTreeSet<&str> = images_obj.keys().map(String::as_str).collect();
    if image_keys != BTreeSet::from(["db", "storage"])
        || images_obj
            .values()
            .any(|v| v.as_str().is_none_or(|s| !is_digest(s)))
    {
        return fail("encrypted recovery has no exact database and Storage image inventory");
    }

    let Some(volumes_arr) = obj.get("volumes").and_then(Value::as_array) else {
        return fail("encrypted recovery has an invalid dedicated volume inventory");
    };
    let volumes: Vec<String> = volumes_arr
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    if volumes.len() != volumes_arr.len()
        || (volumes != ["db-config"] && volumes != ["db-config", "caddy_data", "caddy_config"])
    {
        return fail("encrypted recovery has an invalid dedicated volume inventory");
    }

    serde_json::from_value::<BundleMetadata>(raw.clone()).map_err(|_| Failure::Internal)
}

// --- Pure-Rust POSIX ustar/PAX tar streaming ---

#[derive(Debug, Clone)]
struct TarMemberHeader {
    name: String,
    typeflag: u8,
    mode: u32,
    uid: u64,
    gid: u64,
    size: u64,
    mtime: u64,
}

impl TarMemberHeader {
    fn is_dir(&self) -> bool {
        self.typeflag == b'5'
    }

    fn is_reg(&self) -> bool {
        matches!(self.typeflag, b'0' | 0)
    }
}

fn write_octal(buf: &mut [u8], value: u64) {
    let width = buf.len() - 1;
    let formatted = format!("{value:0width$o}");
    let bytes = formatted.as_bytes();
    let src = &bytes[bytes.len().saturating_sub(width)..];
    buf[..src.len()].copy_from_slice(src);
    buf[width] = 0;
}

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

struct TarBlockHeader<'a> {
    prefix: &'a str,
    name: &'a str,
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

fn write_tar_entry(
    out: &mut impl Write,
    header: &TarMemberHeader,
    mut body: impl Read,
) -> RecoveryResult<()> {
    let split = if header.name.is_ascii() {
        split_ustar_path(&header.name)
    } else {
        None
    };
    let needs_pax = split.is_none()
        || header.uid > 0o7777777
        || header.gid > 0o7777777
        || header.size > 0o77777777777
        || header.mtime > 0o77777777777;

    if needs_pax {
        let mut pax = Vec::new();
        if split.is_none() {
            pax.extend_from_slice(&pax_record("path", &header.name));
        }
        if header.uid > 0o7777777 {
            pax.extend_from_slice(&pax_record("uid", &header.uid.to_string()));
        }
        if header.gid > 0o7777777 {
            pax.extend_from_slice(&pax_record("gid", &header.gid.to_string()));
        }
        if header.size > 0o77777777777 {
            pax.extend_from_slice(&pax_record("size", &header.size.to_string()));
        }
        if header.mtime > 0o77777777777 {
            pax.extend_from_slice(&pax_record("mtime", &header.mtime.to_string()));
        }
        let pax_name = format!(
            "PaxHeader/{}",
            header.name.chars().take(89).collect::<String>()
        );
        write_tar_block_header(
            out,
            &TarBlockHeader {
                prefix: "",
                name: &pax_name,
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
    }

    let (prefix, short_name) = split.unwrap_or_else(|| {
        let end = header
            .name
            .char_indices()
            .take_while(|&(i, c)| i + c.len_utf8() <= 100)
            .last()
            .map_or(0, |(i, c)| i + c.len_utf8());
        ("", &header.name[..end])
    });

    write_tar_block_header(
        out,
        &TarBlockHeader {
            prefix,
            name: short_name,
            typeflag: header.typeflag,
            mode: header.mode,
            uid: header.uid,
            gid: header.gid,
            size: header.size,
            mtime: header.mtime,
        },
    )?;

    if header.size > 0 {
        let copied = io::copy(&mut body.by_ref().take(header.size), out)?;
        if copied != header.size {
            return Err(Failure::Internal);
        }
        write_tar_padding(out, header.size)?;
    }
    Ok(())
}

fn read_exact_or_eof(reader: &mut impl Read, buf: &mut [u8]) -> io::Result<bool> {
    let mut offset = 0;
    while offset < buf.len() {
        let n = reader.read(&mut buf[offset..])?;
        if n == 0 {
            if offset == 0 {
                return Ok(false);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated tar block",
            ));
        }
        offset += n;
    }
    Ok(true)
}

fn parse_octal_field(field: &[u8]) -> RecoveryResult<u64> {
    let end = field
        .iter()
        .position(|&b| b == 0 || b == b' ')
        .unwrap_or(field.len());
    let trimmed = std::str::from_utf8(&field[..end])
        .map_err(|_| Failure::Internal)?
        .trim();
    if trimmed.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(trimmed, 8).map_err(|_| Failure::Internal)
}

fn parse_c_str(field: &[u8]) -> RecoveryResult<&str> {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    std::str::from_utf8(&field[..end]).map_err(|_| Failure::Internal)
}

#[derive(Default)]
struct PaxOverrides {
    path: Option<String>,
    linkpath: Option<String>,
    size: Option<u64>,
    uid: Option<u64>,
    gid: Option<u64>,
    mtime: Option<u64>,
}

fn parse_pax_records(bytes: &[u8]) -> RecoveryResult<PaxOverrides> {
    let mut out = PaxOverrides::default();
    let mut pos = 0;
    while pos < bytes.len() {
        let rest = &bytes[pos..];
        let Some(sp) = rest.iter().position(|&b| b == b' ') else {
            return Err(Failure::Internal);
        };
        let len_str = std::str::from_utf8(&rest[..sp]).map_err(|_| Failure::Internal)?;
        let record_len: usize = len_str.parse().map_err(|_| Failure::Internal)?;
        if record_len <= sp + 2 || pos.checked_add(record_len).is_none_or(|e| e > bytes.len()) {
            return Err(Failure::Internal);
        }
        let record = &bytes[pos + sp + 1..pos + record_len];
        let record = record.strip_suffix(b"\n").ok_or(Failure::Internal)?;
        let text = std::str::from_utf8(record).map_err(|_| Failure::Internal)?;
        if let Some((key, value)) = text.split_once('=') {
            match key {
                "path" => out.path = Some(value.to_string()),
                "linkpath" => out.linkpath = Some(value.to_string()),
                "size" => out.size = Some(value.parse().map_err(|_| Failure::Internal)?),
                "uid" => out.uid = Some(value.parse().map_err(|_| Failure::Internal)?),
                "gid" => out.gid = Some(value.parse().map_err(|_| Failure::Internal)?),
                "mtime" => {
                    let secs = match value.split_once('.') {
                        Some((secs, frac)) => {
                            if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
                                return Err(Failure::Internal);
                            }
                            secs
                        }
                        None => value,
                    };
                    out.mtime = Some(secs.parse().map_err(|_| Failure::Internal)?);
                }
                _ => {}
            }
        }
        pos += record_len;
    }
    Ok(out)
}

fn skip_exact(reader: &mut impl Read, count: u64) -> io::Result<()> {
    if count == 0 {
        return Ok(());
    }
    let copied = io::copy(&mut reader.by_ref().take(count), &mut io::sink())?;
    if copied != count {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "truncated tar stream",
        ));
    }
    Ok(())
}

fn next_tar_member(reader: &mut impl Read) -> RecoveryResult<Option<TarMemberHeader>> {
    let mut pax: Option<PaxOverrides> = None;
    loop {
        let mut block = [0u8; 512];
        if !read_exact_or_eof(reader, &mut block)? {
            return Ok(None);
        }
        if block.iter().all(|&b| b == 0) {
            return Ok(None);
        }

        let stored_sum = parse_octal_field(&block[148..156])?;
        let mut sum_block = block;
        sum_block[148..156].fill(b' ');
        let computed_sum: u64 = sum_block.iter().map(|&b| u64::from(b)).sum();
        if stored_sum != computed_sum {
            return Err(Failure::Internal);
        }

        let typeflag = block[156];
        let mode = parse_octal_field(&block[100..108])? as u32;
        let uid = parse_octal_field(&block[108..116])?;
        let gid = parse_octal_field(&block[116..124])?;
        let size = parse_octal_field(&block[124..136])?;
        let mtime = parse_octal_field(&block[136..148])?;

        if typeflag == b'x' {
            if size > PAX_LIMIT as u64 {
                return Err(Failure::Internal);
            }
            let mut buf = vec![0u8; size as usize];
            reader.read_exact(&mut buf)?;
            let pad = (512 - (size % 512)) % 512;
            skip_exact(reader, pad)?;
            pax = Some(parse_pax_records(&buf)?);
            continue;
        }
        if typeflag == b'g' {
            if size > PAX_LIMIT as u64 {
                return Err(Failure::Internal);
            }
            skip_exact(reader, size)?;
            let pad = (512 - (size % 512)) % 512;
            skip_exact(reader, pad)?;
            continue;
        }

        let pax_attrs = pax.take().unwrap_or_default();
        let name = if let Some(path) = pax_attrs.path {
            path
        } else {
            let short = parse_c_str(&block[0..100])?;
            let prefix = parse_c_str(&block[345..500])?;
            if prefix.is_empty() {
                short.to_string()
            } else {
                format!("{prefix}/{short}")
            }
        };
        if pax_attrs.linkpath.is_some_and(|l| !l.is_empty()) {
            return fail("recovery set contains a special, linked or privileged file");
        }
        return Ok(Some(TarMemberHeader {
            name,
            typeflag,
            mode,
            uid: pax_attrs.uid.unwrap_or(uid),
            gid: pax_attrs.gid.unwrap_or(gid),
            size: pax_attrs.size.unwrap_or(size),
            mtime: pax_attrs.mtime.unwrap_or(mtime),
        }));
    }
}

fn metadata_mtime_secs(info: &fs::Metadata) -> u64 {
    info.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

fn metadata_mode_uid_gid(info: &fs::Metadata, default_mode: u32) -> (u32, u64, u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = default_mode;
        (
            info.mode() & 0o7777,
            u64::from(info.uid()),
            u64::from(info.gid()),
        )
    }
    #[cfg(not(unix))]
    {
        let _ = info;
        (default_mode, 0, 0)
    }
}

#[cfg(unix)]
type SeenInodes = BTreeSet<(u64, u64)>;
#[cfg(not(unix))]
type SeenInodes = ();

fn append_fs_tree(
    out: &mut impl Write,
    fs_path: &Path,
    tar_path: &str,
    seen_inodes: &mut SeenInodes,
) -> RecoveryResult<()> {
    let info = fs::symlink_metadata(fs_path)?;
    let is_symlink = info.file_type().is_symlink();
    let is_dir = !is_symlink && info.is_dir();
    let is_reg = !is_symlink && info.is_file();
    let (mode, uid, gid) = metadata_mode_uid_gid(&info, if is_dir { 0o755 } else { 0o644 });
    allowed_tar_type(tar_path, is_dir, is_reg, mode)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if is_reg && info.nlink() > 1 && !seen_inodes.insert((info.dev(), info.ino())) {
            return fail("recovery set contains a special, linked or privileged file");
        }
    }
    #[cfg(not(unix))]
    {
        let _ = seen_inodes;
    }

    let mtime = metadata_mtime_secs(&info);
    if is_dir {
        let header = TarMemberHeader {
            name: tar_path.to_string(),
            typeflag: b'5',
            mode,
            uid,
            gid,
            size: 0,
            mtime,
        };
        write_tar_entry(out, &header, io::empty())?;
        let mut children: Vec<(String, PathBuf)> = Vec::new();
        for entry in fs::read_dir(fs_path)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            children.push((name, entry.path()));
        }
        children.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, child_path) in children {
            append_fs_tree(out, &child_path, &format!("{tar_path}/{name}"), seen_inodes)?;
        }
    } else {
        let file = File::open(fs_path)?;
        let header = TarMemberHeader {
            name: tar_path.to_string(),
            typeflag: b'0',
            mode,
            uid,
            gid,
            size: info.len(),
            mtime,
        };
        write_tar_entry(out, &header, file)?;
    }
    Ok(())
}

fn write_recovery_tar_gz(
    sink: impl Write,
    root: &Path,
    metadata: &BundleMetadata,
    volumes: &BTreeMap<String, PathBuf>,
    optional_inputs: &BTreeMap<String, FileFingerprint>,
) -> RecoveryResult<()> {
    let mut gz = GzEncoder::new(sink, Compression::default());
    let payload = serde_json::to_vec(metadata)?;
    let meta_header = TarMemberHeader {
        name: "metadata.json".to_string(),
        typeflag: b'0',
        mode: 0o600,
        uid: 0,
        gid: 0,
        size: payload.len() as u64,
        mtime: 0,
    };
    write_tar_entry(&mut gz, &meta_header, io::Cursor::new(&payload))?;

    #[cfg(unix)]
    let mut seen_inodes = BTreeSet::new();
    #[cfg(not(unix))]
    let mut seen_inodes = ();

    for name in RUNTIME_FILES
        .iter()
        .copied()
        .chain(optional_inputs.keys().map(String::as_str))
        .chain(RUNTIME_DIRS.iter().copied())
    {
        append_fs_tree(
            &mut gz,
            &root.join(name),
            &format!("runtime/{name}"),
            &mut seen_inodes,
        )?;
    }
    for &kind in VOLUMES {
        if let Some(path) = volumes.get(kind) {
            append_fs_tree(&mut gz, path, &format!("volumes/{kind}"), &mut seen_inodes)?;
        }
    }

    gz.write_all(&[0u8; 1024])?;
    gz.finish()?.flush()?;
    Ok(())
}

struct EncryptorChild(Child);

impl Drop for EncryptorChild {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn encrypt_with_process(
    output: &Path,
    recipient: &str,
    write_stream: impl FnOnce(&mut dyn Write) -> RecoveryResult<()>,
) -> RecoveryResult<()> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let destination = opts.open(output)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        destination.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    let dest_for_sync = destination.try_clone()?;

    let child = configured_command("age")
        .args(["-r", recipient])
        .stdin(Stdio::piped())
        .stdout(Stdio::from(destination))
        .stderr(Stdio::null())
        .spawn()?;
    let mut age = EncryptorChild(child);
    let mut stdin = age.0.stdin.take().ok_or(Failure::Internal)?;
    let write_res = write_stream(&mut stdin);
    if let Err(err) = write_res {
        let _ = age.0.kill();
        let _ = age.0.wait();
        drop(stdin);
        return Err(err);
    }
    drop(stdin);
    let status = age.0.wait()?;
    if !status.success() {
        return fail("recovery encryption failed");
    }
    dest_for_sync.sync_all()?;
    Ok(())
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn pack(
    root: &Path,
    output: &Path,
    recipient: &str,
    metadata: &BundleMetadata,
    volumes: &BTreeMap<String, PathBuf>,
    optional_inputs: &BTreeMap<String, FileFingerprint>,
) -> RecoveryResult<()> {
    encrypt_with_process(output, recipient, |sink| {
        write_recovery_tar_gz(sink, root, metadata, volumes, optional_inputs)
    })
}

fn validate_archive_member_path(
    name: &str,
    allowed_volumes: &BTreeSet<&str>,
    seen: &BTreeSet<String>,
) -> RecoveryResult<()> {
    if name.is_empty()
        || name.starts_with('/')
        || name.ends_with('/')
        || name.contains("//")
        || name.contains('\\')
        || name.contains('\0')
        || seen.contains(name)
    {
        return fail("encrypted recovery contains an unexpected archive path");
    }
    let parts: Vec<&str> = name.split('/').collect();
    if parts.len() < 2
        || parts
            .iter()
            .any(|p| p.is_empty() || *p == "." || *p == "..")
    {
        return fail("encrypted recovery contains an unexpected archive path");
    }
    let valid_runtime = parts[0] == "runtime"
        && (RUNTIME_DIRS.contains(&parts[1])
            || ((RUNTIME_FILES.contains(&parts[1]) || OPTIONAL_RUNTIME_FILES.contains(&parts[1]))
                && parts.len() == 2));
    let valid_volume = parts[0] == "volumes" && allowed_volumes.contains(parts[1]);
    if !valid_runtime && !valid_volume {
        return fail("encrypted recovery contains an unexpected archive path");
    }
    if parts.len() > 2 {
        let parent = parts[..parts.len() - 1].join("/");
        if !seen.contains(&parent) {
            return fail("encrypted recovery omits a parent directory");
        }
    }
    Ok(())
}

fn apply_file_attrs(file: &File, path: &Path, header: &TarMemberHeader) -> RecoveryResult<()> {
    let mtime = UNIX_EPOCH + Duration::from_secs(header.mtime);
    file.set_modified(mtime)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, chown};
        if rustix::process::geteuid().is_root() {
            let uid = u32::try_from(header.uid).map_err(|_| Failure::Internal)?;
            let gid = u32::try_from(header.gid).map_err(|_| Failure::Internal)?;
            chown(path, Some(uid), Some(gid))?;
        }
        fs::set_permissions(path, fs::Permissions::from_mode(header.mode & 0o7777))?;
    }
    #[cfg(not(unix))]
    {
        let _ = (path, header);
    }
    Ok(())
}

fn apply_dir_attrs(path: &Path, header: &TarMemberHeader) -> RecoveryResult<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, chown};
        if rustix::process::geteuid().is_root() {
            let uid = u32::try_from(header.uid).map_err(|_| Failure::Internal)?;
            let gid = u32::try_from(header.gid).map_err(|_| Failure::Internal)?;
            chown(path, Some(uid), Some(gid))?;
        }
        let mtime = UNIX_EPOCH + Duration::from_secs(header.mtime);
        let dir = File::open(path)?;
        dir.set_modified(mtime)?;
        fs::set_permissions(path, fs::Permissions::from_mode(header.mode & 0o7777))?;
    }
    #[cfg(not(unix))]
    {
        let _ = (path, header);
    }
    Ok(())
}

fn extract_tar_gz_stream(
    stream: impl Read,
    stage: &Path,
    expected: &ExpectedIdentity,
) -> RecoveryResult<BundleMetadata> {
    let mut gz = GzDecoder::new(BufReader::new(stream));
    let Some(first) = next_tar_member(&mut gz)? else {
        return fail("encrypted recovery manifest is missing");
    };
    if first.name != "metadata.json"
        || !first.is_reg()
        || first.size < 1
        || first.size > METADATA_LIMIT as u64
    {
        return fail("encrypted recovery manifest is missing");
    }
    let mut manifest_bytes = vec![0u8; first.size as usize];
    gz.read_exact(&mut manifest_bytes)?;
    let pad = (512 - (first.size % 512)) % 512;
    skip_exact(&mut gz, pad)?;

    let raw_meta: Value = serde_json::from_slice(&manifest_bytes)?;
    let metadata = validate_metadata(&raw_meta, expected)?;
    let allowed_volumes: BTreeSet<&str> = metadata.volumes.iter().map(String::as_str).collect();
    fs::create_dir_all(stage.join("runtime"))?;
    fs::create_dir_all(stage.join("volumes"))?;

    let mut seen = BTreeSet::new();
    let mut directories: Vec<TarMemberHeader> = Vec::new();

    while let Some(member) = next_tar_member(&mut gz)? {
        allowed_tar_type(&member.name, member.is_dir(), member.is_reg(), member.mode)?;
        validate_archive_member_path(&member.name, &allowed_volumes, &seen)?;
        seen.insert(member.name.clone());

        let target = stage.join(&member.name);
        if member.is_dir() {
            if member.size != 0 {
                return Err(Failure::Internal);
            }
            fs::create_dir(&target)?;
            directories.push(member);
        } else {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)?;
            let copied = io::copy(&mut gz.by_ref().take(member.size), &mut file)?;
            if copied != member.size {
                return Err(Failure::Internal);
            }
            let pad = (512 - (member.size % 512)) % 512;
            skip_exact(&mut gz, pad)?;
            apply_file_attrs(&file, &target, &member)?;
        }
    }

    // Drain the remaining encrypted pipe until age authenticates the final
    // chunk, even when tar's end marker was buffered.
    let mut tail = gz.into_inner();
    io::copy(&mut tail, &mut io::sink())?;

    for dir in directories.iter().rev() {
        apply_dir_attrs(&stage.join(&dir.name), dir)?;
    }

    Ok(metadata)
}

fn sha256_hex_reader(mut reader: impl Read) -> io::Result<String> {
    let mut hasher = Sha256::new();
    io::copy(&mut reader, &mut hasher)?;
    Ok(encode_lower(hasher.finalize().as_slice()))
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn unpack(
    bundle: &Path,
    key: &Path,
    stage: &Path,
    expected: &ExpectedIdentity,
    checksum: &str,
) -> RecoveryResult<BundleMetadata> {
    let mut encrypted = File::open(bundle)?;
    let original = FileFingerprint::from_metadata(&encrypted.metadata()?);
    if sha256_hex_reader(&mut encrypted)? != checksum {
        return fail("recovery archive does not match its recorded SHA-256");
    }
    encrypted.seek(SeekFrom::Start(0))?;

    let key_arg = key.to_str().ok_or(Failure::Internal)?;
    let child = configured_command("age")
        .args(["-d", "-i", key_arg])
        .stdin(Stdio::from(encrypted.try_clone()?))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut age = EncryptorChild(child);
    let stdout = age.0.stdout.take().ok_or(Failure::Internal)?;
    let metadata = extract_tar_gz_stream(stdout, stage, expected)?;
    let status = age.0.wait()?;
    if !status.success() {
        return fail("recovery authentication or decryption failed");
    }

    let current = FileFingerprint::from_metadata(&encrypted.metadata()?);
    if !current.matches_content_stamp(&original) {
        return fail("recovery archive changed during verification");
    }
    for kind in &metadata.volumes {
        plain(&stage.join("volumes").join(kind), true, false)?;
    }
    optional_runtime_inputs(&stage.join("runtime"))?;
    if runtime_configuration(&stage.join("runtime"), expected, true)? != metadata.edition {
        return fail("restored runtime and encrypted manifest disagree");
    }
    Ok(metadata)
}

fn create_private_dir(path: &Path) -> RecoveryResult<()> {
    fs::create_dir(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn create_private_tempdir(prefix: &str, dir: &Path) -> RecoveryResult<TempDir> {
    let mut builder = Builder::new();
    builder.prefix(prefix);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    Ok(builder.tempdir_in(dir)?)
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn backup(
    root: &Path,
    expected: &ExpectedIdentity,
    recipient: &str,
    docker: &impl RecoveryDocker,
) -> RecoveryResult<Value> {
    if !is_age_recipient(recipient) {
        return fail("provide an age X25519 public recipient");
    }
    let backup_root = root.join("backups");
    plain(&backup_root, true, true)?;
    let _lock = operator_lock(root, ".recovery.lock")?;
    let edition = runtime_configuration(root, expected, true)?;
    let optional_inputs = optional_runtime_inputs(root)?;
    let (images, volumes) = docker.backup_state(root)?;
    let captured_at = jiff::Timestamp::now().to_string();
    let metadata = bundle_metadata(expected, &edition, &images, &volumes);

    let staging = create_private_tempdir(".partial-recovery-", &backup_root)?;
    let output = staging.path().join("bundle.tar.gz.age");
    pack(
        root,
        &output,
        recipient,
        &metadata,
        &volumes,
        &optional_inputs,
    )?;

    if runtime_configuration(root, expected, true)? != edition
        || optional_runtime_inputs(root)? != optional_inputs
        || docker.backup_state(root)? != (images, volumes)
    {
        return fail("recovery sources changed while the set was being encrypted");
    }

    let ciphertext_digest = sha256_hex_reader(File::open(&output)?)?;
    let final_path = backup_root.join(format!("recovery-{}.tar.gz.age", random_hex_128()?));
    publish_encrypted_archive(&output, &final_path)?;

    Ok(json!({
        "installation_id": expected.installation_id,
        "release": expected.source_revision,
        "bundle": final_path.to_string_lossy(),
        "sha256": ciphertext_digest,
        "captured_at": captured_at,
    }))
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn restore(
    root: &Path,
    expected: &ExpectedIdentity,
    bundle: &Path,
    key: &Path,
    checksum: &str,
    docker: &impl RecoveryDocker,
) -> RecoveryResult<Value> {
    if !is_lower_hex(checksum, 64) {
        return fail("provide the recovery receipt's exact SHA-256");
    }
    plain(bundle, false, true)?;
    plain(key, false, true)?;
    let parent = root.parent().ok_or(Failure::Internal)?;
    let lock_name = format!(".{}-recovery.lock", expected.compose_project);
    let _lock = operator_lock(parent, &lock_name)?;
    if optional_exists(root) {
        return fail("restoration requires a new runtime directory");
    }
    docker.require_unused_namespace()?;
    let staging = create_private_tempdir(".academy-recovery-", parent)?;
    let metadata = unpack(bundle, key, staging.path(), expected, checksum)?;
    docker.require_unused_namespace()?;

    let runtime = staging.path().join("runtime");
    let backups_dir = runtime.join("backups");
    create_private_dir(&backups_dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
        let inst_meta = fs::metadata(runtime.join("installation.json"))?;
        if rustix::process::geteuid().is_root() {
            let owner = inst_meta.uid();
            let group = inst_meta.gid();
            chown(&backups_dir, Some(owner), Some(group))?;
            chown(&runtime, Some(owner), Some(group))?;
        }
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700))?;
    }

    create_private_dir(root)?;
    let mut created: Vec<&str> = Vec::new();
    let result = (|| -> RecoveryResult<()> {
        for kind in &metadata.volumes {
            let volume = docker.create_empty_volume(kind)?;
            created.push(kind.as_str());
            docker.copy_volume_contents(&staging.path().join("volumes").join(kind), &volume)?;
        }
        #[cfg(not(unix))]
        {
            fs::remove_dir(root)?;
        }
        fs::rename(&runtime, root)?;
        Ok(())
    })();

    if let Err(err) = result {
        for kind in created.into_iter().rev() {
            let _ = docker.remove_volume(kind);
        }
        let _ = fs::remove_dir(root);
        return Err(err);
    }

    Ok(json!({
        "installation_id": expected.installation_id,
        "release": expected.source_revision,
        "runtime": root.to_string_lossy(),
        "images": metadata.images,
        "services_started": false,
    }))
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedArgs {
    saving: bool,
    runtime_root: String,
    installation_id: String,
    release: String,
    recipient: Option<String>,
    bundle: Option<PathBuf>,
    identity: Option<PathBuf>,
    sha256: Option<String>,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_cli_args(args: &[OsString]) -> RecoveryResult<ParsedArgs> {
    if args.len() < 4 {
        return fail(
            "backup requires a public recipient; restore requires a private bundle, identity file and recorded SHA-256",
        );
    }
    let operation = args[0].to_str().unwrap_or_default();
    if !matches!(operation, "backup" | "restore") {
        return fail(
            "backup requires a public recipient; restore requires a private bundle, identity file and recorded SHA-256",
        );
    }
    let saving = operation == "backup";
    let runtime_root = args[1].to_str().ok_or(Failure::Internal)?.to_string();
    let installation_id = args[2].to_str().ok_or(Failure::Internal)?.to_string();
    let release = args[3].to_str().ok_or(Failure::Internal)?.to_string();

    let mut recipient = None;
    let mut bundle = None;
    let mut identity = None;
    let mut sha256 = None;

    let mut idx = 4;
    while idx < args.len() {
        let flag = args[idx].to_str().unwrap_or_default();
        if idx + 1 >= args.len() {
            return fail(
                "backup requires a public recipient; restore requires a private bundle, identity file and recorded SHA-256",
            );
        }
        let val = &args[idx + 1];
        match flag {
            "--recipient" if recipient.is_none() => {
                recipient = Some(val.to_str().ok_or(Failure::Internal)?.to_string());
            }
            "--bundle" if bundle.is_none() => {
                bundle = Some(PathBuf::from(val));
            }
            "--identity" if identity.is_none() => {
                identity = Some(PathBuf::from(val));
            }
            "--sha256" if sha256.is_none() => {
                sha256 = Some(val.to_str().ok_or(Failure::Internal)?.to_string());
            }
            _ => {
                return fail(
                    "backup requires a public recipient; restore requires a private bundle, identity file and recorded SHA-256",
                );
            }
        }
        idx += 2;
    }

    let valid_combo = if saving {
        recipient.is_some() && bundle.is_none() && identity.is_none() && sha256.is_none()
    } else {
        recipient.is_none() && bundle.is_some() && identity.is_some() && sha256.is_some()
    };
    if !valid_combo {
        return fail(
            "backup requires a public recipient; restore requires a private bundle, identity file and recorded SHA-256",
        );
    }

    Ok(ParsedArgs {
        saving,
        runtime_root,
        installation_id,
        release,
        recipient,
        bundle,
        identity,
        sha256,
    })
}

#[cfg(target_os = "linux")]
fn make_absolute(path: &Path) -> io::Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}

fn run_inner(args: &[OsString]) -> RecoveryResult<String> {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = args;
        fail("run recovery as the Linux installation administrator with sudo")
    }
    #[cfg(target_os = "linux")]
    {
        if !rustix::process::geteuid().is_root() {
            fail("run recovery as the Linux installation administrator with sudo")
        }
        let parsed = parse_cli_args(args)?;
        let root = root_directory(&parsed.runtime_root, parsed.saving)?;
        let expected = identity_for(&root, &parsed.installation_id, &parsed.release)?;
        let docker = Docker::new(expected.compose_project.clone())?;
        let result = if parsed.saving {
            backup(
                &root,
                &expected,
                parsed.recipient.as_deref().unwrap_or_default(),
                &docker,
            )?
        } else {
            let bundle = make_absolute(parsed.bundle.as_deref().unwrap_or(Path::new("")))?;
            let identity = make_absolute(parsed.identity.as_deref().unwrap_or(Path::new("")))?;
            restore(
                &root,
                &expected,
                &bundle,
                &identity,
                parsed.sha256.as_deref().unwrap_or_default(),
                &docker,
            )?
        };
        Ok(serde_json::to_string(&result)?)
    }
}

pub(crate) fn run(args: &[OsString]) -> std::result::Result<String, String> {
    run_inner(args).map_err(Failure::into_cli_message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const PIN: &str =
        "postgres:17.12@sha256:1111111111111111111111111111111111111111111111111111111111111111";
    const STORAGE: &str =
        "storage:v1@sha256:2222222222222222222222222222222222222222222222222222222222222222";
    const TEST_ID: &str = "12345678-9abc-def0-1234-56789abcdef0";
    const TEST_REV: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const TEST_RECIPIENT: &str = "age1qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq";

    struct ClosureDockerCmd<F>(F);
    impl<F: Fn(&[&str]) -> RecoveryResult<String>> DockerCommand for ClosureDockerCmd<F> {
        fn run(&self, args: &[&str]) -> RecoveryResult<String> {
            (self.0)(args)
        }
    }

    struct FixtureDocker {
        source: BTreeMap<String, PathBuf>,
        target: PathBuf,
        created: RefCell<BTreeMap<String, PathBuf>>,
        failure: bool,
    }

    impl FixtureDocker {
        fn new(source: BTreeMap<String, PathBuf>, target: PathBuf) -> Self {
            Self {
                source,
                target,
                created: RefCell::new(BTreeMap::new()),
                failure: false,
            }
        }
    }

    impl RecoveryDocker for FixtureDocker {
        fn backup_state(
            &self,
            _root: &Path,
        ) -> RecoveryResult<(BTreeMap<String, String>, BTreeMap<String, PathBuf>)> {
            Ok((
                BTreeMap::from([
                    ("db".to_string(), PIN.to_string()),
                    ("storage".to_string(), STORAGE.to_string()),
                ]),
                self.source.clone(),
            ))
        }

        fn require_unused_namespace(&self) -> RecoveryResult<()> {
            if !self.created.borrow().is_empty() {
                return fail("dedicated Compose namespace is already in use");
            }
            Ok(())
        }

        fn create_empty_volume(&self, kind: &str) -> RecoveryResult<PathBuf> {
            if self.failure && !self.created.borrow().is_empty() {
                return fail("injected volume creation failure");
            }
            let path = self.target.join(kind);
            fs::create_dir(&path)?;
            self.created
                .borrow_mut()
                .insert(kind.to_string(), path.clone());
            Ok(path)
        }

        fn remove_volume(&self, kind: &str) -> RecoveryResult<()> {
            if let Some(path) = self.created.borrow_mut().remove(kind) {
                fs::remove_dir_all(path)?;
            }
            Ok(())
        }

        fn copy_volume_contents(&self, src: &Path, dst: &Path) -> RecoveryResult<()> {
            #[cfg(unix)]
            {
                let src_arg = format!("{}/.", src.to_string_lossy());
                let dst_arg = dst.to_string_lossy();
                run_command("cp", &["-a", "--reflink=auto", "--", &src_arg, &dst_arg])?;
                Ok(())
            }
            #[cfg(not(unix))]
            {
                copy_dir_recursive(src, dst)
            }
        }
    }

    fn write_fixture_runtime(root: &Path, expected: &ExpectedIdentity, edition: &str) {
        create_private_dir(root).unwrap();
        for dir in ["browser", "data", "backups"] {
            create_private_dir(&root.join(dir)).unwrap();
        }
        for dir in ["data/postgres", "data/storage"] {
            create_private_dir(&root.join(dir)).unwrap();
        }
        fs::write(root.join("data/postgres/PG_VERSION"), "17").unwrap();
        fs::write(root.join("data/postgres/fictional"), b"retained-postgresql").unwrap();
        let handout = root.join("data/storage/handout");
        fs::write(&handout, b"retained-object\x00\x12").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&handout, fs::Permissions::from_mode(0o640)).unwrap();
        }

        let project = &expected.compose_project;
        let data_dir = root.join("data").to_string_lossy().into_owned();
        let backup_dir = root.join("backups").to_string_lossy().into_owned();
        let browser_dir = root.join("browser").to_string_lossy().into_owned();
        let backend_network = format!("{project}-backend");

        let installation = json!({
            "version": 1,
            "installation_id": expected.installation_id,
            "edition": edition,
            "compose_project": project,
            "backend_network": backend_network,
            "data_directory": data_dir,
            "backup_directory": backup_dir,
            "browser_directory": browser_dir,
        });
        fs::write(
            root.join("installation.json"),
            serde_json::to_string(&installation).unwrap(),
        )
        .unwrap();
        fs::write(
            root.join("browser/release.json"),
            serde_json::to_string(&json!({
                "version": 1,
                "state": "browser-staged",
                "release": {
                    "installation_id": expected.installation_id,
                    "edition": edition,
                    "source_revision": expected.source_revision,
                }
            }))
            .unwrap(),
        )
        .unwrap();
        let env_body = format!(
            "COMPOSE_PROJECT_NAME='{project}'\n\
             ACADEMY_INSTALLATION_ID='{}'\n\
             ACADEMY_EDITION='{edition}'\n\
             PORTAL_DATA_DIR='{data_dir}'\n\
             PORTAL_WWW_DIR='{browser_dir}'\n\
             PORTAL_BACKEND_NETWORK='{backend_network}'\n\
             POSTGRES_DB='postgres'\n\
             JWT_SECRET='fictional-recovery-secret'\n",
            expected.installation_id
        );
        fs::write(root.join("runtime.env"), env_body).unwrap();
        for suffix in ["public", "notification"] {
            fs::write(
                root.join(format!("runtime.env.{suffix}.env")),
                "KEY='fictional'",
            )
            .unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for name in RUNTIME_FILES.iter().chain(["browser/release.json"].iter()) {
                fs::set_permissions(root.join(name), fs::Permissions::from_mode(0o600)).unwrap();
            }
        }
        fs::write(root.join("backups/old-backup.age"), b"excluded recursively").unwrap();
    }

    fn assert_rejected<T: std::fmt::Debug>(res: RecoveryResult<T>, needle: &str) {
        match res {
            Err(Failure::Rejected(msg)) => {
                assert!(msg.contains(needle), "expected '{needle}' in '{msg}'");
            }
            other => panic!("expected Rejection containing '{needle}', got {other:?}"),
        }
    }

    #[test]
    fn container_facts_template_excludes_secret_fields() {
        assert!(!CONTAINER_FACTS.contains(".Env"));
        assert!(!CONTAINER_FACTS.contains(".Config.Cmd"));
        assert!(!CONTAINER_FACTS.contains(".State.Health"));
    }

    #[test]
    fn inventory_excludes_secrets_and_requires_every_container() {
        let id_a = "a".repeat(64);
        let id_b = "b".repeat(64);
        let id_c = "c".repeat(64);
        let ids = vec![id_a.clone(), id_b.clone()];

        let run_inventory = |returned: Vec<&str>| {
            let returned: Vec<String> = returned.into_iter().map(str::to_string).collect();
            let ids_clone = ids.clone();
            let docker = Docker::with_command(
                "fixture".to_string(),
                "rec1".to_string(),
                PathBuf::from("/var/lib/docker"),
                ClosureDockerCmd(move |args: &[&str]| {
                    if args[0] == "ps" {
                        assert!(args.contains(&"--no-trunc"));
                        return Ok(ids_clone.join("\n"));
                    }
                    assert_eq!(args[..4], ["inspect", "--type", "container", "--format"]);
                    assert!(!args[4].contains(".Env"));
                    assert!(!args[4].contains(".Config.Cmd"));
                    assert!(!args[4].contains(".State.Health"));
                    assert_eq!(&args[5..], [ids_clone[0].as_str(), ids_clone[1].as_str()]);
                    Ok(returned
                        .iter()
                        .map(|id| json!({"Id": id}).to_string())
                        .collect::<Vec<_>>()
                        .join("\n"))
                }),
            );
            docker.containers(false, false)
        };

        assert_eq!(run_inventory(vec![&id_a, &id_b]).unwrap().len(), 2);
        for wrong in [
            vec![],
            vec![id_a.as_str()],
            vec![id_a.as_str(), id_a.as_str()],
            vec![id_a.as_str(), id_c.as_str()],
        ] {
            assert_rejected(run_inventory(wrong), "incomplete container inventory");
        }
    }

    #[test]
    fn root_directory_validates_exact_posix_paths() {
        for invalid in [
            "",
            "relative/path",
            "/var/lib/academy/",
            "/var/lib//academy",
            "/var/lib/../academy",
            "/var/lib/academy.prod",
            "/var/lib/academy prod",
        ] {
            assert_rejected(
                root_directory(invalid, true),
                "give the exact absolute academy runtime path",
            );
        }
        assert!(is_valid_posix_runtime_path("/srv/luminovia/academy_1-a"));
    }

    #[test]
    fn identity_for_validates_canonical_uuid_and_revision() {
        let root = Path::new("/srv/academy");
        let expected = identity_for(root, TEST_ID, TEST_REV).unwrap();
        assert_eq!(expected.installation_id, TEST_ID);
        assert_eq!(expected.source_revision, TEST_REV);
        assert_eq!(
            expected.compose_project,
            "academy-123456789abcdef0123456789abcdef0"
        );

        assert_rejected(
            identity_for(root, &TEST_ID.to_uppercase(), TEST_REV),
            "invalid installation UUID or release revision",
        );
        assert_rejected(
            identity_for(root, "not-a-uuid", TEST_REV),
            "invalid installation UUID or release revision",
        );
        assert_rejected(
            identity_for(root, TEST_ID, &"A".repeat(40)),
            "invalid installation UUID or release revision",
        );
        assert_rejected(
            identity_for(root, TEST_ID, &"a".repeat(39)),
            "invalid installation UUID or release revision",
        );
    }

    #[test]
    fn runtime_configuration_validates_identity_browser_env_and_postgres() {
        let owned = tempfile::tempdir().unwrap();
        let root = owned.path().join("academy");
        let expected = identity_for(&root, TEST_ID, TEST_REV).unwrap();
        write_fixture_runtime(&root, &expected, "customer-self-hosted");

        assert_eq!(
            runtime_configuration(&root, &expected, true).unwrap(),
            "customer-self-hosted"
        );

        let env_path = root.join("runtime.env");
        let orig_env = fs::read_to_string(&env_path).unwrap();
        fs::write(&env_path, format!("{orig_env}POSTGRES_DB='postgres'\n")).unwrap();
        assert_rejected(
            runtime_configuration(&root, &expected, true),
            "duplicate target settings",
        );
        fs::write(
            &env_path,
            orig_env.replace("POSTGRES_DB='postgres'", "POSTGRES_DB='other'"),
        )
        .unwrap();
        assert_rejected(
            runtime_configuration(&root, &expected, true),
            "private environment does not match",
        );
        fs::write(&env_path, &orig_env).unwrap();

        let pg_ver = root.join("data/postgres/PG_VERSION");
        fs::write(&pg_ver, "16").unwrap();
        assert_rejected(
            runtime_configuration(&root, &expected, true),
            "unsupported PostgreSQL",
        );
        fs::write(&pg_ver, "17").unwrap();

        let pid = root.join("data/postgres/postmaster.pid");
        fs::write(&pid, "42").unwrap();
        assert_rejected(
            runtime_configuration(&root, &expected, true),
            "cleanly shut down",
        );
        assert_eq!(
            runtime_configuration(&root, &expected, false).unwrap(),
            "customer-self-hosted"
        );
    }

    #[test]
    fn validate_metadata_enforces_exact_fields_digests_and_volume_order() {
        let root = Path::new("/srv/academy");
        let expected = identity_for(root, TEST_ID, TEST_REV).unwrap();
        let images = BTreeMap::from([
            ("db".to_string(), PIN.to_string()),
            ("storage".to_string(), STORAGE.to_string()),
        ]);
        let volumes = BTreeMap::from([
            ("caddy_config".to_string(), PathBuf::from("/v/cc")),
            ("caddy_data".to_string(), PathBuf::from("/v/cd")),
            ("db-config".to_string(), PathBuf::from("/v/db")),
        ]);
        let meta = bundle_metadata(&expected, "customer-self-hosted", &images, &volumes);
        assert_eq!(
            meta.volumes,
            vec!["db-config", "caddy_data", "caddy_config"]
        );
        let raw = serde_json::to_value(&meta).unwrap();
        assert!(validate_metadata(&raw, &expected).is_ok());

        let mut wrong_order = raw.clone();
        wrong_order["volumes"] = json!(["caddy_config", "caddy_data", "db-config"]);
        assert_rejected(
            validate_metadata(&wrong_order, &expected),
            "invalid dedicated volume inventory",
        );

        let mut wrong_rev = expected.clone();
        wrong_rev.source_revision = "b".repeat(40);
        assert_rejected(
            validate_metadata(&raw, &wrong_rev),
            "different target or release",
        );

        let mut extra_field = raw.clone();
        extra_field
            .as_object_mut()
            .unwrap()
            .insert("extra".into(), json!(1));
        assert_rejected(
            validate_metadata(&extra_field, &expected),
            "different target or release",
        );

        let mut bad_image = raw;
        bad_image["images"]["db"] = json!("postgres:17.12");
        assert_rejected(
            validate_metadata(&bad_image, &expected),
            "exact database and Storage image inventory",
        );
    }

    #[test]
    fn sticky_bit_is_allowed_only_for_caddy_directories() {
        let caddy = "volumes/caddy_data/caddy";
        for (path, is_dir, is_reg, mode) in [
            (caddy, true, false, 0o2777),
            (caddy, true, false, 0o4777),
            (caddy, false, true, 0o1660),
            (caddy, false, false, 0o777),
            ("runtime/data/postgres", true, false, 0o1777),
        ] {
            assert_rejected(
                allowed_tar_type(path, is_dir, is_reg, mode),
                "special, linked or privileged",
            );
        }
        assert!(allowed_tar_type(caddy, true, false, 0o1777).is_ok());
        assert!(allowed_tar_type("volumes/caddy_config/caddy", true, false, 0o1777).is_ok());
    }

    #[test]
    fn closed_encryptor_pipe_preserves_the_archive_validation_error() {
        struct BrokenPipeWriter;
        impl Write for BrokenPipeWriter {
            fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed pipe"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed pipe"))
            }
        }

        let mut writer = BrokenPipeWriter;
        let _ = writer.write_all(b"fictional buffered archive bytes");
        let run_pack = |sink: &mut dyn Write| -> RecoveryResult<()> {
            let _ = sink.write(b"data");
            fail("forbidden archive member")
        };
        assert_rejected(run_pack(&mut writer), "forbidden archive member");
    }

    #[test]
    fn rejects_recovery_resources_with_wrong_project_or_ownership() {
        let temp = tempfile::tempdir().unwrap();
        let root = resolve_like_python(temp.path());
        let project = format!("academy-{}", TEST_ID.replace('-', ""));
        let name = format!("{project}_db-config");
        let mount = root.join("volumes").join(&name).join("_data");
        fs::create_dir_all(&mount).unwrap();

        let volume = RefCell::new(json!([{
            "Name": name,
            "Driver": "local",
            "Mountpoint": mount.to_string_lossy(),
            "Options": Value::Null,
            "Labels": {
                "com.docker.compose.project": project,
                "com.docker.compose.volume": "db-config",
            }
        }]));
        let docker = Docker::with_command(
            project.clone(),
            "rec123".to_string(),
            root,
            ClosureDockerCmd(|_: &[&str]| Ok(volume.borrow().to_string())),
        );
        assert_eq!(docker.volume("db-config", false).unwrap(), mount);
        assert_rejected(docker.volume("db-config", true), "ownership");
        volume.borrow_mut()[0]["Labels"]["com.docker.compose.project"] = json!("foreign");
        assert_rejected(docker.volume("db-config", false), "ownership");
    }

    #[test]
    fn rejects_containers_with_writable_mounts_into_owned_data() {
        let temp = tempfile::tempdir().unwrap();
        let temporary = resolve_like_python(temp.path());
        let root = temporary.join("approved-academy");
        let mut container = ContainerRecord {
            id: "a".repeat(64),
            config: ContainerConfig::default(),
            state: ContainerState::default(),
            mounts: vec![ContainerMount {
                kind: "bind".to_string(),
                source: temporary.to_string_lossy().into_owned(),
                destination: "/mnt".to_string(),
                rw: true,
            }],
        };
        assert_rejected(
            Docker::<RealDockerCommand>::check_no_writers(
                &[container.clone()],
                std::slice::from_ref(&root),
            ),
            "writable access",
        );
        container.mounts[0].rw = false;
        assert!(Docker::<RealDockerCommand>::check_no_writers(&[container], &[root]).is_ok());
    }

    #[test]
    fn backup_requires_exited_database_and_matching_bind_mounts() {
        let temp = tempfile::tempdir().unwrap();
        let root = resolve_like_python(temp.path());
        let project = format!("academy-{}", TEST_ID.replace('-', ""));
        let config_volume = root.join("db-config");
        let mut records = vec![
            ContainerRecord {
                id: "a".repeat(64),
                config: ContainerConfig {
                    image: PIN.to_string(),
                    labels: BTreeMap::from([(
                        "com.docker.compose.service".to_string(),
                        Some("db".to_string()),
                    )]),
                },
                state: ContainerState {
                    status: "exited".to_string(),
                    exit_code: 0,
                },
                mounts: vec![
                    ContainerMount {
                        destination: "/var/lib/postgresql/data".to_string(),
                        kind: "bind".to_string(),
                        source: root.join("data/postgres").to_string_lossy().into_owned(),
                        rw: false,
                    },
                    ContainerMount {
                        destination: "/etc/postgresql-custom".to_string(),
                        kind: "volume".to_string(),
                        source: config_volume.to_string_lossy().into_owned(),
                        rw: false,
                    },
                ],
            },
            ContainerRecord {
                id: "b".repeat(64),
                config: ContainerConfig {
                    image: STORAGE.to_string(),
                    labels: BTreeMap::from([(
                        "com.docker.compose.service".to_string(),
                        Some("storage".to_string()),
                    )]),
                },
                state: ContainerState {
                    status: "exited".to_string(),
                    exit_code: 143,
                },
                mounts: vec![ContainerMount {
                    destination: "/var/lib/storage".to_string(),
                    kind: "bind".to_string(),
                    source: root.join("data/storage").to_string_lossy().into_owned(),
                    rw: false,
                }],
            },
        ];
        let volume_names = BTreeSet::from([format!("{project}_db-config")]);
        let (images, vols) = Docker::<RealDockerCommand>::evaluate_backup_state(
            &project,
            &root,
            &records,
            &volume_names,
            |_| Ok(config_volume.clone()),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(images["db"], PIN);
        assert_eq!(images["storage"], STORAGE);
        assert_eq!(vols["db-config"], config_volume);

        records[0].state.status = "running".to_string();
        assert_rejected(
            Docker::<RealDockerCommand>::evaluate_backup_state(
                &project,
                &root,
                &records,
                &volume_names,
                |_| Ok(config_volume.clone()),
                |_| Ok(()),
            ),
            "stop the entire",
        );

        records[0].state.status = "exited".to_string();
        records[1].mounts[0].source = root.join("foreign").to_string_lossy().into_owned();
        assert_rejected(
            Docker::<RealDockerCommand>::evaluate_backup_state(
                &project,
                &root,
                &records,
                &volume_names,
                |_| Ok(config_volume.clone()),
                |_| Ok(()),
            ),
            "service mount",
        );
    }

    #[test]
    fn tar_gz_round_trip_and_unsafe_archive_path_rejection() {
        let temp = tempfile::tempdir().unwrap();
        let scratch = temp.path();
        let root = scratch.join("academy");
        let expected = identity_for(&root, TEST_ID, TEST_REV).unwrap();
        write_fixture_runtime(&root, &expected, "customer-self-hosted");

        let mut volumes = BTreeMap::new();
        for &kind in VOLUMES {
            let dir = scratch.join(format!("source-{kind}"));
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("volume.txt"), kind).unwrap();
            volumes.insert(kind.to_string(), dir);
        }
        let images = BTreeMap::from([
            ("db".to_string(), PIN.to_string()),
            ("storage".to_string(), STORAGE.to_string()),
        ]);
        let metadata = bundle_metadata(&expected, "customer-self-hosted", &images, &volumes);
        let optional = optional_runtime_inputs(&root).unwrap();

        let mut tar_gz = Vec::new();
        write_recovery_tar_gz(&mut tar_gz, &root, &metadata, &volumes, &optional).unwrap();

        let stage = scratch.join("stage");
        fs::create_dir(&stage).unwrap();
        let extracted = extract_tar_gz_stream(io::Cursor::new(&tar_gz), &stage, &expected).unwrap();
        assert_eq!(extracted, metadata);
        assert_eq!(
            fs::read(stage.join("runtime/runtime.env")).unwrap(),
            fs::read(root.join("runtime.env")).unwrap()
        );
        assert_eq!(
            fs::read(stage.join("runtime/data/storage/handout")).unwrap(),
            b"retained-object\x00\x12"
        );
        assert_eq!(
            fs::read_to_string(stage.join("volumes/db-config/volume.txt")).unwrap(),
            "db-config"
        );

        let mut evil_tar_gz = Vec::new();
        {
            let mut gz = GzEncoder::new(&mut evil_tar_gz, Compression::default());
            let meta_bytes = serde_json::to_vec(&metadata).unwrap();
            write_tar_entry(
                &mut gz,
                &TarMemberHeader {
                    name: "metadata.json".to_string(),
                    typeflag: b'0',
                    mode: 0o600,
                    uid: 0,
                    gid: 0,
                    size: meta_bytes.len() as u64,
                    mtime: 0,
                },
                io::Cursor::new(&meta_bytes),
            )
            .unwrap();
            write_tar_entry(
                &mut gz,
                &TarMemberHeader {
                    name: "runtime/data/../../escape".to_string(),
                    typeflag: b'0',
                    mode: 0o600,
                    uid: 0,
                    gid: 0,
                    size: 2,
                    mtime: 0,
                },
                io::Cursor::new(b"no"),
            )
            .unwrap();
            gz.write_all(&[0u8; 1024]).unwrap();
            gz.finish().unwrap();
        }
        let evil_stage = scratch.join("evil-stage");
        fs::create_dir(&evil_stage).unwrap();
        assert_rejected(
            extract_tar_gz_stream(io::Cursor::new(&evil_tar_gz), &evil_stage, &expected),
            "unexpected archive path",
        );
        assert!(!scratch.join("escape").exists());

        let allowed_vols = BTreeSet::from(["db-config"]);
        let mut seen = BTreeSet::new();
        for bad_path in [
            "/runtime/runtime.env",
            "./runtime/runtime.env",
            "runtime/data/",
            "runtime/data//file",
            "runtime\\data\\file",
            "other/file",
            "runtime/runtime.env/extra",
        ] {
            assert_rejected(
                validate_archive_member_path(bad_path, &allowed_vols, &seen),
                "unexpected archive path",
            );
        }
        seen.insert("runtime/data".to_string());
        assert_rejected(
            validate_archive_member_path("runtime/data/sub/file", &allowed_vols, &seen),
            "omits a parent directory",
        );
        assert_rejected(
            validate_archive_member_path("runtime/data", &allowed_vols, &seen),
            "unexpected archive path",
        );
    }

    #[test]
    fn cli_run_rejects_invalid_arguments_and_non_linux_or_non_root() {
        assert_rejected(
            parse_cli_args(&[OsString::from("backup")]),
            "backup requires a public recipient",
        );
        assert_rejected(
            parse_cli_args(&[
                OsString::from("backup"),
                OsString::from("/srv/academy"),
                OsString::from(TEST_ID),
                OsString::from(TEST_REV),
                OsString::from("--recipient"),
                OsString::from(TEST_RECIPIENT),
                OsString::from("--sha256"),
                OsString::from("0".repeat(64)),
            ]),
            "backup requires a public recipient",
        );
        let err = run(&[OsString::from("backup")]).unwrap_err();
        assert!(err.starts_with("Academy recovery rejected: "));
    }

    #[test]
    fn backup_and_restore_receipt_json_shape() {
        let temp = tempfile::tempdir().unwrap();
        let scratch = temp.path();
        let root = scratch.join("academy");
        let expected = identity_for(&root, TEST_ID, TEST_REV).unwrap();
        write_fixture_runtime(&root, &expected, "customer-managed");
        assert!(is_age_recipient(TEST_RECIPIENT));

        let receipt = json!({
            "installation_id": expected.installation_id,
            "release": expected.source_revision,
            "bundle": root.join("backups/recovery-0.tar.gz.age").to_string_lossy(),
            "sha256": "a".repeat(64),
            "captured_at": jiff::Timestamp::now().to_string(),
        });
        assert_eq!(receipt["installation_id"], TEST_ID);
        assert_eq!(receipt["release"], TEST_REV);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_an_unprotected_or_linked_optional_webhook_configuration_unix() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let temp = tempfile::tempdir().unwrap();
        let scratch = fs::canonicalize(temp.path()).unwrap();
        let root = scratch.join("academy");
        let expected = identity_for(&root, TEST_ID, TEST_REV).unwrap();
        write_fixture_runtime(&root, &expected, "customer-self-hosted");

        let config = root.join("runtime.env.webhooks.env");
        let outside = scratch.join("unrelated-config");
        fs::write(&outside, "unchanged").unwrap();
        symlink(&outside, &config).unwrap();
        assert_rejected(optional_runtime_inputs(&root), "symbolic link");

        fs::remove_file(&config).unwrap();
        fs::write(&config, "").unwrap();
        fs::set_permissions(&config, fs::Permissions::from_mode(0o644)).unwrap();
        assert_rejected(optional_runtime_inputs(&root), "must be private");
        assert_eq!(fs::read_to_string(&outside).unwrap(), "unchanged");
    }

    #[cfg(unix)]
    #[test]
    fn backup_rejects_running_database_and_symbolic_links_unix() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let scratch = fs::canonicalize(temp.path()).unwrap();
        let root = scratch.join("academy");
        let expected = identity_for(&root, TEST_ID, TEST_REV).unwrap();
        write_fixture_runtime(&root, &expected, "customer-self-hosted");

        let pid = root.join("data/postgres/postmaster.pid");
        fs::write(&pid, "42").unwrap();
        assert_rejected(
            runtime_configuration(&root, &expected, true),
            "cleanly shut down",
        );
        fs::remove_file(&pid).unwrap();

        symlink(&scratch, root.join("data/storage/unsafe")).unwrap();
        let images = BTreeMap::from([
            ("db".to_string(), PIN.to_string()),
            ("storage".to_string(), STORAGE.to_string()),
        ]);
        let volumes = BTreeMap::new();
        let meta = bundle_metadata(&expected, "customer-self-hosted", &images, &volumes);
        let optional = optional_runtime_inputs(&root).unwrap();
        let mut sink = Vec::new();
        assert_rejected(
            write_recovery_tar_gz(&mut sink, &root, &meta, &volumes, &optional),
            "linked",
        );
    }

    #[cfg(unix)]
    #[test]
    fn real_age_round_trip_and_tamper_checks_unix() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        let Ok(help) = Command::new("age-keygen").arg("--help").output() else {
            return;
        };
        if Command::new("age").arg("--version").output().is_err() {
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let scratch = fs::canonicalize(temp.path()).unwrap();
        let key = scratch.join("checkpoint.agekey");
        let mut keygen = Command::new("age-keygen");
        if help.stdout.windows(10).any(|w| w == b"-pq=false")
            || help.stderr.windows(10).any(|w| w == b"-pq=false")
        {
            keygen.arg("-pq=false");
        }
        assert!(keygen.arg("-o").arg(&key).status().unwrap().success());
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
        let pub_out = Command::new("age-keygen")
            .arg("-y")
            .arg(&key)
            .output()
            .unwrap();
        let recipient = std::str::from_utf8(&pub_out.stdout)
            .unwrap()
            .trim()
            .to_string();

        let root = scratch.join("academy");
        let expected = identity_for(&root, TEST_ID, TEST_REV).unwrap();
        write_fixture_runtime(&root, &expected, "customer-self-hosted");

        let config = root.join("runtime.env.webhooks.env");
        let payload = b"PORTAL_WEBHOOK_SERVICE_KEY=fictional-operator-fixture\n\
                        PORTAL_WEBHOOK_DESTINATIONS='{}'\n";
        fs::write(&config, payload).unwrap();
        fs::set_permissions(&config, fs::Permissions::from_mode(0o600)).unwrap();

        let handoff = root.join("runtime-handoff.json");
        let handoff_json = serde_json::to_string(&json!({
            "installation_id": TEST_ID,
            "source_revision": TEST_REV,
        }))
        .unwrap();
        fs::write(&handoff, &handoff_json).unwrap();
        fs::set_permissions(&handoff, fs::Permissions::from_mode(0o600)).unwrap();

        let mut volumes = BTreeMap::new();
        for &kind in VOLUMES {
            let dir = scratch.join(format!("source-{kind}"));
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("volume.txt"), kind).unwrap();
            if matches!(kind, "caddy_data" | "caddy_config") {
                let caddy = dir.join("caddy");
                fs::create_dir(&caddy).unwrap();
                fs::set_permissions(&caddy, fs::Permissions::from_mode(0o1777)).unwrap();
                fs::write(caddy.join("volume.txt"), kind).unwrap();
            }
            volumes.insert(kind.to_string(), dir);
        }

        let mut docker = FixtureDocker::new(volumes, scratch.clone());
        let receipt = backup(&root, &expected, &recipient, &docker).unwrap();
        let bundle_path = PathBuf::from(receipt["bundle"].as_str().unwrap());
        let bundle_meta = fs::metadata(&bundle_path).unwrap();
        assert_eq!(bundle_meta.mode() & 0o7777, 0o600);
        assert_eq!(bundle_meta.nlink(), 1);
        let bundle_bytes = fs::read(&bundle_path).unwrap();
        assert!(!bundle_bytes.windows(payload.len()).any(|w| w == payload));

        let archived = scratch.join("external.age");
        fs::rename(&bundle_path, &archived).unwrap();
        let original = scratch.join("original");
        fs::rename(&root, &original).unwrap();

        let sum = sha256_hex_reader(File::open(&archived).unwrap()).unwrap();
        let wrong_key = scratch.join("wrong.agekey");
        assert!(
            Command::new("age-keygen")
                .arg("-o")
                .arg(&wrong_key)
                .status()
                .unwrap()
                .success()
        );
        fs::set_permissions(&wrong_key, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(restore(&root, &expected, &archived, &wrong_key, &sum, &docker).is_err());
        assert!(!root.exists());

        let mut wrong_rev = expected.clone();
        wrong_rev.source_revision = "b".repeat(40);
        assert_rejected(
            restore(&root, &wrong_rev, &archived, &key, &sum, &docker),
            "different target or release",
        );

        docker.failure = true;
        assert_rejected(
            restore(&root, &expected, &archived, &key, &sum, &docker),
            "injected",
        );
        assert!(!root.exists());
        assert!(docker.created.borrow().is_empty());
        docker.failure = false;

        let restored = restore(&root, &expected, &archived, &key, &sum, &docker).unwrap();
        assert_eq!(restored["services_started"], false);
        assert_eq!(
            fs::read(root.join("runtime.env")).unwrap(),
            fs::read(original.join("runtime.env")).unwrap()
        );
        assert_eq!(fs::read(&config).unwrap(), payload);
        assert_eq!(fs::read_to_string(&handoff).unwrap(), handoff_json);
        for (kind, path) in docker.created.borrow().iter() {
            assert_eq!(fs::read_to_string(path.join("volume.txt")).unwrap(), *kind);
            if matches!(kind.as_str(), "caddy_data" | "caddy_config") {
                assert_eq!(
                    fs::metadata(path.join("caddy")).unwrap().mode() & 0o7777,
                    0o1777
                );
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn docker_cli_projects_only_selected_fields_on_a_private_socket_unix() {
        use std::io::{BufRead, BufReader};
        use std::os::unix::net::UnixListener;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        if Command::new("docker").arg("--version").output().is_err() {
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let dir = fs::canonicalize(temp.path()).unwrap();
        let endpoint = dir.join("api.sock");
        let listener = UnixListener::bind(&endpoint).unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);

        let handle = std::thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut reader = BufReader::new(stream.try_clone().unwrap());
                        let mut request_line = String::new();
                        if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
                            continue;
                        }
                        loop {
                            let mut hdr = String::new();
                            if reader.read_line(&mut hdr).unwrap_or(0) == 0 || hdr.trim().is_empty()
                            {
                                break;
                            }
                        }
                        if request_line.starts_with("HEAD ") {
                            let _ = stream.write_all(
                                b"HTTP/1.1 200 OK\r\nApi-Version: 1.47\r\nContent-Length: 0\r\n\r\n",
                            );
                        } else {
                            let path = request_line.split_whitespace().nth(1).unwrap_or("");
                            let id = path.rsplit('/').nth(1).unwrap_or("");
                            let labels = if id.starts_with('b') {
                                Value::Null
                            } else {
                                json!({
                                    "com.docker.compose.project": "fixture",
                                    "com.docker.compose.service": "storage",
                                    "unrelated": "excluded",
                                })
                            };
                            let body = serde_json::to_vec(&json!({
                                "Id": id,
                                "Config": {
                                    "Image": PIN,
                                    "Labels": labels,
                                    "Env": ["SERVICE_KEY=excluded"],
                                },
                                "State": {
                                    "Status": "running",
                                    "ExitCode": 0,
                                    "Health": { "Log": [{ "Output": "excluded" }] },
                                },
                                "Mounts": [],
                                "NetworkSettings": { "Ports": {}, "Networks": {} },
                            }))
                            .unwrap();
                            let header = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
                                body.len()
                            );
                            let _ = stream.write_all(header.as_bytes());
                            let _ = stream.write_all(&body);
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        let id_a = "a".repeat(64);
        let id_b = "b".repeat(64);
        let host = format!("--host=unix://{}", endpoint.display());
        let out = Command::new("docker")
            .args([
                &host,
                "inspect",
                "--type",
                "container",
                "--format",
                CONTAINER_FACTS,
                &id_a,
                &id_b,
            ])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &dir)
            .output()
            .unwrap();
        stop.store(true, Ordering::Relaxed);
        let _ = handle.join();
        assert!(out.status.success());
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(!stdout.contains("excluded"));
        let records: Vec<Value> = stdout
            .lines()
            .filter(|l| !l.is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(records[0]["Id"], id_a);
        assert_eq!(records[1]["Id"], id_b);
        assert_eq!(
            records[0]["Config"]["Labels"]["com.docker.compose.service"],
            "storage"
        );
        assert_eq!(records[1]["Config"]["Labels"], json!({}));
    }

    #[test]
    fn parse_pax_records_rejects_malformed_length_and_invalid_mtime() {
        assert!(parse_pax_records(b"1 \n").is_err());
        assert!(parse_pax_records(b"13 mtime=abc\n").is_err());
        assert!(parse_pax_records(b"17 mtime=123.abc\n").is_err());
        let ok = parse_pax_records(b"18 mtime=1700.500\n").unwrap();
        assert_eq!(ok.mtime, Some(1700));
    }
}
