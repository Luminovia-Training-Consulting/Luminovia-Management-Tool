//! Local development, testing, preview, and Academy operational commands.
//!
//! Ported from:
//! - `scripts/local-env.mjs`, `scripts/local-bootstrap.mjs`, `scripts/local-credentials.mjs`
//! - `scripts/local-reset.mjs`, `scripts/local-seed.mjs`, `scripts/local-admin-recovery.mjs`
//! - `scripts/local-api-check.mjs`, `scripts/local-functions-ready.mjs`, `scripts/local-invite-check.mjs`
//! - `scripts/local-preview-admin.mjs`, `scripts/local-capture.mjs`
//! - `scripts/academy-installation.mjs`, `scripts/academy-health.mjs`

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use luminovia_backend::identifiers::UserId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::str::FromStr;
use std::time::{Duration, Instant};
use tokio::task::JoinSet;

/// Stable password for the explicitly fictional loopback test accounts only.
pub const LOCAL_TEST_DEFAULT_PASSWORD: &str = "Local!2668646243648f005c40750171d700f7ebeb732eAa9";

const SNAPSHOT_HEADING: &str = "Local test accounts verified at ";
const SUPABASE_OWNER_LABEL: &str = "com.supabase.cli.project";
const CONTAINER_NAME_PREFIX: &str = "supabase_";
const OWNER_LABEL: &str = "org.luminovia.portal";
const PURPOSE_LABEL: &str = "org.luminovia.portal.network";
const BINDING_OPTION: &str = "com.docker.network.bridge.host_binding_ipv4";

const GENERATED_RUNTIME_FILES: &[&str] = &[
    "ACCOUNTS.txt",
    "ADMIN-DEMO.txt",
    "bootstrap.json",
    "functions.env",
    "runtime.json",
    "runtime.log",
    "services.env",
    "supervisor.log",
];

const GENERATED_FILES_PREFIX: &[&str] = &[
    ".env.local",
    ".env.test.local",
    "supabase/.branches/_current_branch",
];

const SEED_LECTURER_NAMES: &[&str] = &[
    "Mara Winter",
    "Jonas Lind",
    "Lea Sommer",
    "Timo Berger",
    "Nora West",
    "Milan Roth",
    "Elisa Blum",
    "Oskar Feld",
    "Lina Stern",
    "Emil Bach",
    "Thea Berg",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectConfig {
    pub id: String,
    pub api: u16,
    pub database: u16,
    pub mail: u16,
    pub site: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RuntimeState {
    pub pid: Option<i64>,
    pub session: Option<String>,
    #[serde(rename = "projectId")]
    pub project_id: Option<String>,
    pub phase: Option<String>,
}

// ---------------------------------------------------------------------------
// Shared OS / FS / Crypto / HTTP / Docker helpers
// ---------------------------------------------------------------------------

#[cfg(unix)]
pub(crate) fn current_uid() -> u32 {
    rustix::process::getuid().as_raw()
}

#[cfg(not(unix))]
pub(crate) fn current_uid() -> u32 {
    0
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|e| format!("failed to set permissions on {}: {e}", path.display()))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> Result<(), String> {
    Ok(())
}

#[cfg(unix)]
fn open_private_new(path: &Path, mode: u32) -> Result<File, io::Error> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(mode)
        .open(path)
}

#[cfg(not(unix))]
fn open_private_new(path: &Path, _mode: u32) -> Result<File, io::Error> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

#[cfg(unix)]
fn open_nofollow_readonly(path: &Path) -> Result<File, io::Error> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(not(unix))]
fn open_nofollow_readonly(path: &Path) -> Result<File, io::Error> {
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
fn same_canonical_path(path: &Path) -> bool {
    fs::canonicalize(path).is_ok_and(|canon| canon == path)
}

#[cfg(not(unix))]
fn same_canonical_path(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_symlink())
        && fs::canonicalize(path).is_ok()
}

#[cfg(unix)]
fn check_owned_metadata(meta: &fs::Metadata, allow_root: bool, strict_private: bool) -> bool {
    use std::os::unix::fs::MetadataExt;
    let uid = current_uid();
    let owner_ok = meta.uid() == uid || (allow_root && uid == 0);
    let mode_ok = if strict_private {
        (meta.mode() & 0o077) == 0
    } else {
        true
    };
    owner_ok && mode_ok
}

#[cfg(not(unix))]
fn check_owned_metadata(_meta: &fs::Metadata, _allow_root: bool, _strict_private: bool) -> bool {
    true
}

#[cfg(unix)]
fn check_regular_owned_single_link(meta: &fs::Metadata, strict_private: bool) -> bool {
    use std::os::unix::fs::MetadataExt;
    let uid = current_uid();
    meta.is_file()
        && meta.uid() == uid
        && meta.nlink() == 1
        && (!strict_private || (meta.mode() & 0o077) == 0)
}

#[cfg(not(unix))]
fn check_regular_owned_single_link(meta: &fs::Metadata, _strict_private: bool) -> bool {
    meta.is_file()
}

#[cfg(unix)]
fn metadata_identity(meta: &fs::Metadata) -> (u64, u64, i64, i64) {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino(), meta.mtime_nsec(), meta.ctime_nsec())
}

#[cfg(not(unix))]
fn metadata_identity(meta: &fs::Metadata) -> (u64, u64, i64, i64) {
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    (meta.len(), 0, modified, modified)
}

pub fn private_directory(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path)
        .map_err(|e| format!("failed to create directory {}: {e}", path.display()))?;
    set_mode(path, 0o700)
}

pub fn private_write(path: &Path, content: &str) -> Result<(), String> {
    if let Ok(existing) = fs::read_to_string(path)
        && existing == content
    {
        set_mode(path, 0o600)?;
        return Ok(());
    }
    let tmp = PathBuf::from(format!("{}.{}.tmp", path.display(), std::process::id()));
    let _ = fs::remove_file(&tmp);
    {
        let mut file = open_private_new(&tmp, 0o600)
            .map_err(|e| format!("failed to create temporary file {}: {e}", tmp.display()))?;
        file.write_all(content.as_bytes())
            .map_err(|e| format!("failed to write {}: {e}", tmp.display()))?;
    }
    fs::rename(&tmp, path).map_err(|e| format!("failed to replace {}: {e}", path.display()))?;
    set_mode(path, 0o600)
}

pub fn read_env_file(path: &Path) -> BTreeMap<String, String> {
    let Ok(content) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    parse_env_str(&content)
}

pub fn parse_env_str(content: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for raw_line in content.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.to_owned(), v.to_owned());
        }
    }
    map
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn random_hex(num_bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; num_bytes];
    getrandom::fill(&mut buf).map_err(|e| format!("random generation failed: {e}"))?;
    let mut out = String::with_capacity(num_bytes * 2);
    for byte in buf {
        out.push_str(&format!("{byte:02x}"));
    }
    Ok(out)
}

pub fn new_uuid_v4() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| format!("random generation failed: {e}"))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(UserId::from_bytes(bytes).to_string())
}

fn is_hex_str(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_valid_uuid(s: &str) -> bool {
    UserId::from_str(s).is_ok()
}

pub fn local_url(value: &str, label: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(value)
        .map_err(|_| format!("{label} must be a credential-free loopback HTTP URL."))?;
    let host_ok = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if url.scheme() != "http" || !host_ok || !url.username().is_empty() || url.password().is_some()
    {
        return Err(format!(
            "{label} must be a credential-free loopback HTTP URL."
        ));
    }
    Ok(url)
}

fn is_loopback_url_any_http(value: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(value) else {
        return false;
    };
    matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
}

fn build_http_client(timeout: Duration) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .build()
        .map_err(|e| format!("failed to build HTTP client: {e}"))
}

fn supabase_bin(checkout: &Path) -> PathBuf {
    #[cfg(windows)]
    let candidate = checkout.join("node_modules/.bin/supabase.exe");
    #[cfg(not(windows))]
    let candidate = checkout.join("node_modules/.bin/supabase");
    if candidate.exists() {
        return candidate;
    }
    let fallback = checkout.join("node_modules/.bin/supabase");
    if fallback.exists() {
        fallback
    } else {
        PathBuf::from("supabase")
    }
}

pub fn clean_environment() -> Vec<(String, String)> {
    const STRIP_PREFIXES: &[&str] = &[
        "SUPABASE_",
        "VITE_",
        "E2E_",
        "PORTAL_",
        "S3_",
        "AWS_",
        "SMTP_",
        "OPENAI_",
        "RESEND_",
    ];
    std::env::vars()
        .filter(|(k, v)| {
            (k == "SUPABASE_USE_SLIM_IMAGES" && v == "1")
                || (!STRIP_PREFIXES.iter().any(|p| k.starts_with(p))
                    && k != "DATABASE_URL"
                    && k != "PGPASSWORD")
        })
        .collect()
}

pub fn project_config(checkout: &Path) -> Result<ProjectConfig, String> {
    let path = checkout.join("supabase/config.toml");
    let text =
        fs::read_to_string(&path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let mut section = String::new();
    let mut id: Option<String> = None;
    let mut api: Option<u16> = None;
    let mut database: Option<u16> = None;
    let mut mail: Option<u16> = None;
    let mut site: Option<String> = None;

    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_owned();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if section.is_empty() && key == "project_id" {
            id = Some(val.trim_matches('"').to_owned());
        } else if section == "api" && key == "port" {
            api = val.parse::<u16>().ok();
        } else if section == "db" && key == "port" {
            database = val.parse::<u16>().ok();
        } else if section == "local_smtp" && key == "port" {
            mail = val.parse::<u16>().ok();
        } else if section == "auth" && key == "site_url" {
            site = Some(val.trim_matches('"').to_owned());
        }
    }

    Ok(ProjectConfig {
        id: id.ok_or_else(|| "supabase/config.toml missing project_id".to_owned())?,
        api: api.ok_or_else(|| "supabase/config.toml missing [api].port".to_owned())?,
        database: database.ok_or_else(|| "supabase/config.toml missing [db].port".to_owned())?,
        mail: mail.ok_or_else(|| "supabase/config.toml missing [local_smtp].port".to_owned())?,
        site: site.ok_or_else(|| "supabase/config.toml missing [auth].site_url".to_owned())?,
    })
}

pub fn read_state(checkout: &Path) -> Option<RuntimeState> {
    let raw = fs::read_to_string(checkout.join(".local/runtime.json")).ok()?;
    serde_json::from_str(&raw).ok()
}

#[cfg(unix)]
pub fn process_is_ours(state: &RuntimeState, checkout: &Path) -> bool {
    let Some(pid_i64) = state.pid else {
        return false;
    };
    let Some(session) = state.session.as_deref() else {
        return false;
    };
    if pid_i64 <= 1 || pid_i64 > i32::MAX as i64 {
        return false;
    }
    let Some(pid) = rustix::process::Pid::from_raw(pid_i64 as i32) else {
        return false;
    };
    if rustix::process::test_kill_process(pid).is_err() {
        return false;
    }
    let supervisor_path = checkout.join("scripts/runtime-supervisor.mjs");
    let supervisor_str = supervisor_path.to_string_lossy();
    let cmd = if cfg!(target_os = "linux") {
        fs::read(format!("/proc/{pid_i64}/cmdline"))
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    } else {
        Command::new("ps")
            .args(["-p", &pid_i64.to_string(), "-o", "args="])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    cmd.is_some_and(|c| c.contains(supervisor_str.as_ref()) && c.contains(session))
}

#[cfg(not(unix))]
pub fn process_is_ours(state: &RuntimeState, _checkout: &Path) -> bool {
    state.pid.is_some_and(|p| p > 1) && state.session.is_some()
}

fn require_legacy_startup() -> Result<(), String> {
    if std::env::var("PORTAL_RUST_STORAGE_ONLY")
        .as_deref()
        .unwrap_or("0")
        != "0"
    {
        return Err(
            "This local Supabase launcher requires legacy mode. Use the native host with Rust workers for storage-only mode."
                .to_owned(),
        );
    }
    Ok(())
}

fn run_command_capture(
    program: &Path,
    args: &[&str],
    cwd: Option<&Path>,
    env: Option<&[(String, String)]>,
    stdin_bytes: Option<&[u8]>,
) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    if let Some(env_vars) = env {
        cmd.env_clear();
        for (k, v) in env_vars {
            cmd.env(k, v);
        }
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start program {}: {e}", program.display()))?;
    if let Some(input) = stdin_bytes
        && let Some(mut pipe) = child.stdin.take()
    {
        pipe.write_all(input)
            .map_err(|e| format!("failed to write stdin to {}: {e}", program.display()))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("failed waiting for {}: {e}", program.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        return Err(format!(
            "{} {} failed ({:?}): {}",
            program.display(),
            args.iter().take(3).copied().collect::<Vec<_>>().join(" "),
            output.status.code(),
            if stderr.trim().is_empty() {
                stdout.trim()
            } else {
                stderr.trim()
            }
        ));
    }
    Ok(stdout)
}

fn docker_with_host(docker_host: Option<&str>, args: &[&str]) -> Result<String, String> {
    let mut env = clean_environment();
    env.retain(|(k, _)| k != "DOCKER_CONTEXT");
    if let Some(host) = docker_host {
        env.retain(|(k, _)| k != "DOCKER_HOST");
        env.push(("DOCKER_HOST".to_owned(), host.to_owned()));
    }
    run_command_capture(Path::new("docker"), args, None, Some(&env), None)
}

pub fn assert_local_docker(start_service: bool) -> Result<String, String> {
    let docker_context = std::env::var("DOCKER_CONTEXT")
        .ok()
        .filter(|s| !s.is_empty());
    let docker_host_env = std::env::var("DOCKER_HOST").ok().filter(|s| !s.is_empty());

    let host = if docker_context.is_none()
        && let Some(h) = docker_host_env
    {
        h
    } else {
        let mut args = vec!["context", "inspect"];
        if let Some(ref ctx) = docker_context {
            args.push(ctx);
        }
        args.extend(["--format", "{{.Endpoints.docker.Host}}"]);
        run_command_capture(
            Path::new("docker"),
            &args,
            None,
            Some(&clean_environment()),
            None,
        )?
        .trim()
        .to_owned()
    };

    if !host.starts_with("unix://") && !host.starts_with("npipe://") {
        let url = reqwest::Url::parse(&host)
            .map_err(|_| "Docker context is not a supported local endpoint.".to_owned())?;
        let proto_ok = matches!(url.scheme(), "tcp" | "http" | "https");
        let host_ok = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        if !proto_ok || !host_ok {
            return Err(
                "This local launcher refuses a remote Docker context. Select a local Docker Engine first."
                    .to_owned(),
            );
        }
    }

    let probe = || docker_with_host(Some(&host), &["info", "--format", "{{.ServerVersion}}"]);

    if let Err(err) = probe() {
        if !start_service {
            return Err(err);
        }
        if err.to_ascii_lowercase().contains("permission denied") {
            return Err(
                "Docker socket access was denied. Run docker info as your regular user and fix Docker access before retrying ./portal start."
                    .to_owned(),
            );
        }
        #[cfg(unix)]
        {
            let default_socket = matches!(
                host.as_str(),
                "unix:///var/run/docker.sock" | "unix:///run/docker.sock"
            );
            let lower = err.to_ascii_lowercase();
            if !default_socket
                || (!lower.contains("cannot connect")
                    && !lower.contains("connection refused")
                    && !lower.contains("no such file"))
            {
                return Err(
                    "The selected local Docker Engine is unavailable. Start it or check your Docker context with docker context ls and docker info."
                        .to_owned(),
                );
            }
            println!("Docker is stopped or unavailable. Starting the local docker.service …");
            let _ = Command::new("systemctl")
                .args(["--no-ask-password", "start", "docker.service"])
                .status();
            if let Err(retry_err) = probe() {
                return Err(format!(
                    "The local Docker Engine is unavailable: {retry_err}"
                ));
            }
        }
        #[cfg(not(unix))]
        {
            return Err(format!(
                "The selected local Docker Engine is unavailable: {err}"
            ));
        }
    }

    Ok(host)
}

pub fn network_name(project: &str) -> Result<String, String> {
    let valid = !project.is_empty()
        && project.len() <= 101
        && project
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && project
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !valid {
        return Err("A safe local project ID is required for the Docker network.".to_owned());
    }
    Ok(format!("portal_network_{project}"))
}

fn assert_network_definition(network: &Value, project: &str) -> Result<(), String> {
    let expected_name = network_name(project)?;
    let name_ok = network.get("Name").and_then(Value::as_str) == Some(expected_name.as_str());
    let labels = network.get("Labels").and_then(Value::as_object);
    let owner_ok = labels
        .and_then(|l| l.get(OWNER_LABEL))
        .and_then(Value::as_str)
        == Some(project);
    let purpose_ok = labels
        .and_then(|l| l.get(PURPOSE_LABEL))
        .and_then(Value::as_str)
        == Some("loopback-v1");
    if !name_ok || !owner_ok || !purpose_ok {
        return Err("Refusing to change an unowned Docker network.".to_owned());
    }
    let driver_ok = network.get("Driver").and_then(Value::as_str) == Some("bridge");
    let binding_ok = network
        .get("Options")
        .and_then(|o| o.get(BINDING_OPTION))
        .and_then(Value::as_str)
        == Some("127.0.0.1");
    let ipv6_disabled = !network
        .get("EnableIPv6")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !driver_ok || !binding_ok || !ipv6_disabled {
        return Err(
            "The owned Docker network must bind published ports to loopback only.".to_owned(),
        );
    }
    Ok(())
}

fn assert_container_bindings(container: &Value, project: &str) -> Result<(), String> {
    let owner_ok = container
        .get("Labels")
        .and_then(|l| l.get(SUPABASE_OWNER_LABEL))
        .and_then(Value::as_str)
        == Some(project);
    if !owner_ok {
        return Err("Refusing to inspect an unowned local service.".to_owned());
    }
    let name = container
        .get("Name")
        .and_then(Value::as_str)
        .unwrap_or("<unknown>");
    let expected_network = network_name(project)?;
    let networks = container.get("Networks").and_then(Value::as_object);
    let net_ok = networks.is_some_and(|map| {
        map.len() == 1 && map.keys().next().map(String::as_str) == Some(expected_network.as_str())
    });
    if !net_ok {
        return Err(format!(
            "Local service {name} is outside its owned loopback network."
        ));
    }
    if let Some(ports) = container.get("Ports").and_then(Value::as_object) {
        for bindings_val in ports.values() {
            if let Some(bindings) = bindings_val.as_array() {
                for binding in bindings {
                    let ip = binding.get("HostIp").and_then(Value::as_str).unwrap_or("");
                    if ip != "127.0.0.1" && ip != "::1" {
                        return Err(format!(
                            "Local service {name} publishes a port outside loopback."
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

fn inspect_network(docker_host: Option<&str>, project: &str) -> Result<Option<Value>, String> {
    let net = network_name(project)?;
    let names = docker_with_host(docker_host, &["network", "ls", "--format", "{{.Name}}"])?;
    if !names.lines().any(|line| line.trim() == net) {
        return Ok(None);
    }
    let raw = docker_with_host(docker_host, &["network", "inspect", &net])?;
    let arr: Vec<Value> =
        serde_json::from_str(&raw).map_err(|e| format!("invalid docker network JSON: {e}"))?;
    Ok(arr.into_iter().next())
}

fn project_containers(docker_host: Option<&str>, project: &str) -> Result<Vec<Value>, String> {
    let filter = format!("label={SUPABASE_OWNER_LABEL}={project}");
    let out = docker_with_host(
        docker_host,
        &["ps", "--all", "--filter", &filter, "--format", "{{.ID}}"],
    )?;
    let ids: Vec<&str> = out
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let format = r#"{"Name":{{json .Name}},"Labels":{{json .Config.Labels}},"Networks":{{json .NetworkSettings.Networks}},"Ports":{{json .NetworkSettings.Ports}},"Running":{{json .State.Running}}}"#;
    let mut args = vec!["inspect", "--type", "container", "--format", format, "--"];
    args.extend(ids.iter().copied());
    let inspected = docker_with_host(docker_host, &args)?;
    let lines: Vec<&str> = inspected
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if lines.len() != ids.len() {
        return Err("Incomplete Docker container inspection.".to_owned());
    }
    lines
        .into_iter()
        .map(|l| serde_json::from_str(l).map_err(|e| format!("invalid container JSON: {e}")))
        .collect()
}

pub fn verify_loopback_bindings(
    docker_host: Option<&str>,
    project: &str,
    edge: bool,
) -> Result<(), String> {
    let network = inspect_network(docker_host, project)?
        .ok_or_else(|| "The owned Docker network is missing.".to_owned())?;
    assert_network_definition(&network, project)?;
    let containers = project_containers(docker_host, project)?;
    for container in &containers {
        if container.get("Running").and_then(Value::as_bool) == Some(true) {
            assert_container_bindings(container, project)?;
        }
    }
    let mut required = vec!["db", "kong"];
    if edge {
        required.push("edge_runtime");
    }
    for service in required {
        let expected_name = format!("/supabase_{service}_{project}");
        let running = containers.iter().any(|c| {
            c.get("Running").and_then(Value::as_bool) == Some(true)
                && c.get("Name").and_then(Value::as_str) == Some(expected_name.as_str())
        });
        if !running {
            return Err(format!("Expected local service {service} is not running."));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// --local-bootstrap
// ---------------------------------------------------------------------------

/// Retain a saved password; only choose the local default for a verified empty Auth instance.
pub fn local_bootstrap_password(
    saved_password: Option<&str>,
    account_count: usize,
) -> Option<String> {
    if account_count == 0 {
        return Some(LOCAL_TEST_DEFAULT_PASSWORD.to_owned());
    }
    saved_password.filter(|s| !s.is_empty()).map(str::to_owned)
}

pub async fn ensure_local_accounts<F, Fut>(
    api_url: &str,
    service_role_key: &str,
    project_id: &str,
    marker_path: &Path,
    mut seed: F,
) -> Result<(bool, bool), String>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let client = build_http_client(Duration::from_secs(10))?;
    let res = client
        .get(format!("{api_url}/auth/v1/admin/users?page=1&per_page=1"))
        .header("apikey", service_role_key)
        .header("Authorization", format!("Bearer {service_role_key}"))
        .send()
        .await
        .map_err(|e| format!("Could not check local accounts: {e}"))?;
    if !res.status().is_success() {
        return Err("Could not check local accounts.".to_owned());
    }
    let body: Value = res
        .json()
        .await
        .map_err(|_| "Could not check local accounts.".to_owned())?;
    let count = body
        .get("users")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let existing_data_preserved = count > 0;
    if !existing_data_preserved {
        println!("Initialising eleven fictional lecturers and local sample data …");
        seed().await?;
    }
    let receipt = json!({
        "projectId": project_id,
        "createdAt": Timestamp::now().to_string(),
        "existingDataPreserved": existing_data_preserved,
    });
    if let Some(parent) = marker_path.parent() {
        private_directory(parent)?;
    }
    private_write(marker_path, &format!("{receipt}\n"))?;
    Ok((!existing_data_preserved, existing_data_preserved))
}

pub async fn run_local_bootstrap(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --local-bootstrap [--check-only] [--marker <PATH>]");
        return ExitCode::SUCCESS;
    }

    let mut check_only = false;
    let mut marker: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--check-only" => check_only = true,
            "--marker" => {
                i += 1;
                let Some(val) = args.get(i) else {
                    eprintln!("--marker requires a path");
                    return ExitCode::FAILURE;
                };
                marker = Some(PathBuf::from(val));
            }
            other => {
                eprintln!("unknown --local-bootstrap option: {other}");
                return ExitCode::FAILURE;
            }
        }
        i += 1;
    }

    let checkout = match std::env::current_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("failed to read cwd: {e}");
            return ExitCode::FAILURE;
        }
    };
    let env = read_env_file(&checkout.join(".env.test.local"));
    let Some(api_url) = env.get("SUPABASE_URL") else {
        eprintln!("Missing SUPABASE_URL in .env.test.local");
        return ExitCode::FAILURE;
    };
    let Some(service_key) = env.get("SUPABASE_SERVICE_ROLE_KEY") else {
        eprintln!("Missing SUPABASE_SERVICE_ROLE_KEY in .env.test.local");
        return ExitCode::FAILURE;
    };
    if let Err(err) = local_url(api_url, "Supabase URL") {
        eprintln!("{err}");
        return ExitCode::FAILURE;
    }
    let config = match project_config(&checkout) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let marker_path = marker.unwrap_or_else(|| checkout.join(".local/bootstrap.json"));
    let checkout_clone = checkout.clone();
    match ensure_local_accounts(api_url, service_key, &config.id, &marker_path, || async {
        if check_only {
            return Ok(());
        }
        seed_local_stack(&checkout_clone).await
    })
    .await
    {
        Ok((seeded, existing_data_preserved)) => {
            println!(
                "{}",
                json!({
                    "seeded": seeded,
                    "existingDataPreserved": existing_data_preserved,
                })
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

// ---------------------------------------------------------------------------
// --local-env
// ---------------------------------------------------------------------------

pub async fn run_local_env(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --local-env");
        return ExitCode::SUCCESS;
    }
    match local_env_impl().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn local_env_impl() -> Result<(), String> {
    let checkout = std::env::current_dir().map_err(|e| format!("cwd error: {e}"))?;
    let supa = supabase_bin(&checkout);
    let raw = run_command_capture(
        &supa,
        &["status", "-o", "json"],
        Some(&checkout),
        None,
        None,
    )?;
    let start = raw
        .find('{')
        .ok_or_else(|| "Local Supabase status output contained no JSON.".to_owned())?;
    let status: Value = serde_json::from_str(&raw[start..])
        .map_err(|e| format!("Invalid Supabase status JSON: {e}"))?;

    let api_url = status
        .get("API_URL")
        .or_else(|| status.get("api").and_then(|a| a.get("url")))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Local Supabase status lacks required credentials.".to_owned())?;
    let anon_key = status
        .get("ANON_KEY")
        .or_else(|| status.get("api").and_then(|a| a.get("anon_key")))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Local Supabase status lacks required credentials.".to_owned())?;
    let publishable_key = status
        .get("PUBLISHABLE_KEY")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(anon_key);
    let service_key = status
        .get("SERVICE_ROLE_KEY")
        .or_else(|| status.get("api").and_then(|a| a.get("service_role_key")))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Local Supabase status lacks required credentials.".to_owned())?;
    let db_url = status
        .get("DB_URL")
        .or_else(|| status.get("db").and_then(|d| d.get("url")))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Local Supabase status lacks required credentials.".to_owned())?;

    let config = project_config(&checkout)?;
    let parsed_api = reqwest::Url::parse(api_url)
        .map_err(|_| "Refusing environment generation for another or remote Supabase project.")?;
    let parsed_db = reqwest::Url::parse(db_url)
        .map_err(|_| "Refusing environment generation for another or remote Supabase project.")?;
    let allowed_host =
        |u: &reqwest::Url| matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if !allowed_host(&parsed_api)
        || !allowed_host(&parsed_db)
        || parsed_api.port_or_known_default() != Some(config.api)
        || parsed_db.port_or_known_default() != Some(config.database)
    {
        return Err(
            "Refusing environment generation for another or remote Supabase project.".to_owned(),
        );
    }

    private_directory(&checkout.join(".local"))?;
    let old = read_env_file(&checkout.join(".env.test.local"));
    if let Some(prev_url) = old.get("SUPABASE_URL")
        && !prev_url.is_empty()
        && prev_url != api_url
    {
        return Err(
            "Existing environment belongs to another local stack; resolve it explicitly before restarting."
                .to_owned(),
        );
    }

    let client = build_http_client(Duration::from_secs(10))?;
    let resp = client
        .get(format!("{api_url}/auth/v1/admin/users?page=1&per_page=1"))
        .header("apikey", service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await
        .map_err(|_| "Could not inspect local Auth initialization.".to_owned())?;
    if !resp.status().is_success() {
        return Err("Could not inspect local Auth initialization.".to_owned());
    }
    let accounts: Value = resp
        .json()
        .await
        .map_err(|_| "Could not inspect local Auth initialization.".to_owned())?;
    let count = accounts
        .get("users")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);

    let password = local_bootstrap_password(old.get("E2E_PASSWORD").map(String::as_str), count);
    private_write(
        &checkout.join(".env.local"),
        &format!("VITE_SUPABASE_URL={api_url}\nVITE_SUPABASE_PUBLISHABLE_KEY={publishable_key}\n"),
    )?;
    let test_env = [
        format!("SUPABASE_URL={api_url}"),
        format!("SUPABASE_ANON_KEY={anon_key}"),
        format!("SUPABASE_SERVICE_ROLE_KEY={service_key}"),
        format!("DATABASE_URL={db_url}"),
        "E2E_LECTURER_EMAIL=lecturer01@example.invalid".to_owned(),
        "E2E_OTHER_EMAIL=lecturer02@example.invalid".to_owned(),
        "E2E_ADMIN_EMAIL=admin@example.invalid".to_owned(),
        format!("E2E_PASSWORD={}", password.as_deref().unwrap_or("")),
        format!("E2E_MAILPIT_URL=http://127.0.0.1:{}", config.mail),
        format!("PORTAL_APP_ORIGIN={}", config.site),
    ]
    .join("\n")
        + "\n";
    private_write(&checkout.join(".env.test.local"), &test_env)?;

    let password_section = match password {
        Some(ref pw) => format!(
            "Default local test password: {pw}\nExisting password changes remain intact across restarts. No MFA factors are enabled.\n"
        ),
        None => "The previous password file is missing. Existing passwords were NOT changed. Use your known password or local Mailpit recovery.\n".to_owned(),
    };
    let accounts_txt = format!(
        "Local Luminovia test accounts – fictional and local only; do not reuse this password elsewhere.\n\nAdmin: admin@example.invalid\nPlatform lead (demo): carina@example.invalid\nClient demo: client@example.invalid\nLecturers: lecturer01@example.invalid through lecturer11@example.invalid\nParticipant: participant@example.invalid\n\n{password_section}\nMailpit: http://127.0.0.1:{}\n",
        config.mail
    );
    private_write(&checkout.join(".local/ACCOUNTS.txt"), &accounts_txt)?;
    println!(
        "Local configuration updated; existing passwords are preserved. Credentials: .local/ACCOUNTS.txt"
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// --local-credentials
// ---------------------------------------------------------------------------

pub async fn run_local_credentials(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --local-credentials");
        return ExitCode::SUCCESS;
    }
    match local_credentials_impl().await {
        Ok(out) => {
            print!("{out}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn local_credentials_impl() -> Result<String, String> {
    let checkout = std::env::current_dir().map_err(|e| format!("cwd error: {e}"))?;
    let runtime_dir = checkout.join(".local");
    let credentials_file = runtime_dir.join("ACCOUNTS.txt");
    let state = read_state(&checkout);
    let config = project_config(&checkout)?;

    let ready_and_ours = state.as_ref().is_some_and(|s| {
        process_is_ours(s, &checkout)
            && s.phase.as_deref() == Some("ready")
            && s.project_id.as_deref() == Some(config.id.as_str())
    });

    if !ready_and_ours {
        let snapshot = fs::read_to_string(&credentials_file).unwrap_or_default();
        if snapshot.starts_with(SNAPSHOT_HEADING) {
            return Ok(format!(
                "Portal stopped. Showing the last verified local credentials.\n{snapshot}"
            ));
        }
        return Err(
            "Run ./portal start, then ./portal credentials to verify the local passwords."
                .to_owned(),
        );
    }

    let env = read_env_file(&checkout.join(".env.test.local"));
    let supa_url = env
        .get("SUPABASE_URL")
        .ok_or_else(|| "The local Auth configuration does not match this portal.".to_owned())?;
    let url = local_url(supa_url, "Supabase URL")?;
    let anon_key = env
        .get("SUPABASE_ANON_KEY")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "The local Auth configuration does not match this portal.".to_owned())?;
    if url.port_or_known_default() != Some(config.api)
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("The local Auth configuration does not match this portal.".to_owned());
    }

    let docker_host = assert_local_docker(false)?;
    verify_loopback_bindings(Some(&docker_host), &config.id, false)?;

    let admin_file = runtime_dir.join("ADMIN-DEMO.txt");
    let recovered_admin = fs::read_to_string(&admin_file).ok().and_then(|text| {
        text.lines()
            .find_map(|line| line.trim_end_matches('\r').strip_prefix("Passwort: "))
            .map(str::to_owned)
    });
    let default_password = env
        .get("E2E_PASSWORD")
        .filter(|s| !s.is_empty())
        .map(String::as_str)
        .unwrap_or(LOCAL_TEST_DEFAULT_PASSWORD);

    let mut accounts: Vec<(String, String)> = vec![
        ("Admin".to_owned(), "admin".to_owned()),
        ("Platform lead".to_owned(), "carina".to_owned()),
        ("Company".to_owned(), "client".to_owned()),
    ];
    for idx in 1..=11 {
        accounts.push((format!("Lecturer {idx:02}"), format!("lecturer{idx:02}")));
    }
    accounts.push(("Participant".to_owned(), "participant".to_owned()));

    let client = build_http_client(Duration::from_secs(5))?;
    let token_url = url
        .join("/auth/v1/token?grant_type=password")
        .map_err(|e| e.to_string())?;
    let mut rows = Vec::with_capacity(accounts.len());

    for (label, name) in accounts {
        let email = format!("{name}@example.invalid");
        let password = if name == "admin" {
            recovered_admin.as_deref().unwrap_or(default_password)
        } else {
            default_password
        };
        let resp = client
            .post(token_url.clone())
            .header("apikey", anon_key)
            .header("Content-Type", "application/json")
            .json(&json!({ "email": email, "password": password }))
            .send()
            .await
            .map_err(|e| format!("Local Auth request failed: {e}"))?;
        let status = resp.status();
        let login: Value = resp.json().await.unwrap_or_default();
        if !status.is_success() {
            let err_code = login
                .get("error_code")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !matches!(
                err_code,
                "invalid_credentials" | "email_not_confirmed" | "user_banned"
            ) {
                return Err(format!(
                    "Local Auth could not verify credentials (HTTP {}).",
                    status.as_u16()
                ));
            }
            rows.push(format!(
                "{label} | {email} | Password: unavailable (use local Mailpit recovery)"
            ));
            continue;
        }
        let returned_email = login
            .get("user")
            .and_then(|u| u.get("email"))
            .and_then(Value::as_str);
        let has_token = login
            .get("access_token")
            .and_then(Value::as_str)
            .is_some_and(|t| !t.is_empty());
        if returned_email != Some(email.as_str()) || !has_token {
            return Err("Local Auth returned an unexpected identity.".to_owned());
        }
        rows.push(format!("{label} | {email} | Password: {password}"));
    }

    let output = format!(
        "{SNAPSHOT_HEADING}{} (fictional, local only).\n\n{}\n\nMailpit: http://127.0.0.1:{}\n",
        Timestamp::now(),
        rows.join("\n"),
        config.mail
    );
    private_directory(&runtime_dir)?;
    private_write(&credentials_file, &output)?;
    Ok(output)
}

// ---------------------------------------------------------------------------
// --local-reset (and shared validation helpers for admin_reset.rs)
// ---------------------------------------------------------------------------

fn is_supported_project_id(id: &str) -> bool {
    if id == "luminovia-portal" {
        return true;
    }
    id.strip_prefix("luminovia-portal-test-")
        .is_some_and(|suffix| is_hex_str(suffix, 8))
}

fn require_directory(path: &Path, optional: bool) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound && optional => Ok(()),
        Err(_) => Err(
            "Refusing to reset with a linked or unowned local configuration directory.".to_owned(),
        ),
        Ok(meta) => {
            if !meta.is_dir()
                || !check_owned_metadata(&meta, false, false)
                || !same_canonical_path(path)
            {
                return Err(
                    "Refusing to reset with a linked or unowned local configuration directory."
                        .to_owned(),
                );
            }
            Ok(())
        }
    }
}

fn read_owned_file(path: &Path) -> Result<String, String> {
    let mut file = open_nofollow_readonly(path)
        .map_err(|_| "Refusing to reset with an invalid local configuration file.".to_owned())?;
    let meta = file
        .metadata()
        .map_err(|_| "Refusing to reset with an invalid local configuration file.".to_owned())?;
    if !check_regular_owned_single_link(&meta, false) || meta.len() > 64 * 1024 {
        return Err("Refusing to reset with an invalid local configuration file.".to_owned());
    }
    let mut content = String::new();
    file.read_to_string(&mut content)
        .map_err(|_| "Refusing to reset with an invalid local configuration file.".to_owned())?;
    Ok(content)
}

fn check_generated_environment(checkout: &Path, config: &ProjectConfig) -> Result<(), String> {
    for (file, api_key) in [
        (".env.local", "VITE_SUPABASE_URL"),
        (".env.test.local", "SUPABASE_URL"),
    ] {
        let path = checkout.join(file);
        if fs::symlink_metadata(&path).is_err() {
            continue;
        }
        let env = parse_env_str(&read_owned_file(&path)?);
        let api_val = env.get(api_key).map(String::as_str).unwrap_or("");
        let api = local_url(api_val, "Generated Supabase URL")?;
        if api.port_or_known_default() != Some(config.api)
            || api.path() != "/"
            || api.query().is_some()
            || api.fragment().is_some()
        {
            return Err(
                "The generated environment belongs to another Supabase project.".to_owned(),
            );
        }
        if file == ".env.test.local" {
            let db_raw = env.get("DATABASE_URL").map(String::as_str).unwrap_or("");
            let db = reqwest::Url::parse(db_raw).map_err(|_| {
                "The generated database address belongs to another Supabase project.".to_owned()
            })?;
            let host_ok = matches!(db.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
            if !matches!(db.scheme(), "postgres" | "postgresql")
                || !host_ok
                || db.port_or_known_default() != Some(config.database)
            {
                return Err(
                    "The generated database address belongs to another Supabase project."
                        .to_owned(),
                );
            }
        }
    }
    Ok(())
}

/// Before acquiring the ordinary lifecycle lock, reject any unsafe checkout or link.
pub fn local_reset_target(checkout: &Path) -> Result<ProjectConfig, String> {
    require_directory(checkout, false)?;
    let definition = checkout.join("supabase");
    require_directory(&definition, false)?;
    require_directory(&definition.join(".temp"), true)?;
    require_directory(&definition.join(".branches"), true)?;
    require_directory(&checkout.join(".local"), true)?;

    if fs::symlink_metadata(definition.join(".temp/project-ref")).is_ok() {
        return Err("Reset is available for unlinked local projects only.".to_owned());
    }

    let mut generated_paths: Vec<String> = GENERATED_FILES_PREFIX
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    for f in GENERATED_RUNTIME_FILES {
        generated_paths.push(format!(".local/{f}"));
    }
    for name in &generated_paths {
        let p = checkout.join(name);
        if let Ok(meta) = fs::symlink_metadata(&p)
            && !check_regular_owned_single_link(&meta, false)
        {
            return Err("A generated reset path is not an owned regular file.".to_owned());
        }
    }

    let _ = read_owned_file(&definition.join("config.toml"))?;
    let config = project_config(checkout)?;
    if !is_supported_project_id(&config.id)
        || config.api == 0
        || config.database == 0
        || config.mail == 0
    {
        return Err("Reset requires a supported local portal development project.".to_owned());
    }
    let _ = local_url(&config.site, "Portal URL")?;
    check_generated_environment(checkout, &config)?;
    Ok(config)
}

/// Reads `.local/browser-reset.json` returning its completion state if owned and valid.
pub fn read_local_reset_receipt(checkout: &Path, project: &str) -> Option<String> {
    let dir = checkout.join(".local");
    require_directory(&dir, false).ok()?;
    let raw = read_owned_file(&dir.join("browser-reset.json")).ok()?;
    let receipt: Value = serde_json::from_str(&raw).ok()?;
    if receipt.get("project").and_then(Value::as_str) != Some(project) {
        return None;
    }
    let state = receipt.get("state").and_then(Value::as_str)?;
    if matches!(state, "running" | "complete" | "failed") {
        Some(state.to_owned())
    } else {
        None
    }
}

#[cfg(unix)]
pub fn assert_reset_docker_host(host: &str, user: u32) -> Result<(), String> {
    let user_sock = format!("unix:///run/user/{user}/docker.sock");
    if matches!(
        host,
        "unix:///var/run/docker.sock" | "unix:///run/docker.sock"
    ) || host == user_sock
    {
        Ok(())
    } else {
        Err("Local reset requires a standard local Docker Engine Unix socket.".to_owned())
    }
}

#[cfg(not(unix))]
pub fn assert_reset_docker_host(host: &str, _user: u32) -> Result<(), String> {
    if host.starts_with("npipe://") || is_loopback_url_any_http(host) {
        Ok(())
    } else {
        Err("Local reset requires a standard local Docker Engine socket.".to_owned())
    }
}

fn confirm_local_reset(args: &[String], project: &str) -> Result<(), String> {
    if !args.is_empty() {
        if args.len() == 2 && args[0] == "--confirm" && args[1] == project {
            return Ok(());
        }
        return Err(format!(
            "Use ./portal reset or ./portal reset --confirm {project}."
        ));
    }
    if !io::IsTerminal::is_terminal(&io::stdin()) {
        return Err(format!(
            "Confirmation required. Use ./portal reset --confirm {project}."
        ));
    }
    let phrase = format!("RESET {project}");
    print!(
        "Permanently erase local project {project}, including database, accounts, uploads and local mail, and leave the portal stopped?\nType {phrase} to proceed: "
    );
    let _ = io::stdout().flush();
    let mut answer = String::new();
    io::stdin()
        .lock()
        .read_line(&mut answer)
        .map_err(|_| "Local reset cancelled.".to_owned())?;
    if answer.trim_end_matches(['\r', '\n']) != phrase {
        return Err("Local reset cancelled.".to_owned());
    }
    Ok(())
}

struct ResetInventory {
    volumes: Vec<String>,
    containers: usize,
}

fn reset_inventory(
    docker_host: &str,
    project: &str,
    may_stop_running: bool,
) -> Result<ResetInventory, String> {
    let suffix = format!("_{project}");
    let belongs = |name: &str| name.starts_with(CONTAINER_NAME_PREFIX) && name.ends_with(&suffix);

    let candidates_raw = docker_with_host(
        Some(docker_host),
        &[
            "container",
            "ls",
            "--all",
            "--no-trunc",
            "--format",
            "{{.ID}} {{.Names}}",
        ],
    )?;
    let filter = format!("label={SUPABASE_OWNER_LABEL}={project}");
    let labelled_raw = docker_with_host(
        Some(docker_host),
        &[
            "container",
            "ls",
            "--all",
            "--no-trunc",
            "--filter",
            &filter,
            "--format",
            "{{.ID}}",
        ],
    )?;
    let labelled: HashSet<&str> = labelled_raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    let mut owned: HashSet<String> = HashSet::new();
    let inspect_fmt = r#"{"Name":{{json .Name}},"Labels":{{json .Config.Labels}},"Networks":{{json .NetworkSettings.Networks}},"Ports":{{json .NetworkSettings.Ports}},"Running":{{json .State.Running}}}"#;

    for line in candidates_raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let Some((id, name)) = line.split_once(' ') else {
            continue;
        };
        if !(labelled.contains(id) || belongs(name)) {
            continue;
        }
        if !(belongs(name) && labelled.contains(id)) {
            return Err(
                "An unexpected container shares the selected local project namespace.".to_owned(),
            );
        }
        let actual_raw = docker_with_host(
            Some(docker_host),
            &["container", "inspect", "--format", inspect_fmt, id],
        )?;
        let actual: Value = serde_json::from_str(&actual_raw)
            .map_err(|e| format!("invalid container inspect JSON: {e}"))?;
        if actual
            .get("Labels")
            .and_then(|l| l.get(SUPABASE_OWNER_LABEL))
            .and_then(Value::as_str)
            != Some(project)
        {
            return Err("Refusing to reset an unowned Docker service.".to_owned());
        }
        if actual.get("Running").and_then(Value::as_bool) == Some(true) {
            if !may_stop_running {
                return Err(
                    "Stop the running project from its owning portal checkout before resetting it."
                        .to_owned(),
                );
            }
            assert_container_bindings(&actual, project)?;
        }
        owned.insert(id.to_owned());
    }

    if let Some(net) = inspect_network(Some(docker_host), project)? {
        assert_network_definition(&net, project)?;
        if let Some(containers_map) = net.get("Containers").and_then(Value::as_object)
            && containers_map.keys().any(|id| !owned.contains(id))
        {
            return Err("An unrelated container is using the local portal network.".to_owned());
        }
    }

    let mut volumes = Vec::new();
    let vol_raw = docker_with_host(
        Some(docker_host),
        &["volume", "ls", "--format", "{{json .}}"],
    )?;
    for line in vol_raw.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let entry: Value =
            serde_json::from_str(line).map_err(|e| format!("invalid volume ls JSON: {e}"))?;
        let name = entry
            .get("Name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let reported = entry.get("Labels").and_then(Value::as_str).unwrap_or("");
        let expected_tag = format!("{SUPABASE_OWNER_LABEL}={project}");
        if !(belongs(&name) || reported.split(',').any(|t| t == expected_tag)) {
            continue;
        }
        let inspected_raw = docker_with_host(Some(docker_host), &["volume", "inspect", &name])?;
        let inspected: Vec<Value> = serde_json::from_str(&inspected_raw)
            .map_err(|e| format!("invalid volume inspect JSON: {e}"))?;
        let vol = inspected
            .into_iter()
            .next()
            .ok_or_else(|| "missing volume inspect result".to_owned())?;
        let labels = vol.get("Labels").and_then(Value::as_object);
        let owner_match = labels
            .and_then(|l| l.get(SUPABASE_OWNER_LABEL))
            .and_then(Value::as_str)
            == Some(project);
        let compose_match = labels
            .and_then(|l| l.get("com.docker.compose.project"))
            .and_then(Value::as_str)
            .is_none_or(|v| v == project);
        let options_empty = vol
            .get("Options")
            .and_then(Value::as_object)
            .is_none_or(serde_json::Map::is_empty);

        if !(belongs(&name) && owner_match && compose_match)
            || vol.get("Name").and_then(Value::as_str) != Some(name.as_str())
            || vol.get("Driver").and_then(Value::as_str) != Some("local")
            || vol.get("Scope").and_then(Value::as_str) != Some("local")
            || !options_empty
        {
            return Err("Refusing to delete a foreign or nonstandard Docker volume.".to_owned());
        }

        let vol_filter = format!("volume={name}");
        let holders_raw = docker_with_host(
            Some(docker_host),
            &[
                "container",
                "ls",
                "--all",
                "--no-trunc",
                "--filter",
                &vol_filter,
                "--format",
                "{{.ID}}",
            ],
        )?;
        if holders_raw
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .any(|id| !owned.contains(id))
        {
            return Err("An unrelated container is using a local portal volume.".to_owned());
        }
        volumes.push(name);
    }

    Ok(ResetInventory {
        volumes,
        containers: owned.len(),
    })
}

fn clear_generated_state(checkout: &Path) -> Result<(), String> {
    let mut generated_paths: Vec<String> = GENERATED_FILES_PREFIX
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    for f in GENERATED_RUNTIME_FILES {
        generated_paths.push(format!(".local/{f}"));
    }
    for name in generated_paths {
        let p = checkout.join(&name);
        if let Some(parent) = p.parent() {
            require_directory(parent, true)?;
        }
        if fs::symlink_metadata(&p).is_ok() {
            fs::remove_file(&p).map_err(|e| format!("failed to remove {}: {e}", p.display()))?;
        }
    }
    Ok(())
}

pub fn run_reset_with_confirm(checkout: &Path, project: &str) -> Result<(), String> {
    let confirmed = local_reset_target(checkout)?;
    if confirmed.id != project {
        return Err(format!(
            "Local project mismatch: expected {project}, found {}.",
            confirmed.id
        ));
    }
    let docker_host = assert_local_docker(false)?;
    assert_reset_docker_host(&docker_host, current_uid())?;
    let owns_runtime = read_state(checkout).is_some_and(|s| {
        s.project_id.as_deref() == Some(confirmed.id.as_str()) && process_is_ours(&s, checkout)
    });
    let _ = reset_inventory(&docker_host, &confirmed.id, owns_runtime)?;

    // Stop Supabase stack for this project.
    let supa = supabase_bin(checkout);
    let _ = run_command_capture(
        &supa,
        &["stop", "--project-id", &confirmed.id, "--no-backup"],
        Some(checkout),
        Some(&clean_environment()),
        None,
    );

    if local_reset_target(checkout)? != confirmed {
        return Err("Local project changed while stopping services.".to_owned());
    }
    let stopped = reset_inventory(&docker_host, &confirmed.id, false)?;
    if stopped.containers > 0 {
        return Err("Local services are still present after shutdown.".to_owned());
    }
    for vol in &stopped.volumes {
        let _ = docker_with_host(Some(&docker_host), &["volume", "rm", vol])?;
    }
    let empty = reset_inventory(&docker_host, &confirmed.id, false)?;
    if empty.containers > 0 || !empty.volumes.is_empty() {
        return Err("Local reset could not verify an empty stack.".to_owned());
    }
    clear_generated_state(checkout)?;
    Ok(())
}

pub async fn run_local_reset(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --local-reset [--confirm <project>]");
        return ExitCode::SUCCESS;
    }
    let checkout = match std::env::current_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("cwd error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let target = match local_reset_target(&checkout) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(err) = confirm_local_reset(args, &target.id) {
        eprintln!("{err}");
        return ExitCode::FAILURE;
    }
    if let Err(err) = run_reset_with_confirm(&checkout, &target.id) {
        eprintln!("{err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

// ---------------------------------------------------------------------------
// --local-seed
// ---------------------------------------------------------------------------

pub fn stable_id(name: &str) -> String {
    let hash = sha256_hex(format!("luminovia-local-{name}").as_bytes());
    format!(
        "{}-{}-4{}-a{}-{}",
        &hash[0..8],
        &hash[8..12],
        &hash[13..16],
        &hash[17..20],
        &hash[20..32]
    )
}

struct SupabaseApi<'a> {
    client: &'a reqwest::Client,
    url: &'a str,
    service_key: &'a str,
}

async fn postgrest_upsert(
    api: &SupabaseApi<'_>,
    table: &str,
    on_conflict: Option<&str>,
    ignore_duplicates: bool,
    payload: &Value,
    label: &str,
) -> Result<(), String> {
    let endpoint = match on_conflict {
        Some(cols) => format!("{}/rest/v1/{table}?on_conflict={cols}", api.url),
        None => format!("{}/rest/v1/{table}", api.url),
    };
    let prefer = if ignore_duplicates {
        "resolution=ignore-duplicates,return=minimal"
    } else {
        "resolution=merge-duplicates,return=minimal"
    };
    let resp = api
        .client
        .post(&endpoint)
        .header("apikey", api.service_key)
        .header("Authorization", format!("Bearer {}", api.service_key))
        .header("Content-Type", "application/json")
        .header("Prefer", prefer)
        .json(payload)
        .send()
        .await
        .map_err(|e| format!("{label}: {e}"))?;
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("{label}: {body}"));
    }
    Ok(())
}

async fn postgrest_insert(
    client: &reqwest::Client,
    url: &str,
    service_key: &str,
    table: &str,
    payload: &Value,
    label: &str,
) -> Result<(), String> {
    let resp = client
        .post(format!("{url}/rest/v1/{table}"))
        .header("apikey", service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .header("Content-Type", "application/json")
        .header("Prefer", "return=minimal")
        .json(payload)
        .send()
        .await
        .map_err(|e| format!("{label}: {e}"))?;
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("{label}: {body}"));
    }
    Ok(())
}

async fn seed_local_stack(checkout: &Path) -> Result<(), String> {
    require_legacy_startup()?;
    let env = read_env_file(&checkout.join(".env.test.local"));
    let url = env
        .get("SUPABASE_URL")
        .filter(|u| is_loopback_url_any_http(u))
        .ok_or_else(|| "Local fixtures refuse all remote Supabase URLs.".to_owned())?
        .clone();
    let service_key = env
        .get("SUPABASE_SERVICE_ROLE_KEY")
        .cloned()
        .ok_or_else(|| "Missing SUPABASE_SERVICE_ROLE_KEY".to_owned())?;
    let password = env.get("E2E_PASSWORD").cloned().unwrap_or_default();

    let client = build_http_client(Duration::from_secs(15))?;
    let list_resp = client
        .get(format!("{url}/auth/v1/admin/users?page=1&per_page=1000"))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await
        .map_err(|e| format!("List local users: {e}"))?;
    if !list_resp.status().is_success() {
        return Err(format!("List local users: HTTP {}", list_resp.status()));
    }
    let existing_users_json: Value = list_resp
        .json()
        .await
        .map_err(|e| format!("List local users JSON: {e}"))?;
    let existing_users = existing_users_json
        .get("users")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let api = SupabaseApi {
        client: &client,
        url: &url,
        service_key: &service_key,
    };

    async fn ensure_user(
        api: &SupabaseApi<'_>,
        password: &str,
        existing_users: &[Value],
        email: &str,
        display_name: &str,
        role: &str,
    ) -> Result<(String, bool), String> {
        if let Some(found) = existing_users
            .iter()
            .find(|u| u.get("email").and_then(Value::as_str) == Some(email))
        {
            let id = found
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| "Existing user missing id".to_owned())?
                .to_owned();
            return Ok((id, false));
        }
        if password.is_empty() {
            return Err(
                "No bootstrap password is available; existing accounts remain untouched."
                    .to_owned(),
            );
        }
        let created_resp = api
            .client
            .post(format!("{}/auth/v1/admin/users", api.url))
            .header("apikey", api.service_key)
            .header("Authorization", format!("Bearer {}", api.service_key))
            .json(&json!({
                "email": email,
                "password": password,
                "email_confirm": true,
            }))
            .send()
            .await
            .map_err(|e| format!("Create fictional local user: {e}"))?;
        if !created_resp.status().is_success() {
            let txt = created_resp.text().await.unwrap_or_default();
            return Err(format!("Create fictional local user: {txt}"));
        }
        let created_json: Value = created_resp
            .json()
            .await
            .map_err(|e| format!("Create fictional local user JSON: {e}"))?;
        let user_id = created_json
            .get("id")
            .or_else(|| created_json.get("user").and_then(|u| u.get("id")))
            .and_then(Value::as_str)
            .ok_or_else(|| "Created user missing id".to_owned())?
            .to_owned();

        postgrest_upsert(
            api,
            "profiles",
            Some("id"),
            false,
            &json!({
                "id": user_id,
                "display_name": display_name,
                "bio_de": "Fiktives Profil für die lokale Entwicklung. Keine echte Person.",
                "bio_en": "Fictional local development profile. Not a real person.",
                "locale": "de",
                "time_zone": "Europe/Berlin",
                "active": true,
            }),
            "Seed local profile",
        )
        .await?;

        postgrest_upsert(
            api,
            "user_roles",
            Some("user_id,role"),
            false,
            &json!({
                "user_id": user_id,
                "role": role,
            }),
            "Seed local role",
        )
        .await?;

        Ok((user_id, true))
    }

    let (admin_id, _) = ensure_user(
        &api,
        &password,
        &existing_users,
        "admin@example.invalid",
        "Luminovia Testverwaltung",
        "admin",
    )
    .await?;

    if std::env::var("PORTAL_TEST_MODE").as_deref() == Ok("1") {
        let config = project_config(checkout)?;
        let suffix = config
            .id
            .strip_prefix("luminovia-portal-test-")
            .filter(|s| !s.is_empty() && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        if suffix.is_none() {
            return Err(
                "Fictional compensation requires an owned disposable test project.".to_owned(),
            );
        }
        let expected_container = format!("supabase_db_{}", config.id);
        let container =
            std::env::var("PORTAL_DB_CONTAINER").unwrap_or_else(|_| expected_container.clone());
        if container != expected_container || !is_valid_uuid(&admin_id) {
            return Err(
                "Fictional compensation target identity does not match the test project."
                    .to_owned(),
            );
        }
        let claims = json!({
            "sub": admin_id,
            "aal": "aal1",
            "role": "authenticated",
        });
        let sql = format!(
            "begin;\nset local role authenticated;\nset local request.jwt.claims='{claims}';\nselect (public.commission_access()->>'policy_configured')::boolean is false as seed_policy\n\\gset\n\\if :seed_policy\nselect public.configure_compensation_policy(31,73,0);\n\\endif\ncommit;\n"
        );
        let _ = run_command_capture(
            Path::new("docker"),
            &[
                "exec",
                "-i",
                &container,
                "psql",
                "-U",
                "postgres",
                "-d",
                "postgres",
                "-X",
                "-q",
                "-v",
                "ON_ERROR_STOP=1",
            ],
            None,
            None,
            Some(sql.as_bytes()),
        )?;
    }

    let _ = ensure_user(
        &api,
        &password,
        &existing_users,
        "carina@example.invalid",
        "Administration (lokales Demo-Konto)",
        "admin",
    )
    .await?;

    let (demo_client_id, demo_client_created) = ensure_user(
        &api,
        &password,
        &existing_users,
        "client@example.invalid",
        "Fiktiver Auftraggeber",
        "client",
    )
    .await?;

    let demo_organisation = stable_id("client-demo-organisation");
    postgrest_upsert(
        &api,
        "organisations",
        Some("id"),
        true,
        &json!({
            "id": demo_organisation,
            "name": "Fiktiver Auftraggeber (Demo)",
            "country": "DE",
            "time_zone": "Europe/Berlin",
        }),
        "Seed missing fictional client organisation",
    )
    .await?;
    if demo_client_created {
        postgrest_insert(
            &client,
            &url,
            &service_key,
            "client_organisation_memberships",
            &json!({
                "user_id": demo_client_id,
                "organisation_id": demo_organisation,
            }),
            "Link newly created client fixture only",
        )
        .await?;
    }

    let mut lecturers = Vec::with_capacity(SEED_LECTURER_NAMES.len());
    for (idx, name) in SEED_LECTURER_NAMES.iter().enumerate() {
        let email = format!("lecturer{:02}@example.invalid", idx + 1);
        let res = ensure_user(&api, &password, &existing_users, &email, name, "lecturer").await?;
        lecturers.push(res);
    }

    let _ = ensure_user(
        &api,
        &password,
        &existing_users,
        "participant@example.invalid",
        "Fiktive Kursteilnahme",
        "participant",
    )
    .await?;

    let topics = vec![
        json!({
            "id": stable_id("python-topic"),
            "label_de": "Python",
            "label_en": "Python",
            "kind": "language",
        }),
        json!({
            "id": stable_id("linux-topic"),
            "label_de": "Linux",
            "label_en": "Linux",
            "kind": "topic",
        }),
        json!({
            "id": stable_id("wireshark-topic"),
            "label_de": "Wireshark",
            "label_en": "Wireshark",
            "kind": "tool",
        }),
    ];
    postgrest_upsert(
        &api,
        "topics",
        Some("id"),
        true,
        &Value::Array(topics.clone()),
        "Seed missing expertise taxonomy",
    )
    .await?;

    for (lecturer, created) in lecturers {
        if !created {
            continue;
        }
        let lecturer_topics: Vec<Value> = topics
            .iter()
            .map(|t| {
                json!({
                    "user_id": lecturer,
                    "topic_id": t["id"],
                    "verified": true,
                    "valid_until": "2030-12-31T23:59:59Z",
                })
            })
            .collect();
        postgrest_upsert(
            &api,
            "lecturer_topics",
            Some("user_id,topic_id"),
            false,
            &Value::Array(lecturer_topics),
            "Seed verified fictional expertise",
        )
        .await?;

        postgrest_upsert(
            &api,
            "contracts",
            Some("id"),
            false,
            &json!({
                "id": stable_id(&format!("contract-{lecturer}")),
                "user_id": lecturer,
                "status": "active",
                "effective_from": "2026-01-01",
                "expires_at": "2030-12-31T23:59:59Z",
                "version": 1,
            }),
            "Seed fictional local contract",
        )
        .await?;

        let document_id = stable_id(&format!("lecturer-cv-{lecturer}"));
        let version_id = stable_id(&format!("lecturer-cv-version-{lecturer}"));
        let client_id = stable_id(&format!("lecturer-cv-client-{lecturer}"));
        postgrest_upsert(
            &api,
            "documents",
            Some("id"),
            true,
            &json!({
                "id": document_id,
                "owner_id": lecturer,
                "uploaded_by": lecturer,
                "scope": "personal",
                "kind": "cv",
                "original_name": "Fictional local lecturer CV.pdf",
                "mime_type": "application/pdf",
                "size_bytes": 1,
                "status": "clean",
                "client_id": client_id,
            }),
            "Seed fictional local CV metadata",
        )
        .await?;

        postgrest_upsert(
            &api,
            "document_versions",
            Some("id"),
            true,
            &json!({
                "id": version_id,
                "document_id": document_id,
                "uploaded_by": lecturer,
                "client_id": client_id,
                "version": 1,
                "object_path": format!("{lecturer}/{version_id}"),
                "original_name": "Fictional local lecturer CV.pdf",
                "mime_type": "application/pdf",
                "size_bytes": 1,
                "sha256": "a".repeat(64),
                "scanner_version": "fictional-local-seed",
                "status": "clean",
            }),
            "Seed fictional local CV scan result",
        )
        .await?;

        let patch_resp = client
            .patch(format!("{url}/rest/v1/documents?id=eq.{document_id}"))
            .header("apikey", &service_key)
            .header("Authorization", format!("Bearer {service_key}"))
            .json(&json!({ "current_version_id": version_id }))
            .send()
            .await
            .map_err(|e| format!("Select fictional local CV version: {e}"))?;
        if !patch_resp.status().is_success() {
            return Err("Select fictional local CV version failed".to_owned());
        }
    }

    let today_utc = TimeZone::UTC.to_datetime(Timestamp::now()).date();
    let start_ts_base = TimeZone::UTC
        .to_timestamp(today_utc.at(8, 0, 0, 0))
        .map_err(|e| e.to_string())?
        .checked_add(SignedDuration::from_hours(7 * 24))
        .map_err(|e| e.to_string())?;
    let next_day = |day_offset: i64, hour: i8| -> Result<String, String> {
        let ts = start_ts_base
            .checked_add(SignedDuration::from_hours(
                day_offset * 24 + i64::from(hour) - 8,
            ))
            .map_err(|e| e.to_string())?;
        Ok(ts.to_string())
    };

    let jobs = vec![
        json!({
            "id": stable_id("python-job"),
            "title": "Python – Grundlagen in fünf Tagen",
            "description": "Fiktiver Schulungsauftrag: Variablen, Funktionen, Dateien und ein gemeinsames Praxisprojekt.",
            "customer_name": "Beispiel Akademie",
            "delivery_type": "online",
            "location": "Online – Zugang folgt nach Beauftragung",
            "time_zone": "Europe/Berlin",
            "status": "published",
            "amount": 480,
            "currency": "EUR",
            "rate_unit": "per_day",
            "total_amount": 2400,
            "terms": "Ausschließlich fiktiver Entwicklungsauftrag. Fünf zusammenhängende Unterrichtstage.",
            "terms_version": 1,
            "requires_contract": true,
        }),
        json!({
            "id": stable_id("linux-job"),
            "title": "Linux – Praxistag",
            "description": "Fiktiver Workshop zu Shell, Dateirechten und Prozessen.",
            "customer_name": "Demo Learning Campus",
            "delivery_type": "onsite",
            "location": "Fiktiver Schulungsraum",
            "time_zone": "Europe/Berlin",
            "status": "published",
            "amount": 520,
            "currency": "EUR",
            "rate_unit": "per_day",
            "total_amount": 520,
            "terms": "Ausschließlich fiktiver Entwicklungsauftrag.",
            "terms_version": 1,
            "requires_contract": true,
        }),
    ];

    for (index, job) in jobs.into_iter().enumerate() {
        let job_id = job["id"]
            .as_str()
            .ok_or_else(|| "Seed job missing id".to_owned())?
            .to_owned();
        let check = client
            .get(format!("{url}/rest/v1/jobs?select=id&id=eq.{job_id}"))
            .header("apikey", &service_key)
            .header("Authorization", format!("Bearer {service_key}"))
            .send()
            .await
            .map_err(|e| format!("Check seed job: {e}"))?;
        let rows: Vec<Value> = check.json().await.unwrap_or_default();
        if !rows.is_empty() {
            continue;
        }

        let org_id = stable_id(&format!("{job_id}-organisation"));
        let template_id = stable_id(&format!("{job_id}-template"));
        let run_id = stable_id(&format!("{job_id}-run"));

        postgrest_upsert(
            &api,
            "organisations",
            Some("id"),
            true,
            &json!({
                "id": org_id,
                "name": job["customer_name"],
                "time_zone": job["time_zone"],
            }),
            "Seed missing fictional customer",
        )
        .await?;

        postgrest_upsert(
            &api,
            "course_templates",
            Some("id"),
            true,
            &json!({
                "id": template_id,
                "title": job["title"],
                "description": job["description"],
            }),
            "Seed missing course template",
        )
        .await?;

        postgrest_upsert(
            &api,
            "course_runs",
            Some("id"),
            true,
            &json!({
                "id": run_id,
                "template_id": template_id,
                "organisation_id": org_id,
                "time_zone": job["time_zone"],
            }),
            "Seed missing course run",
        )
        .await?;

        let count = if index == 0 { 5 } else { 1 };
        let mut course_sessions = Vec::with_capacity(count);
        let mut job_sessions = Vec::with_capacity(count);
        for day in 0..count {
            let sid = stable_id(&format!("{job_id}-session-{day}"));
            let offset = if index == 0 { day as i64 } else { 10 };
            let starts_at = next_day(offset, 8)?;
            let ends_at = next_day(offset, 14)?;
            course_sessions.push(json!({
                "id": sid,
                "course_run_id": run_id,
                "starts_at": starts_at,
                "ends_at": ends_at,
            }));
            job_sessions.push(json!({
                "id": sid,
                "job_id": job_id,
                "course_session_id": sid,
                "starts_at": starts_at,
                "ends_at": ends_at,
            }));
        }

        postgrest_upsert(
            &api,
            "course_sessions",
            Some("id"),
            true,
            &Value::Array(course_sessions),
            "Seed missing linked course sessions",
        )
        .await?;

        let mut job_row = job;
        job_row["course_run_id"] = Value::String(run_id);
        job_row["created_by"] = Value::String(admin_id.clone());
        postgrest_insert(
            &client,
            &url,
            &service_key,
            "jobs",
            &job_row,
            "Seed published linked job",
        )
        .await?;

        postgrest_insert(
            &client,
            &url,
            &service_key,
            "job_sessions",
            &Value::Array(job_sessions),
            "Seed job sessions",
        )
        .await?;

        postgrest_insert(
            &client,
            &url,
            &service_key,
            "job_requirements",
            &json!({
                "job_id": job_id,
                "topic_id": topics[index]["id"],
            }),
            "Seed job requirements",
        )
        .await?;
    }

    println!(
        "Initialised missing fictional fixtures; existing accounts, profiles, permissions and assignments were preserved. No emails were sent. Admin profile {}…",
        &admin_id[..8.min(admin_id.len())]
    );
    println!(
        "Use the accounts and generated password in ignored .env.test.local. Never reuse these fixtures in production."
    );
    Ok(())
}

pub async fn run_local_seed(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --local-seed");
        return ExitCode::SUCCESS;
    }
    let Ok(checkout) = std::env::current_dir() else {
        eprintln!("failed to read cwd");
        return ExitCode::FAILURE;
    };
    match seed_local_stack(&checkout).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

// ---------------------------------------------------------------------------
// --local-admin-recovery
// ---------------------------------------------------------------------------

pub async fn run_local_admin_recovery(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --local-admin-recovery");
        return ExitCode::SUCCESS;
    }
    match local_admin_recovery_impl().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn local_admin_recovery_impl() -> Result<(), String> {
    let checkout = std::env::current_dir().map_err(|e| format!("cwd error: {e}"))?;
    let runtime_dir = checkout.join(".local");
    let state = read_state(&checkout);
    let config = project_config(&checkout)?;

    if !state.as_ref().is_some_and(|s| {
        process_is_ours(s, &checkout)
            && s.phase.as_deref() == Some("ready")
            && s.project_id.as_deref() == Some(config.id.as_str())
    }) {
        return Err("Zuerst das eigene lokale Portal mit ./portal start starten.".to_owned());
    }

    verify_loopback_bindings(None, &config.id, true)?;
    let env = read_env_file(&checkout.join(".env.test.local"));
    let supa_url = env.get("SUPABASE_URL").ok_or_else(|| {
        "Die lokale Auth-Konfiguration stimmt nicht mit diesem Portal überein.".to_owned()
    })?;
    let url = local_url(supa_url, "Supabase URL")?;
    let service_key = env
        .get("SUPABASE_SERVICE_ROLE_KEY")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            "Die lokale Auth-Konfiguration stimmt nicht mit diesem Portal überein.".to_owned()
        })?;
    let anon_key = env
        .get("SUPABASE_ANON_KEY")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            "Die lokale Auth-Konfiguration stimmt nicht mit diesem Portal überein.".to_owned()
        })?;
    if url.port_or_known_default() != Some(config.api)
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "Die lokale Auth-Konfiguration stimmt nicht mit diesem Portal überein.".to_owned(),
        );
    }

    let client = build_http_client(Duration::from_secs(10))?;
    let mut matches: Vec<Value> = Vec::new();
    for page in 1..=100 {
        let resp = client
            .get(format!("{url}auth/v1/admin/users?page={page}&per_page=200"))
            .header("apikey", service_key)
            .header("Authorization", format!("Bearer {service_key}"))
            .send()
            .await
            .map_err(|_| "Lokale Konten konnten nicht gelesen werden.".to_owned())?;
        if !resp.status().is_success() {
            return Err("Lokale Konten konnten nicht gelesen werden.".to_owned());
        }
        let body: Value = resp
            .json()
            .await
            .map_err(|_| "Lokale Konten konnten nicht gelesen werden.".to_owned())?;
        let users = body
            .get("users")
            .and_then(Value::as_array)
            .ok_or_else(|| "Lokale Konten konnten nicht gelesen werden.".to_owned())?;
        for u in users {
            if u.get("email").and_then(Value::as_str) == Some("admin@example.invalid") {
                matches.push(u.clone());
            }
        }
        if users.len() < 200 {
            break;
        }
        if page == 100 {
            return Err("Zu viele lokale Konten.".to_owned());
        }
    }

    if matches.len() != 1 {
        return Err("Das lokale Admin-Demokonto wurde nicht eindeutig gefunden.".to_owned());
    }
    let id = matches[0]
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "Das lokale Admin-Demokonto wurde nicht eindeutig gefunden.".to_owned())?
        .to_owned();

    let roles_resp = client
        .get(format!(
            "{url}rest/v1/user_roles?select=role&user_id=eq.{id}&role=eq.admin"
        ))
        .header("apikey", service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await
        .map_err(|_| "Die Admin-Rolle des Demokontos fehlt.".to_owned())?;
    let roles: Vec<Value> = roles_resp.json().await.unwrap_or_default();
    if roles.len() != 1 {
        return Err("Die Admin-Rolle des Demokontos fehlt.".to_owned());
    }

    let password = format!("Demo!{}Aa9", random_hex(8)?);
    let update_resp = client
        .put(format!("{url}auth/v1/admin/users/{id}"))
        .header("apikey", service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .json(&json!({ "password": password }))
        .send()
        .await
        .map_err(|_| "Das lokale Passwort konnte nicht geändert werden.".to_owned())?;
    if !update_resp.status().is_success() {
        return Err("Das lokale Passwort konnte nicht geändert werden.".to_owned());
    }

    let login_resp = client
        .post(format!("{url}auth/v1/token?grant_type=password"))
        .header("apikey", anon_key)
        .json(&json!({
            "email": "admin@example.invalid",
            "password": password,
        }))
        .send()
        .await
        .map_err(|_| {
            "Passwort geändert, Anmeldung konnte nicht bestätigt werden. Erneut ausführen."
                .to_owned()
        })?;
    let login_ok = login_resp.status().is_success();
    let login_json: Value = login_resp.json().await.unwrap_or_default();
    if !login_ok
        || login_json
            .get("user")
            .and_then(|u| u.get("id"))
            .and_then(Value::as_str)
            != Some(id.as_str())
    {
        return Err(
            "Passwort geändert, Anmeldung konnte nicht bestätigt werden. Erneut ausführen."
                .to_owned(),
        );
    }

    private_directory(&runtime_dir)?;
    private_write(
        &runtime_dir.join("ADMIN-DEMO.txt"),
        &format!(
            "Lokales Admin-Demokonto – vertraulich\nE-Mail: admin@example.invalid\nPasswort: {password}\nNur für dieses lokale Demo. Ein später selbst geändertes Passwort steht hier nicht.\n"
        ),
    )?;
    println!(
        "Lokales Admin-Passwort neu gesetzt und Anmeldung bestätigt. Anzeigen mit ./portal credentials"
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// --local-api-check
// ---------------------------------------------------------------------------

struct SignedInActor {
    id: String,
    token: String,
}

async fn sign_in_actor(
    client: &reqwest::Client,
    url: &str,
    anon_key: &str,
    email: &str,
    password: &str,
) -> Result<SignedInActor, String> {
    let resp = client
        .post(format!("{url}/auth/v1/token?grant_type=password"))
        .header("apikey", anon_key)
        .json(&json!({ "email": email, "password": password }))
        .send()
        .await
        .map_err(|e| format!("Real Auth sign-in ({email}): {e}"))?;
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Real Auth sign-in ({email}): {body}"));
    }
    let body: Value = resp.json().await.map_err(|e| e.to_string())?;
    let token = body["access_token"]
        .as_str()
        .ok_or_else(|| "missing access_token".to_owned())?
        .to_owned();
    let id = body["user"]["id"]
        .as_str()
        .ok_or_else(|| "missing user.id".to_owned())?
        .to_owned();
    Ok(SignedInActor { id, token })
}

pub async fn run_local_api_check(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: PORTAL_TEST_MODE=1 luminovia-ops --local-api-check");
        return ExitCode::SUCCESS;
    }
    match local_api_check_impl().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn local_api_check_impl() -> Result<(), String> {
    if std::env::var("PORTAL_TEST_MODE").as_deref() != Ok("1") {
        return Err(
            "Run destructive fixture acceptance only through isolated ./portal test.".to_owned(),
        );
    }
    let checkout = std::env::current_dir().map_err(|e| format!("cwd error: {e}"))?;
    let env = read_env_file(&checkout.join(".env.test.local"));
    let url = env
        .get("SUPABASE_URL")
        .filter(|u| is_loopback_url_any_http(u))
        .ok_or_else(|| "Only loopback test projects are permitted".to_owned())?
        .clone();
    let service_key = env
        .get("SUPABASE_SERVICE_ROLE_KEY")
        .ok_or_else(|| "Missing SUPABASE_SERVICE_ROLE_KEY".to_owned())?
        .clone();
    let anon_key = env
        .get("SUPABASE_ANON_KEY")
        .ok_or_else(|| "Missing SUPABASE_ANON_KEY".to_owned())?
        .clone();
    let password = env
        .get("E2E_PASSWORD")
        .ok_or_else(|| "Missing E2E_PASSWORD".to_owned())?
        .clone();

    let client = build_http_client(Duration::from_secs(15))?;
    let mut users = Vec::with_capacity(11);
    for idx in 1..=11 {
        users.push(
            sign_in_actor(
                &client,
                &url,
                &anon_key,
                &format!("lecturer{idx:02}@example.invalid"),
                &password,
            )
            .await?,
        );
    }
    let admin = sign_in_actor(&client, &url, &anon_key, "admin@example.invalid", &password).await?;
    let participant = sign_in_actor(
        &client,
        &url,
        &anon_key,
        "participant@example.invalid",
        &password,
    )
    .await?;

    struct TakeoverDoc {
        doc_id: String,
        ver_id: String,
        client_id: String,
        owner_id: String,
    }
    let mut takeover_docs = Vec::with_capacity(users.len());
    for actor in &users {
        takeover_docs.push(TakeoverDoc {
            doc_id: new_uuid_v4()?,
            ver_id: new_uuid_v4()?,
            client_id: new_uuid_v4()?,
            owner_id: actor.id.clone(),
        });
    }

    let doc_rows: Vec<Value> = takeover_docs
        .iter()
        .map(|f| {
            json!({
                "id": f.doc_id,
                "owner_id": f.owner_id,
                "uploaded_by": f.owner_id,
                "scope": "personal",
                "kind": "cv",
                "original_name": "Fictional local lecturer CV.pdf",
                "mime_type": "application/pdf",
                "size_bytes": 1,
                "status": "clean",
                "client_id": f.client_id,
            })
        })
        .collect();
    postgrest_insert(
        &client,
        &url,
        &service_key,
        "documents",
        &Value::Array(doc_rows),
        "Create clean CV fixtures for local claim race",
    )
    .await?;

    let ver_rows: Vec<Value> = takeover_docs
        .iter()
        .map(|f| {
            json!({
                "id": f.ver_id,
                "document_id": f.doc_id,
                "uploaded_by": f.owner_id,
                "client_id": f.client_id,
                "version": 1,
                "object_path": format!("local-fixtures/cv/{}.pdf", f.ver_id),
                "original_name": "Fictional local lecturer CV.pdf",
                "mime_type": "application/pdf",
                "size_bytes": 1,
                "sha256": "c".repeat(64),
                "scanner_version": "isolated-api-fixture",
                "status": "clean",
            })
        })
        .collect();
    postgrest_insert(
        &client,
        &url,
        &service_key,
        "document_versions",
        &Value::Array(ver_rows),
        "Create scanned CV versions for local claim race",
    )
    .await?;

    for f in &takeover_docs {
        let resp = client
            .patch(format!("{url}/rest/v1/documents?id=eq.{}", f.doc_id))
            .header("apikey", &service_key)
            .header("Authorization", format!("Bearer {service_key}"))
            .json(&json!({ "current_version_id": f.ver_id }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err("Select current local lecturer CV failed".to_owned());
        }
    }

    let user_ids_in = users
        .iter()
        .map(|u| u.id.as_str())
        .collect::<Vec<_>>()
        .join(",");
    let contracts_resp = client
        .get(format!(
            "{url}/rest/v1/contracts?select=user_id,version&user_id=in.({user_ids_in})"
        ))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let existing_contracts: Vec<Value> = contracts_resp.json().await.unwrap_or_default();

    let mut takeover_contracts = Vec::with_capacity(users.len());
    for actor in &users {
        let max_ver = existing_contracts
            .iter()
            .filter(|c| c.get("user_id").and_then(Value::as_str) == Some(actor.id.as_str()))
            .filter_map(|c| c.get("version").and_then(Value::as_i64))
            .max()
            .unwrap_or(0);
        let id = new_uuid_v4()?;
        postgrest_insert(
            &client,
            &url,
            &service_key,
            "contracts",
            &json!({
                "id": id,
                "user_id": actor.id,
                "status": "active",
                "effective_from": "2000-01-01T00:00:00Z",
                "expires_at": "2100-01-01T00:00:00Z",
                "version": max_ver + 1,
                "title": "Fictional local API test agreement",
            }),
            "Create active contract for local claim race",
        )
        .await?;
        takeover_contracts.push(id);
    }

    let job_id = new_uuid_v4()?;
    let mut rnd = [0u8; 2];
    getrandom::fill(&mut rnd).map_err(|e| e.to_string())?;
    let day_offset = (u16::from_le_bytes(rnd) % 365) as i64;
    let base_start = Timestamp::from_second(2_208_988_800) // 2040-01-01T00:00:00Z
        .map_err(|e| e.to_string())?
        .checked_add(SignedDuration::from_hours(day_offset * 24))
        .map_err(|e| e.to_string())?;

    postgrest_insert(
        &client,
        &url,
        &service_key,
        "jobs",
        &json!({
            "id": job_id,
            "title": "QA REST concurrency – fictional local fixture",
            "description": "50 simultaneous claim attempts",
            "customer_name": "Fictional QA customer",
            "delivery_type": "online",
            "time_zone": "Europe/Berlin",
            "status": "published",
            "amount": 375,
            "currency": "EUR",
            "rate_unit": "per_day",
            "total_amount": 1875,
            "terms": "Immutable fictional QA terms.",
            "terms_version": 1,
            "requires_contract": false,
        }),
        "Insert API race fixture",
    )
    .await?;

    let mut sessions = Vec::with_capacity(5);
    for idx in 0..5_i64 {
        let start_ts = base_start
            .checked_add(SignedDuration::from_hours(idx * 24))
            .map_err(|e| e.to_string())?;
        let end_ts = start_ts
            .checked_add(SignedDuration::from_hours(6))
            .map_err(|e| e.to_string())?;
        sessions.push(json!({
            "job_id": job_id,
            "starts_at": start_ts.to_string(),
            "ends_at": end_ts.to_string(),
        }));
    }
    postgrest_insert(
        &client,
        &url,
        &service_key,
        "job_sessions",
        &Value::Array(sessions),
        "Insert five API race sessions",
    )
    .await?;

    let mut attempts = Vec::with_capacity(50);
    for idx in 0..50 {
        attempts.push((idx, idx % users.len(), new_uuid_v4()?));
    }

    let mut set = JoinSet::new();
    for (idx, user_idx, key) in &attempts {
        let idx = *idx;
        let client = client.clone();
        let url = url.clone();
        let anon_key = anon_key.clone();
        let token = users[*user_idx].token.clone();
        let job_id = job_id.clone();
        let key = key.clone();
        set.spawn(async move {
            let resp = client
                .post(format!("{url}/rest/v1/rpc/claim_job"))
                .header("apikey", anon_key)
                .header("Authorization", format!("Bearer {token}"))
                .json(&json!({
                    "p_job_id": job_id,
                    "p_idempotency_key": key,
                    "p_terms_version": 1,
                }))
                .send()
                .await
                .map_err(|e| format!("Concurrent claim RPC: {e}"))?;
            if !resp.status().is_success() {
                let txt = resp.text().await.unwrap_or_default();
                return Err(format!("Concurrent claim RPC: {txt}"));
            }
            let val: Value = resp.json().await.map_err(|e| e.to_string())?;
            Ok::<(usize, Value), String>((idx, val))
        });
    }

    let mut outcomes = vec![Value::Null; 50];
    while let Some(res) = set.join_next().await {
        let (idx, val) = res.map_err(|e| e.to_string())??;
        outcomes[idx] = val;
    }

    let confirmed_count = outcomes
        .iter()
        .filter(|v| v.get("status").and_then(Value::as_str) == Some("confirmed"))
        .count();
    let filled_count = outcomes
        .iter()
        .filter(|v| v.get("status").and_then(Value::as_str) == Some("filled"))
        .count();
    if confirmed_count != 1 || filled_count != 49 {
        return Err(format!(
            "Expected 1 confirmed and 49 filled, got {confirmed_count} confirmed and {filled_count} filled"
        ));
    }

    let winner_idx = outcomes
        .iter()
        .position(|v| v.get("status").and_then(Value::as_str) == Some("confirmed"))
        .ok_or_else(|| "Missing confirmed claim outcome".to_owned())?;
    let (_, winner_user_idx, winner_key) = &attempts[winner_idx];
    let winner_token = &users[*winner_user_idx].token;

    let retry_resp = client
        .post(format!("{url}/rest/v1/rpc/claim_job"))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {winner_token}"))
        .json(&json!({
            "p_job_id": job_id,
            "p_idempotency_key": winner_key,
            "p_terms_version": 1,
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let retry_val: Value = retry_resp.json().await.map_err(|e| e.to_string())?;
    if retry_val != outcomes[winner_idx] {
        return Err("Same key did not return the exact committed result".to_owned());
    }

    let claims: Vec<Value> = client
        .get(format!(
            "{url}/rest/v1/job_claims?select=*&job_id=eq.{job_id}"
        ))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    if claims.len() != 1 {
        return Err(format!("Expected 1 claim, got {}", claims.len()));
    }
    let claim_id = claims[0]["id"]
        .as_str()
        .ok_or_else(|| "Claim row missing id".to_owned())?
        .to_owned();

    let allocations: Vec<Value> = client
        .get(format!(
            "{url}/rest/v1/assignment_sessions?select=*&claim_id=eq.{claim_id}"
        ))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    if allocations.len() != 5 {
        return Err(format!("Expected 5 allocations, got {}", allocations.len()));
    }

    let notifications: Vec<Value> = client
        .get(format!(
            "{url}/rest/v1/notifications?select=*&resource_id=eq.{claim_id}"
        ))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    if notifications.len() != 1 {
        return Err(format!(
            "Expected 1 notification, got {}",
            notifications.len()
        ));
    }

    let edit_resp = client
        .patch(format!("{url}/rest/v1/jobs?id=eq.{job_id}"))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .json(&json!({
            "amount": 999,
            "total_amount": 4995,
            "terms": "Edited future offer terms",
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !edit_resp.status().is_success() {
        return Err("Edit source offer failed".to_owned());
    }

    let snapshot: Value = client
        .get(format!(
            "{url}/rest/v1/job_claims?select=*&id=eq.{claim_id}"
        ))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {winner_token}"))
        .header("Accept", "application/vnd.pgrst.object+json")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    if snapshot["amount"].as_f64() != Some(375.0)
        || snapshot["total_amount"].as_f64() != Some(1875.0)
        || snapshot["terms"].as_str() != Some("Immutable fictional QA terms.")
    {
        return Err("Immutable fees/terms snapshot check failed".to_owned());
    }

    // Role self-escalation rejected
    let escalate = client
        .post(format!("{url}/rest/v1/user_roles"))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", users[0].token))
        .json(&json!({ "user_id": users[0].id, "role": "admin" }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if escalate.status().is_success() {
        return Err("Role self-escalation is rejected check failed".to_owned());
    }

    // Forged user metadata ignored by permissions RPC
    let upd_meta = client
        .put(format!("{url}/auth/v1/user"))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", users[0].token))
        .json(&json!({ "data": { "role": "admin", "roles": ["admin"] } }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !upd_meta.status().is_success() {
        return Err("Update untrusted user metadata failed".to_owned());
    }
    let perms: Value = client
        .post(format!("{url}/rest/v1/rpc/get_my_permissions"))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", users[0].token))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    if perms != json!([]) {
        return Err("Permissions ignore forged user metadata check failed".to_owned());
    }

    // Participant boundary
    let part_resp = client
        .get(format!("{url}/rest/v1/jobs?select=id"))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", participant.token))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let part_err: Value = part_resp.json().await.unwrap_or_default();
    if part_err.get("code").and_then(Value::as_str) != Some("42501") {
        return Err("Participant boundary check failed".to_owned());
    }

    // Anonymous boundary
    let anon_resp = client
        .get(format!("{url}/rest/v1/jobs?select=id"))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {anon_key}"))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if anon_resp.status().is_success() {
        let arr: Vec<Value> = anon_resp.json().await.unwrap_or_default();
        if !arr.is_empty() {
            return Err("Anonymous actor cannot read private jobs".to_owned());
        }
    }

    // Private calendar event + infinity rejection
    let own_resp = client
        .post(format!("{url}/rest/v1/personal_events"))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", users[0].token))
        .header("Prefer", "return=representation")
        .header("Accept", "application/vnd.pgrst.object+json")
        .json(&json!({
            "title": "Private QA appointment",
            "user_id": users[0].id,
            "starts_at": "2030-01-01T08:00:00Z",
            "ends_at": "2030-01-01T09:00:00Z",
            "time_zone": "Europe/Berlin",
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !own_resp.status().is_success() {
        return Err("Create private calendar event failed".to_owned());
    }
    let own_event: Value = own_resp.json().await.map_err(|e| e.to_string())?;
    let own_event_id = own_event["id"]
        .as_str()
        .ok_or_else(|| "Created personal event missing id".to_owned())?
        .to_owned();

    let last_assign: Vec<Value> = client
        .get(format!(
            "{url}/rest/v1/assignment_sessions?select=ends_at&lecturer_id=eq.{}&order=ends_at.desc&limit=1",
            users[0].id
        ))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .unwrap_or_default();
    let own_end = own_event["ends_at"]
        .as_str()
        .ok_or_else(|| "Created personal event missing ends_at".to_owned())?
        .parse::<Timestamp>()
        .map_err(|e| e.to_string())?;
    let assign_end = last_assign
        .first()
        .and_then(|v| v.get("ends_at"))
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<Timestamp>().ok())
        .unwrap_or(Timestamp::UNIX_EPOCH);
    let probe_start = own_end
        .max(assign_end)
        .checked_add(SignedDuration::from_hours(24))
        .map_err(|e| e.to_string())?
        .to_string();

    let nonfinite_insert = client
        .post(format!("{url}/rest/v1/personal_events"))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", users[0].token))
        .json(&json!({
            "title": "Fictional infinite blocker rejected by the API",
            "user_id": users[0].id,
            "starts_at": probe_start,
            "ends_at": "infinity",
            "time_zone": "Europe/Berlin",
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let nf_ins_json: Value = nonfinite_insert.json().await.unwrap_or_default();
    if nf_ins_json.get("code").and_then(Value::as_str) != Some("23514") {
        return Err("Real HTTP rejects an infinite private interval failed".to_owned());
    }

    let nonfinite_update = client
        .patch(format!(
            "{url}/rest/v1/personal_events?id=eq.{own_event_id}"
        ))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", users[0].token))
        .json(&json!({
            "starts_at": probe_start,
            "ends_at": "infinity",
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let nf_upd_json: Value = nonfinite_update.json().await.unwrap_or_default();
    if nf_upd_json.get("code").and_then(Value::as_str) != Some("23514") {
        return Err("Real HTTP rejects an infinite interval update failed".to_owned());
    }

    for actor in [&users[1], &admin] {
        let other_events: Vec<Value> = client
            .get(format!(
                "{url}/rest/v1/personal_events?select=id&id=eq.{own_event_id}"
            ))
            .header("apikey", &anon_key)
            .header("Authorization", format!("Bearer {}", actor.token))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        if !other_events.is_empty() {
            return Err(
                "Neither another lecturer nor admin can read private appointments".to_owned(),
            );
        }
    }

    // Forged event ownership rejected
    let forged_event = client
        .post(format!("{url}/rest/v1/personal_events"))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", users[0].token))
        .json(&json!({
            "user_id": users[1].id,
            "title": "Forged owner",
            "starts_at": "2030-01-01T10:00:00Z",
            "ends_at": "2030-01-01T11:00:00Z",
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if forged_event.status().is_success() {
        return Err("Forged event ownership rejected check failed".to_owned());
    }

    // Admin password-only AAL1 gate on create_job
    let admin_create = client
        .post(format!("{url}/rest/v1/rpc/create_job"))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", admin.token))
        .json(&json!({ "p_payload": {} }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if admin_create.status().is_success() {
        return Err("Admin mutation with password-only AAL1 session should be rejected".to_owned());
    }

    let own_roles: Vec<Value> = client
        .get(format!("{url}/rest/v1/user_roles?select=*"))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", users[0].token))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    if !own_roles
        .iter()
        .all(|r| r.get("user_id").and_then(Value::as_str) == Some(users[0].id.as_str()))
    {
        return Err("Other actors roles remain private check failed".to_owned());
    }

    // Cleanup UUID-scoped fixtures
    let rooms: Vec<Value> = client
        .get(format!(
            "{url}/rest/v1/chat_rooms?select=id&job_id=eq.{job_id}"
        ))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .unwrap_or_default();
    for room in rooms {
        if let Some(rid) = room.get("id").and_then(Value::as_str) {
            let _ = client
                .delete(format!("{url}/rest/v1/chat_members?room_id=eq.{rid}"))
                .header("apikey", &service_key)
                .header("Authorization", format!("Bearer {service_key}"))
                .send()
                .await;
        }
    }
    let delete_endpoints = [
        format!("{url}/rest/v1/chat_rooms?job_id=eq.{job_id}"),
        format!("{url}/rest/v1/notifications?resource_id=eq.{claim_id}"),
        format!("{url}/rest/v1/claim_events?claim_id=eq.{claim_id}"),
        format!("{url}/rest/v1/assignment_sessions?claim_id=eq.{claim_id}"),
        format!("{url}/rest/v1/job_claims?id=eq.{claim_id}"),
        format!("{url}/rest/v1/job_sessions?job_id=eq.{job_id}"),
        format!("{url}/rest/v1/jobs?id=eq.{job_id}"),
        format!(
            "{url}/rest/v1/contracts?id=in.({})",
            takeover_contracts.join(",")
        ),
    ];
    for ep in delete_endpoints {
        let _ = client
            .delete(&ep)
            .header("apikey", &service_key)
            .header("Authorization", format!("Bearer {service_key}"))
            .send()
            .await;
    }

    let doc_ids = takeover_docs
        .iter()
        .map(|d| d.doc_id.as_str())
        .collect::<Vec<_>>()
        .join(",");
    let ver_ids = takeover_docs
        .iter()
        .map(|d| d.ver_id.as_str())
        .collect::<Vec<_>>()
        .join(",");
    let _ = client
        .patch(format!("{url}/rest/v1/documents?id=in.({doc_ids})"))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .json(&json!({ "current_version_id": null }))
        .send()
        .await;
    let _ = client
        .delete(format!("{url}/rest/v1/document_versions?id=in.({ver_ids})"))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await;
    let _ = client
        .delete(format!("{url}/rest/v1/documents?id=in.({doc_ids})"))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await;
    let _ = client
        .delete(format!(
            "{url}/rest/v1/personal_events?id=eq.{own_event_id}"
        ))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", users[0].token))
        .send()
        .await;
    let _ = client
        .put(format!("{url}/auth/v1/user"))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", users[0].token))
        .json(&json!({ "data": { "role": null, "roles": null } }))
        .send()
        .await;

    println!(
        "PASS: real Supabase Auth/REST, 50 parallel claims/one winner, 5 atomic allocations, one notification, idempotent retry, immutable fees/terms, private calendar incl admin, anonymous/participant boundaries, forged-owner/user-metadata/role escalation, admin password-only authentication gate."
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// --local-functions-ready
// ---------------------------------------------------------------------------

fn decode_jwt_payload(jwt: &str) -> Option<Value> {
    let payload_b64 = jwt.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub async fn run_local_functions_ready(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --local-functions-ready");
        return ExitCode::SUCCESS;
    }
    match local_functions_ready_impl().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn local_functions_ready_impl() -> Result<(), String> {
    let checkout = std::env::current_dir().map_err(|e| format!("cwd error: {e}"))?;
    let env = read_env_file(&checkout.join(".env.test.local"));
    let supa_url = env.get("SUPABASE_URL").ok_or_else(|| {
        "Invitation readiness checks only permit loopback local Supabase.".to_owned()
    })?;
    let url = local_url(supa_url, "Supabase URL").map_err(|_| {
        "Invitation readiness checks only permit loopback local Supabase.".to_owned()
    })?;
    let anon_key = env.get("SUPABASE_ANON_KEY").ok_or_else(|| {
        "A local legacy anonymous JWT is required for the readiness check.".to_owned()
    })?;
    let payload = decode_jwt_payload(anon_key).ok_or_else(|| {
        "A local legacy anonymous JWT is required for the readiness check.".to_owned()
    })?;
    if payload.get("role").and_then(Value::as_str) != Some("anon") {
        return Err("Readiness checks require anonymous credentials only.".to_owned());
    }

    let origin = env
        .get("PORTAL_APP_ORIGIN")
        .cloned()
        .unwrap_or_else(|| "http://127.0.0.1:5173".to_owned());
    let target = url
        .join("/functions/v1/invite-lecturer")
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(45);

    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let remaining = deadline.saturating_duration_since(now);
        let req_timeout = remaining
            .min(Duration::from_secs(3))
            .max(Duration::from_millis(1));
        if let Ok(client) = build_http_client(req_timeout)
            && let Ok(resp) = client
                .post(target.clone())
                .header("Origin", &origin)
                .header("apikey", anon_key)
                .header("Authorization", format!("Bearer {anon_key}"))
                .header("Content-Type", "application/json")
                .body("{}")
                .send()
                .await
            && resp.status().as_u16() == 403
            && let Ok(body) = resp.json::<Value>().await
            && body.get("error").and_then(Value::as_str) == Some("permission_required")
        {
            println!("Local invitation handler is ready; anonymous POST was correctly rejected.");
            return Ok(());
        }

        let pause = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(1));
        if !pause.is_zero() {
            tokio::time::sleep(pause).await;
        }
    }

    Err("Local invitation handler did not become ready within 45 seconds.".to_owned())
}

// ---------------------------------------------------------------------------
// --local-invite-check
// ---------------------------------------------------------------------------

fn extract_callback_links(html: &str) -> Vec<reqwest::Url> {
    let mut links = Vec::new();
    let mut rest = html;
    while let Some(pos) = rest.find("href=\"") {
        let after = &rest[pos + 6..];
        let Some(end) = after.find('"') else {
            break;
        };
        let raw_href = &after[..end];
        let unescaped = raw_href.replace("&amp;", "&");
        if let Ok(url) = reqwest::Url::parse(&unescaped)
            && url.path() == "/auth/callback"
        {
            links.push(url);
        }
        rest = &after[end + 1..];
    }
    links
}

pub async fn run_local_invite_check(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --local-invite-check");
        return ExitCode::SUCCESS;
    }
    match local_invite_check_impl().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn local_invite_check_impl() -> Result<(), String> {
    let checkout = std::env::current_dir().map_err(|e| format!("cwd error: {e}"))?;
    let env = read_env_file(&checkout.join(".env.test.local"));
    let url = env
        .get("SUPABASE_URL")
        .filter(|u| is_loopback_url_any_http(u))
        .ok_or_else(|| "Only local disposable projects are permitted".to_owned())?
        .clone();
    let service_key = env
        .get("SUPABASE_SERVICE_ROLE_KEY")
        .ok_or_else(|| "Missing SUPABASE_SERVICE_ROLE_KEY".to_owned())?
        .clone();
    let anon_key = env
        .get("SUPABASE_ANON_KEY")
        .ok_or_else(|| "Missing SUPABASE_ANON_KEY".to_owned())?
        .clone();
    let password = env
        .get("E2E_PASSWORD")
        .ok_or_else(|| "Missing E2E_PASSWORD".to_owned())?
        .clone();
    let origin = env
        .get("PORTAL_APP_ORIGIN")
        .cloned()
        .unwrap_or_else(|| "http://127.0.0.1:5173".to_owned());
    let mailpit_url = env
        .get("E2E_MAILPIT_URL")
        .cloned()
        .unwrap_or_else(|| "http://127.0.0.1:54324".to_owned());

    let client = build_http_client(Duration::from_secs(15))?;
    let list_json: Value = client
        .get(format!("{url}/auth/v1/admin/users?page=1&per_page=1000"))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let existing = list_json["users"]
        .as_array()
        .and_then(|arr| {
            arr.iter().find(|u| {
                u.get("email").and_then(Value::as_str) == Some("edge-admin@example.invalid")
            })
        })
        .cloned();

    let actor_id = if let Some(user) = existing {
        let id = user["id"]
            .as_str()
            .ok_or_else(|| "Existing edge test admin missing id".to_owned())?
            .to_owned();
        let upd = client
            .put(format!("{url}/auth/v1/admin/users/{id}"))
            .header("apikey", &service_key)
            .header("Authorization", format!("Bearer {service_key}"))
            .json(&json!({ "password": password }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !upd.status().is_success() {
            return Err("Reset dedicated test password failed".to_owned());
        }
        id
    } else {
        let cr = client
            .post(format!("{url}/auth/v1/admin/users"))
            .header("apikey", &service_key)
            .header("Authorization", format!("Bearer {service_key}"))
            .json(&json!({
                "email": "edge-admin@example.invalid",
                "password": password,
                "email_confirm": true,
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let body: Value = cr.json().await.map_err(|e| e.to_string())?;
        body.get("id")
            .or_else(|| body.get("user").and_then(|u| u.get("id")))
            .and_then(Value::as_str)
            .ok_or_else(|| "Create local Edge test admin failed".to_owned())?
            .to_owned()
    };

    let _ = client
        .patch(format!("{url}/rest/v1/profiles?id=eq.{actor_id}"))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .json(&json!({
            "display_name": "Fiktive Edge-QA-Verwaltung",
            "active": true,
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    postgrest_upsert(
        &SupabaseApi {
            client: &client,
            url: &url,
            service_key: &service_key,
        },
        "user_roles",
        Some("user_id,role"),
        false,
        &json!({ "user_id": actor_id, "role": "admin" }),
        "Assign dedicated local admin",
    )
    .await?;

    let signed_in = sign_in_actor(
        &client,
        &url,
        &anon_key,
        "edge-admin@example.invalid",
        &password,
    )
    .await?;
    // Verify password-only AAL1 with no MFA factors.
    if decode_jwt_payload(&signed_in.token)
        .and_then(|p| p.get("aal").and_then(Value::as_str).map(str::to_owned))
        .as_deref()
        != Some("aal1")
    {
        return Err("Expected password-only AAL1 session".to_owned());
    }
    let user_info: Value = client
        .get(format!("{url}/auth/v1/user"))
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", signed_in.token))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    if user_info
        .get("factors")
        .and_then(Value::as_array)
        .is_some_and(|f| !f.is_empty())
    {
        return Err("Expected zero MFA factors for password-only verification".to_owned());
    }

    let email = format!("invite-{}@example.invalid", new_uuid_v4()?);
    let body = json!({
        "email": email,
        "display_name": "Fiktive eingeladene QA-Lehrkraft",
        "idempotency_key": new_uuid_v4()?,
    });
    let invite_url = format!("{url}/functions/v1/invite-lecturer");

    let options_resp = client
        .request(reqwest::Method::OPTIONS, &invite_url)
        .header("Origin", &origin)
        .header("Access-Control-Request-Method", "POST")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !matches!(options_resp.status().as_u16(), 200 | 204) {
        return Err(format!(
            "Unexpected OPTIONS status {}",
            options_resp.status()
        ));
    }
    let acao = options_resp
        .headers()
        .get("access-control-allow-origin")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if acao != origin && acao != "*" {
        return Err("CORS preflight missing Access-Control-Allow-Origin".to_owned());
    }

    let resp = client
        .post(&invite_url)
        .header("Content-Type", "application/json")
        .header("Origin", &origin)
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", signed_in.token))
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let acao_post = resp
        .headers()
        .get("access-control-allow-origin")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let result: Value = resp.json().await.map_err(|e| e.to_string())?;
    if status != 200 {
        return Err(format!("Local invite function HTTP {status}: {result}"));
    }
    if result.get("status").and_then(Value::as_str) != Some("sent")
        || (acao_post != origin && acao_post != "*")
    {
        return Err("Unexpected invite response".to_owned());
    }
    let invitation_id = result["invitation_id"]
        .as_str()
        .ok_or_else(|| "missing invitation_id".to_owned())?
        .to_owned();

    let retry_resp = client
        .post(&invite_url)
        .header("Content-Type", "application/json")
        .header("Origin", &origin)
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", signed_in.token))
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if retry_resp.status().as_u16() != 200 {
        return Err("Invite retry did not return HTTP 200".to_owned());
    }
    let retry_json: Value = retry_resp.json().await.map_err(|e| e.to_string())?;
    if retry_json.get("invitation_id").and_then(Value::as_str) != Some(invitation_id.as_str())
        || !matches!(
            retry_json.get("status").and_then(Value::as_str),
            Some("sent" | "already_sent")
        )
    {
        return Err("Invite idempotent retry mismatch".to_owned());
    }

    let mut conflict_body = body.clone();
    conflict_body["email"] = Value::String(format!("duplicate-{email}"));
    let conflict_resp = client
        .post(&invite_url)
        .header("Content-Type", "application/json")
        .header("Origin", &origin)
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", signed_in.token))
        .json(&conflict_body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if conflict_resp.status().as_u16() != 409 {
        return Err("Expected HTTP 409 on conflicting idempotency key".to_owned());
    }

    let listed: Value = client
        .get(format!("{url}/auth/v1/admin/users?page=1&per_page=1000"))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let invited = listed["users"]
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|u| u.get("email").and_then(Value::as_str) == Some(email.as_str()))
        })
        .ok_or_else(|| "Actual invited account does not exist".to_owned())?;
    let invited_id = invited["id"]
        .as_str()
        .ok_or_else(|| "Invited account missing id".to_owned())?;

    let roles: Vec<Value> = client
        .get(format!(
            "{url}/rest/v1/user_roles?select=*&user_id=eq.{invited_id}"
        ))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let role_names: Vec<&str> = roles
        .iter()
        .filter_map(|r| r.get("role").and_then(Value::as_str))
        .collect();
    if role_names != ["lecturer"] {
        return Err("Invited account role mismatch".to_owned());
    }

    let profile: Value = client
        .get(format!(
            "{url}/rest/v1/profiles?select=display_name&id=eq.{invited_id}"
        ))
        .header("apikey", &service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .header("Accept", "application/vnd.pgrst.object+json")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    if profile.get("display_name").and_then(Value::as_str)
        != Some("Fiktive eingeladene QA-Lehrkraft")
    {
        return Err("Invited profile display_name mismatch".to_owned());
    }

    let mut matching_messages = Vec::new();
    for _ in 0..20 {
        let inbox: Value = client
            .get(format!("{mailpit_url}/api/v1/messages"))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        matching_messages = inbox["messages"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|m| {
                m.get("To").and_then(Value::as_array).is_some_and(|tos| {
                    tos.iter()
                        .any(|to| to.get("Address").and_then(Value::as_str) == Some(email.as_str()))
                })
            })
            .collect();
        if !matching_messages.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if matching_messages.len() != 1 {
        return Err(format!(
            "Expected 1 invitation in local Mailpit, found {}",
            matching_messages.len()
        ));
    }

    let msg_id = matching_messages[0]["ID"]
        .as_str()
        .ok_or_else(|| "missing Mailpit message ID".to_owned())?;
    let message: Value = client
        .get(format!("{mailpit_url}/api/v1/message/{msg_id}"))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let html = message["HTML"].as_str().unwrap_or("");
    let callbacks = extract_callback_links(html);
    if callbacks.len() != 1 {
        return Err(format!(
            "Custom invitation email must contain exactly one acceptance link, found {}",
            callbacks.len()
        ));
    }
    let expected_origin = reqwest::Url::parse(&origin).map_err(|e| e.to_string())?;
    let cb = &callbacks[0];
    if cb.origin() != expected_origin.origin() {
        return Err("Invitation callback origin mismatch".to_owned());
    }
    let type_param = cb
        .query_pairs()
        .find(|(k, _)| k == "type")
        .map(|(_, v)| v.into_owned());
    let token_hash = cb
        .query_pairs()
        .find(|(k, _)| k == "token_hash")
        .map(|(_, v)| v.into_owned());
    if type_param.as_deref() != Some("invite") || token_hash.as_deref().is_none_or(str::is_empty) {
        return Err("Custom template missing type=invite or token_hash".to_owned());
    }

    let denied = client
        .post(&invite_url)
        .header("Content-Type", "application/json")
        .header("Origin", "https://untrusted.example.invalid")
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", signed_in.token))
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if denied.status().as_u16() != 403 {
        return Err("Untrusted origin was not denied with HTTP 403".to_owned());
    }

    println!(
        "PASS: actual local Edge runtime, password-only admin session, CORS preflight, durable invitation+lecturer role+profile, idempotent retry and exactly one Mailpit email with custom token-hash callback, denied untrusted origin. No real email sent."
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// --local-preview-admin
// ---------------------------------------------------------------------------

const PREVIEW_ADMIN_EMAIL: &str = "local-preview-admin@example.invalid";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PreviewMarker {
    pub id: String,
    pub token: String,
}

fn is_uuid_v4_lower(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && UserId::from_str(s).is_ok()
        && !s.bytes().any(|c| c.is_ascii_uppercase())
        && b[14] == b'4'
        && matches!(b[19], b'8' | b'9' | b'a' | b'b')
}

pub fn preview_identity(
    cwd: &Path,
    config: &ProjectConfig,
    owner: &Value,
    api: &str,
    labels: &Value,
) -> Result<String, String> {
    let source = fs::canonicalize(cwd).map_err(|_| {
        "Refusing local preview admin outside its owned loopback project.".to_owned()
    })?;
    let base = source.parent().ok_or_else(|| {
        "Refusing local preview admin outside its owned loopback project.".to_owned()
    })?;
    let local = base.parent().ok_or_else(|| {
        "Refusing local preview admin outside its owned loopback project.".to_owned()
    })?;
    let checkout_raw = local.parent().ok_or_else(|| {
        "Refusing local preview admin outside its owned loopback project.".to_owned()
    })?;
    let checkout = fs::canonicalize(checkout_raw).map_err(|_| {
        "Refusing local preview admin outside its owned loopback project.".to_owned()
    })?;

    let checkout_str = checkout.to_string_lossy();
    let expected = format!(
        "luminovia-portal-github-{}",
        &sha256_hex(checkout_str.as_bytes())[..12]
    );
    let endpoint = reqwest::Url::parse(api).map_err(|_| {
        "Refusing local preview admin outside its owned loopback project.".to_owned()
    })?;
    let endpoint_origin = format!(
        "{}://{}:{}",
        endpoint.scheme(),
        endpoint.host_str().unwrap_or(""),
        endpoint.port_or_known_default().unwrap_or(0)
    );

    let ok = source.file_name().and_then(|n| n.to_str()) == Some("source")
        && base.file_name().and_then(|n| n.to_str()) == Some("github-preview")
        && local.file_name().and_then(|n| n.to_str()) == Some(".local")
        && owner.get("version").and_then(Value::as_u64) == Some(1)
        && owner.get("checkout").and_then(Value::as_str) == Some(checkout_str.as_ref())
        && owner.get("project").and_then(Value::as_str) == Some(expected.as_str())
        && owner.get("repository").and_then(Value::as_str)
            == Some(
                "https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool.git",
            )
        && config.id == expected
        && config.api == 64321
        && config.database == 64322
        && config.site == "http://127.0.0.1:5373"
        && endpoint_origin == "http://127.0.0.1:64321"
        && endpoint.path() == "/"
        && endpoint.query().is_none()
        && endpoint.fragment().is_none()
        && endpoint.username().is_empty()
        && endpoint.password().is_none()
        && labels
            .get("com.supabase.cli.project")
            .and_then(Value::as_str)
            == Some(expected.as_str())
        && labels
            .get("com.supabase.cli.workdir")
            .and_then(Value::as_str)
            == Some(source.to_string_lossy().as_ref());

    if !ok {
        return Err("Refusing local preview admin outside its owned loopback project.".to_owned());
    }
    Ok(expected)
}

fn read_preview_marker(path: &Path) -> Result<Option<PreviewMarker>, String> {
    let mut file = match open_nofollow_readonly(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Unsafe preview bootstrap marker: {e}")),
    };
    let meta = file
        .metadata()
        .map_err(|_| "Unsafe preview bootstrap marker.".to_owned())?;
    if !check_regular_owned_single_link(&meta, true) || meta.len() > 512 {
        return Err("Unsafe preview bootstrap marker.".to_owned());
    }
    let mut raw = String::new();
    file.read_to_string(&mut raw)
        .map_err(|_| "Unsafe preview bootstrap marker.".to_owned())?;
    let marker: PreviewMarker =
        serde_json::from_str(&raw).map_err(|_| "Invalid preview bootstrap marker.".to_owned())?;
    if !is_uuid_v4_lower(&marker.id) || !is_hex_str(&marker.token, 64) {
        return Err("Invalid preview bootstrap marker.".to_owned());
    }
    Ok(Some(marker))
}

fn create_preview_marker(path: &Path, marker: &PreviewMarker) -> Result<(), String> {
    let tmp = PathBuf::from(format!("{}.{}.tmp", path.display(), random_hex(12)?));
    let mut file = open_private_new(&tmp, 0o600)
        .map_err(|e| format!("failed to create preview marker temp file: {e}"))?;
    let payload = format!(
        "{}\n",
        serde_json::to_string(marker).map_err(|e| e.to_string())?
    );
    let write_res = (|| -> Result<(), String> {
        file.write_all(payload.as_bytes())
            .map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        fs::hard_link(&tmp, path).map_err(|e| e.to_string())?;
        Ok(())
    })();
    let _ = fs::remove_file(&tmp);
    write_res
}

pub fn preview_admin_sql(marker: &PreviewMarker) -> Result<String, String> {
    if !is_uuid_v4_lower(&marker.id) || !is_hex_str(&marker.token, 64) {
        return Err("Invalid preview bootstrap identity.".to_owned());
    }
    let id = &marker.id;
    let token = &marker.token;
    Ok(format!(
        "begin;\nset local search_path=pg_catalog;\nselect raw_app_meta_data #>> '{{luminovia_preview_bootstrap,state}}' = 'pending' as needs_setup\nfrom auth.users\nwhere id = '{id}'::uuid and email = '{PREVIEW_ADMIN_EMAIL}'\n  and raw_app_meta_data #>> '{{luminovia_preview_bootstrap,token}}' = '{token}'\n  and raw_app_meta_data #>> '{{luminovia_preview_bootstrap,state}}' in ('pending','complete')\nfor update\n\\gset\n\\if :needs_setup\ninsert into public.profiles (id, display_name, locale, time_zone, active)\nvalues ('{id}'::uuid, 'Lokale Testverwaltung', 'de', 'Europe/Berlin', true)\non conflict (id) do update set display_name = excluded.display_name,\n  locale = excluded.locale, time_zone = excluded.time_zone, active = excluded.active;\ninsert into public.user_roles (user_id, role) values ('{id}'::uuid, 'admin')\non conflict (user_id, role) do nothing;\nupdate auth.users set encrypted_password = extensions.crypt('admin', extensions.gen_salt('bf')),\n  raw_app_meta_data = jsonb_set(raw_app_meta_data, '{{luminovia_preview_bootstrap,state}}', '\"complete\"'::jsonb)\nwhere id = '{id}'::uuid returning id as completed_id\n\\gset\n\\endif\ncommit;\n"
    ))
}

pub async fn run_local_preview_admin(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --local-preview-admin");
        return ExitCode::SUCCESS;
    }
    match local_preview_admin_impl().await {
        Ok(changed) => {
            println!("{}", json!({ "provisioned": changed }));
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn local_preview_admin_impl() -> Result<bool, String> {
    let cwd = std::env::current_dir().map_err(|e| format!("cwd error: {e}"))?;
    let config = project_config(&cwd)?;
    let is_github_preview = config
        .id
        .strip_prefix("luminovia-portal-github-")
        .is_some_and(|s| is_hex_str(s, 12));
    if !is_github_preview {
        return Ok(false);
    }
    require_legacy_startup()?;
    let env = read_env_file(&cwd.join(".env.test.local"));
    let owner_raw = fs::read_to_string(cwd.join("../owner.json"))
        .map_err(|e| format!("failed to read ../owner.json: {e}"))?;
    let owner: Value = serde_json::from_str(&owner_raw).map_err(|e| e.to_string())?;
    let container = format!("supabase_db_{}", config.id);
    let inspected_raw = run_command_capture(
        Path::new("docker"),
        &["inspect", &container],
        None,
        None,
        None,
    )?;
    let inspected: Vec<Value> = serde_json::from_str(&inspected_raw).map_err(|e| e.to_string())?;
    let labels = inspected
        .first()
        .and_then(|v| v.get("Config"))
        .and_then(|c| c.get("Labels"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let api_url = env
        .get("SUPABASE_URL")
        .ok_or_else(|| "Missing SUPABASE_URL".to_owned())?;
    let service_key = env
        .get("SUPABASE_SERVICE_ROLE_KEY")
        .ok_or_else(|| "Missing SUPABASE_SERVICE_ROLE_KEY".to_owned())?;

    let project = preview_identity(&cwd, &config, &owner, api_url, &labels)?;
    if container != format!("supabase_db_{project}") {
        return Err("Mismatched local preview database.".to_owned());
    }

    let marker_path = cwd.join(".local/preview-admin-bootstrap.json");
    let client = build_http_client(Duration::from_secs(10))?;
    let listed: Value = client
        .get(format!(
            "{api_url}/auth/v1/admin/users?page=1&per_page=1000"
        ))
        .header("apikey", service_key)
        .header("Authorization", format!("Bearer {service_key}"))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let users = listed
        .get("users")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut marker = read_preview_marker(&marker_path)?;
    let account = if let Some(ref m) = marker {
        users
            .iter()
            .find(|u| u.get("id").and_then(Value::as_str) == Some(m.id.as_str()))
            .cloned()
    } else {
        users
            .iter()
            .find(|u| u.get("email").and_then(Value::as_str) == Some(PREVIEW_ADMIN_EMAIL))
            .cloned()
    };

    if account.is_some() && marker.is_none() {
        return Ok(false);
    }
    if marker.is_some()
        && account.is_none()
        && users
            .iter()
            .any(|u| u.get("email").and_then(Value::as_str) == Some(PREVIEW_ADMIN_EMAIL))
    {
        return Err(
            "Preview administrator exists without matching bootstrap ownership.".to_owned(),
        );
    }

    let marker = match marker.take() {
        Some(m) => m,
        None => {
            let m = PreviewMarker {
                id: new_uuid_v4()?,
                token: random_hex(32)?,
            };
            create_preview_marker(&marker_path, &m)?;
            m
        }
    };

    let acc = match account {
        Some(acc) => acc,
        None => {
            let temp_pw = format!("Local!{}Aa9", random_hex(20)?);
            let resp = client
                .post(format!("{api_url}/auth/v1/admin/users"))
                .header("apikey", service_key)
                .header("Authorization", format!("Bearer {service_key}"))
                .json(&json!({
                    "id": marker.id,
                    "email": PREVIEW_ADMIN_EMAIL,
                    "password": temp_pw,
                    "email_confirm": true,
                    "app_metadata": {
                        "luminovia_preview_bootstrap": {
                            "token": marker.token,
                            "state": "pending",
                        }
                    }
                }))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!(
                    "Create preview admin failed: HTTP {}",
                    resp.status()
                ));
            }
            let body: Value = resp.json().await.map_err(|e| e.to_string())?;
            body.get("user").cloned().unwrap_or(body)
        }
    };
    let bootstrap = acc
        .get("app_metadata")
        .and_then(|m| m.get("luminovia_preview_bootstrap"));
    if acc.get("id").and_then(Value::as_str) != Some(marker.id.as_str())
        || bootstrap
            .and_then(|b| b.get("token"))
            .and_then(Value::as_str)
            != Some(marker.token.as_str())
    {
        return Err(
            "Preview administrator exists without matching bootstrap ownership.".to_owned(),
        );
    }
    let state = bootstrap
        .and_then(|b| b.get("state"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if state == "complete" {
        return Ok(false);
    }
    if acc.get("email").and_then(Value::as_str) != Some(PREVIEW_ADMIN_EMAIL) {
        return Err("Pending preview account email changed.".to_owned());
    }
    if state != "pending" {
        return Err("Invalid preview bootstrap state.".to_owned());
    }

    let sql = preview_admin_sql(&marker)?;
    let _ = run_command_capture(
        Path::new("docker"),
        &[
            "exec",
            "-i",
            &container,
            "psql",
            "-U",
            "postgres",
            "-d",
            "postgres",
            "-X",
            "-q",
            "-v",
            "ON_ERROR_STOP=1",
        ],
        None,
        None,
        Some(sql.as_bytes()),
    )?;
    Ok(true)
}

// ---------------------------------------------------------------------------
// --local-capture
// ---------------------------------------------------------------------------

const PLAYWRIGHT_CAPTURE_SCRIPT: &str = r#"import {chromium, devices} from "@playwright/test";
const baseURL = process.env.E2E_BASE_URL ?? "http://127.0.0.1:5173";
const browser = await chromium.launch();
try {
    for (const [name, device] of [
        ["desktop-chromium", {viewport: {width: 1440, height: 1000}}],
        ["mobile-chromium", devices["Pixel 7"]],
    ]) {
        const context = await browser.newContext({...device, baseURL});
        const page = await context.newPage();
        await page.goto("/login");
        await page.evaluate(() => document.fonts.ready);
        await page.screenshot({ path: `.local/screenshots/${name}-login.png`, fullPage: true });
        await page.getByLabel("E-Mail", {exact: true}).fill(process.env.E2E_LECTURER_EMAIL);
        await page.getByLabel("Passwort", {exact: true}).fill(process.env.E2E_PASSWORD);
        await page.getByRole("button", {name: "Anmelden", exact: true}).click();
        await page.getByRole("heading", {name: /Schön, dass du da bist/}).waitFor();
        await page.getByText("Python – Grundlagen in fünf Tagen", {exact: true}).first().waitFor();
        await page.evaluate(() => document.fonts.ready);
        await page.screenshot({ path: `.local/screenshots/${name}-dashboard.png`, fullPage: true });
        await page.goto("/jobs");
        await page.getByRole("searchbox", {name: "Stellen durchsuchen", exact: true}).waitFor();
        await page.getByRole("link", {name: "Python – Grundlagen in fünf Tagen", exact: true}).waitFor();
        await page.screenshot({ path: `.local/screenshots/${name}-jobs.png`, fullPage: true });
        await page.goto("/calendar");
        await page.getByRole("button", {name: "Privaten Termin hinzufügen", exact: true}).waitFor();
        await page.locator(".fc").waitFor();
        await page.screenshot({ path: `.local/screenshots/${name}-calendar.png`, fullPage: true });
        await page.goto("/profile");
        await page.getByLabel("Über mich (Deutsch)", {exact: true}).waitFor();
        await page.getByLabel("Sprache", {exact: true}).selectOption("en");
        await page.getByLabel("Theme", {exact: true}).selectOption("dark");
        await page.evaluate(async () => {
            void getComputedStyle(document.documentElement).color;
            await Promise.all(
                document.getAnimations()
                    .filter((animation) => animation.effect?.getTiming().iterations !== Infinity)
                    .map((animation) => animation.finished.catch(() => undefined)),
            );
        });
        await page.screenshot({ path: `.local/screenshots/${name}-profile-dark-en.png`, fullPage: true });
        await context.close();
    }
} finally {
    await browser.close();
}
console.log("Captured fresh local desktop/mobile login, dashboard, jobs, calendar and English dark profile. No profile, calendar or job records were changed.");
"#;

pub async fn run_local_capture(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --local-capture");
        return ExitCode::SUCCESS;
    }
    let Ok(checkout) = std::env::current_dir() else {
        eprintln!("cwd error");
        return ExitCode::FAILURE;
    };
    let env = read_env_file(&checkout.join(".env.test.local"));
    let base_url = std::env::var("E2E_BASE_URL")
        .ok()
        .or_else(|| env.get("E2E_BASE_URL").cloned())
        .unwrap_or_else(|| "http://127.0.0.1:5173".to_owned());
    if !is_loopback_url_any_http(&base_url) {
        eprintln!("Local screenshot capture only permits loopback frontend URLs.");
        return ExitCode::FAILURE;
    }
    if let Err(err) = fs::create_dir_all(checkout.join(".local/screenshots")) {
        eprintln!("failed to create .local/screenshots: {err}");
        return ExitCode::FAILURE;
    }

    let mut cmd = Command::new("node");
    cmd.arg("--input-type=module")
        .arg("-")
        .current_dir(&checkout)
        .env("E2E_BASE_URL", &base_url);
    if let Some(email) = env.get("E2E_LECTURER_EMAIL") {
        cmd.env("E2E_LECTURER_EMAIL", email);
    }
    if let Some(pw) = env.get("E2E_PASSWORD") {
        cmd.env("E2E_PASSWORD", pw);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            eprintln!("failed to launch node for Playwright capture: {err}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(PLAYWRIGHT_CAPTURE_SCRIPT.as_bytes());
    }
    match child.wait() {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(_) | Err(_) => ExitCode::FAILURE,
    }
}

// ---------------------------------------------------------------------------
// Academy helpers & --academy-installation & --academy-health
// ---------------------------------------------------------------------------

fn require_private_academy_runtime(root: &Path, allow_root: bool) -> Result<(), String> {
    if !root.is_absolute() || !same_canonical_path(root) {
        return Err("academy_database_runtime_path".to_owned());
    }
    let meta =
        fs::symlink_metadata(root).map_err(|_| "academy_database_runtime_path".to_owned())?;
    if !meta.is_dir() || !check_owned_metadata(&meta, allow_root, true) {
        return Err("academy_database_runtime_path".to_owned());
    }
    Ok(())
}

fn read_academy_operator_input(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    if !path.is_absolute() {
        return Err("academy_staging_absolute_input".to_owned());
    }
    let mut file =
        open_nofollow_readonly(path).map_err(|_| "academy_staging_input_file".to_owned())?;
    let before = file
        .metadata()
        .map_err(|_| "academy_staging_input_file".to_owned())?;
    if !check_regular_owned_single_link(&before, false)
        || before.len() < 1
        || before.len() > limit as u64
    {
        return Err("academy_staging_input_file".to_owned());
    }
    let mut buf = Vec::with_capacity(before.len() as usize);
    file.read_to_end(&mut buf)
        .map_err(|_| "academy_staging_input_changed".to_owned())?;
    let after = file
        .metadata()
        .map_err(|_| "academy_staging_input_changed".to_owned())?;
    if buf.len() != before.len() as usize || metadata_identity(&before) != metadata_identity(&after)
    {
        return Err("academy_staging_input_changed".to_owned());
    }
    Ok(buf)
}

fn read_runtime_handoff_file(path: &Path, private_file: bool) -> Result<Vec<u8>, String> {
    if !path.is_absolute() || !same_canonical_path(path) {
        return Err("academy_runtime_handoff_path".to_owned());
    }
    let mut file =
        open_nofollow_readonly(path).map_err(|_| "academy_runtime_handoff_file".to_owned())?;
    let before = file
        .metadata()
        .map_err(|_| "academy_runtime_handoff_file".to_owned())?;
    let owner_ok = if private_file {
        check_regular_owned_single_link(&before, true)
    } else {
        check_owned_metadata(&before, true, false) && before.is_file()
    };
    if !owner_ok || before.len() < 1 || before.len() > 16_384 {
        return Err("academy_runtime_handoff_file".to_owned());
    }
    let mut buf = Vec::with_capacity(before.len() as usize);
    file.read_to_end(&mut buf)
        .map_err(|_| "academy_runtime_handoff_changed".to_owned())?;
    let after = file
        .metadata()
        .map_err(|_| "academy_runtime_handoff_changed".to_owned())?;
    if buf.len() != before.len() as usize || metadata_identity(&before) != metadata_identity(&after)
    {
        return Err("academy_runtime_handoff_changed".to_owned());
    }
    Ok(buf)
}

fn require_academy_operator(binary: &Path) -> Result<(), String> {
    if !binary.is_absolute() || !same_canonical_path(binary) {
        return Err("academy_native_operator_required".to_owned());
    }
    let meta =
        fs::symlink_metadata(binary).map_err(|_| "academy_native_operator_required".to_owned())?;
    if !meta.is_file() || !check_owned_metadata(&meta, true, false) {
        return Err("academy_native_operator_required".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (meta.mode() & 0o6022) != 0 {
            return Err("academy_native_operator_required".to_owned());
        }
    }
    Ok(())
}

fn sibling_or_env_binary(env_var: &str, default_name: &str) -> Result<PathBuf, String> {
    if let Ok(configured) = std::env::var(env_var)
        && !configured.is_empty()
    {
        let p = PathBuf::from(configured);
        require_academy_operator(&p)?;
        return Ok(p);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        #[cfg(windows)]
        let candidate = dir.join(format!("{default_name}.exe"));
        #[cfg(not(windows))]
        let candidate = dir.join(default_name);
        if candidate.exists() {
            require_academy_operator(&candidate)?;
            return Ok(candidate);
        }
    }
    Err("academy_native_operator_required".to_owned())
}

fn spki_pem_and_der_b64(public_key_bytes: &[u8]) -> Result<(String, String), String> {
    let text = std::str::from_utf8(public_key_bytes)
        .map_err(|_| "academy_licence_key".to_owned())?
        .trim();
    if let Some(body) = text
        .strip_prefix("-----BEGIN PUBLIC KEY-----")
        .and_then(|s| s.strip_suffix("-----END PUBLIC KEY-----"))
    {
        let clean: String = body.chars().filter(|c| !c.is_whitespace()).collect();
        let der = STANDARD
            .decode(&clean)
            .map_err(|_| "academy_licence_key".to_owned())?;
        Ok((format!("{text}\n"), URL_SAFE_NO_PAD.encode(der)))
    } else {
        Err("academy_licence_key".to_owned())
    }
}

fn verify_academy_licence_offline(
    binary: &Path,
    envelope: &str,
    public_key_pem: &str,
    installation_id: &str,
    edition: &str,
    release_commit: &str,
    now_ms: i64,
) -> Result<Value, String> {
    if envelope.len() > 16384 {
        return Err("academy_licence_encoding".to_owned());
    }
    if !is_valid_uuid(installation_id)
        || !matches!(edition, "customer-self-hosted" | "customer-managed")
        || !is_hex_str(release_commit, 40)
    {
        return Err("academy_licence_binding".to_owned());
    }
    let payload = json!({
        "installation_id": installation_id,
        "edition": edition,
        "release_commit": release_commit,
        "envelope": envelope,
        "observed_ms": now_ms,
    })
    .to_string();
    let env = vec![(
        "PORTAL_ACADEMY_VERIFY_KEY".to_owned(),
        public_key_pem.to_owned(),
    )];
    let stdout = run_command_capture(
        binary,
        &["--verify-licence"],
        None,
        Some(&env),
        Some(payload.as_bytes()),
    )
    .map_err(|_| "academy_licence_rejected".to_owned())?;
    let parsed: Value =
        serde_json::from_str(&stdout).map_err(|_| "academy_licence_rejected".to_owned())?;
    let state = parsed.get("state").and_then(Value::as_str).unwrap_or("");
    let terms = parsed.get("terms");
    let bound = terms.is_some_and(|t| {
        t.get("installation_id").and_then(Value::as_str) == Some(installation_id)
            && t.get("edition").and_then(Value::as_str) == Some(edition)
            && t.get("release_commit").and_then(Value::as_str) == Some(release_commit)
    });
    if !matches!(state, "not-yet-valid" | "active" | "grace" | "expired") || !bound {
        return Err("academy_licence_binding".to_owned());
    }
    Ok(parsed)
}

fn academy_mail_profile(env: &BTreeMap<String, String>) -> Result<Option<Value>, String> {
    let dir_keys = [
        "ACADEMY_MAIL_SOCKET_DIR",
        "ACADEMY_MAIL_CREDENTIAL_DIR",
        "ACADEMY_MAIL_BINARY_DIR",
    ];
    let id_keys = ["ACADEMY_MAIL_WORKER_UID", "ACADEMY_MAIL_WORKER_GID"];
    let any_present = dir_keys
        .iter()
        .chain(id_keys.iter())
        .any(|k| env.contains_key(*k));
    if !any_present {
        return Ok(None);
    }
    let mut resolved_dirs = Vec::with_capacity(3);
    for key in dir_keys {
        let Some(p) = env.get(key) else {
            return Err("academy_mail_profile_invalid".to_owned());
        };
        if !p.starts_with('/')
            || p.trim() != p
            || p.contains('\\')
            || p.contains('$')
            || p.bytes().any(|b| b < 0x20 || b == 0x7f)
            || p.split('/').any(|seg| seg == "..")
            || p == "/"
        {
            return Err("academy_mail_profile_invalid".to_owned());
        }
        resolved_dirs.push(p.trim_end_matches('/').to_owned());
    }
    for key in id_keys {
        let Some(v) = env.get(key) else {
            return Err("academy_mail_profile_invalid".to_owned());
        };
        let Ok(n) = v.parse::<u64>() else {
            return Err("academy_mail_profile_invalid".to_owned());
        };
        if v.starts_with('0') || n == 0 || n >= 4_294_967_295 {
            return Err("academy_mail_profile_invalid".to_owned());
        }
    }
    Ok(Some(json!({
        "socket": resolved_dirs[0],
        "credentials": resolved_dirs[1],
        "binaries": resolved_dirs[2],
    })))
}

fn validated_brand_text(s: &str, max_len: usize) -> Option<&str> {
    if s.is_empty() || s.chars().count() > max_len {
        return None;
    }
    if s.chars().any(|c| {
        c.is_control()
            || matches!(c, '<' | '>' | '\u{00ad}' | '\u{061c}' | '\u{feff}')
            || ('\u{200b}'..='\u{200f}').contains(&c)
            || ('\u{202a}'..='\u{202e}').contains(&c)
            || ('\u{2060}'..='\u{206f}').contains(&c)
    }) {
        return None;
    }
    Some(s)
}

fn validated_brand_color(s: &str) -> Option<&str> {
    let hex = s.strip_prefix('#')?;
    if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(s)
    } else {
        None
    }
}

fn read_staged_academy_document_brand(
    root: &Path,
    installation_id: &str,
    edition: &str,
    release_commit: &str,
) -> Result<Value, String> {
    require_private_academy_runtime(root, false)?;
    let browser = root.join("browser");
    let staged = browser.join("current");
    if !same_canonical_path(&staged) {
        return Err("academy_database_staged_manifest_path".to_owned());
    }
    let receipt_path = browser.join("release.json");
    let first = read_academy_operator_input(&receipt_path, 16_384)?;
    let receipt: Value = serde_json::from_slice(&first).map_err(|e| e.to_string())?;
    let rel = receipt.get("release");
    if rel
        .and_then(|r| r.get("installation_id"))
        .and_then(Value::as_str)
        != Some(installation_id)
        || rel.and_then(|r| r.get("edition")).and_then(Value::as_str) != Some(edition)
        || rel
            .and_then(|r| r.get("source_revision"))
            .and_then(Value::as_str)
            != Some(release_commit)
    {
        return Err("academy_database_runtime_release_mismatch".to_owned());
    }
    let bytes = read_academy_operator_input(&staged.join("manifest.webmanifest"), 16_384)?;
    if first != read_academy_operator_input(&receipt_path, 16_384)? {
        return Err("academy_database_staged_manifest_changed".to_owned());
    }
    if let Some(expected_hash) = receipt.get("brand_manifest_sha256").and_then(Value::as_str)
        && sha256_hex(&bytes) != expected_hash
    {
        return Err("academy_database_staged_manifest_changed".to_owned());
    }
    let manifest: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let name = manifest
        .get("name")
        .and_then(Value::as_str)
        .and_then(|s| validated_brand_text(s, 72))
        .ok_or_else(|| "invalid brand name".to_owned())?;
    let short_name = manifest
        .get("short_name")
        .and_then(Value::as_str)
        .and_then(|s| validated_brand_text(s, 20))
        .ok_or_else(|| "invalid brand short_name".to_owned())?;
    let theme_color = manifest
        .get("theme_color")
        .and_then(Value::as_str)
        .and_then(validated_brand_color)
        .ok_or_else(|| "invalid brand theme_color".to_owned())?
        .to_ascii_lowercase();
    Ok(json!({
        "name": name,
        "short_name": short_name,
        "theme_color": theme_color,
    }))
}

#[cfg(unix)]
fn match_compose_socket(
    compose_cmd: &[String],
    host: &str,
    port: &str,
    database: &str,
) -> Result<(), String> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let port_num = port
        .parse::<u16>()
        .ok()
        .filter(|p| *p >= 1)
        .ok_or_else(|| "academy_native_socket_required".to_owned())?;
    if database != "postgres" || !same_canonical_path(Path::new(host)) {
        return Err("academy_native_socket_required".to_owned());
    }
    let name = format!(".s.PGSQL.{port_num}");
    let socket_path = Path::new(host).join(&name);
    let meta = fs::symlink_metadata(&socket_path)
        .map_err(|_| "academy_native_socket_required".to_owned())?;
    if !meta.file_type().is_socket() {
        return Err("academy_native_socket_required".to_owned());
    }
    let mut args = vec!["--host=unix:///var/run/docker.sock".to_owned()];
    args.extend(compose_cmd.iter().cloned());
    args.push("stat".to_owned());
    args.push("-Lc".to_owned());
    args.push("%d:%i".to_owned());
    args.push(format!("/var/run/postgresql/{name}"));
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = run_command_capture(Path::new("docker"), &arg_refs, None, None, None)
        .map_err(|_| "academy_native_socket_mismatch".to_owned())?;
    let expected = format!("{}:{}", meta.dev(), meta.ino());
    if out.trim() != expected {
        return Err("academy_native_socket_mismatch".to_owned());
    }
    Ok(())
}

#[cfg(not(unix))]
fn match_compose_socket(
    _compose_cmd: &[String],
    _host: &str,
    _port: &str,
    _database: &str,
) -> Result<(), String> {
    Err("academy_native_socket_required".to_owned())
}

struct AcademyOperatorRequest<'a> {
    binary: &'a Path,
    compose_cmd: Option<&'a [String]>,
    public_key_pem: &'a str,
    installation_id: &'a str,
    edition: &'a str,
    release_commit: &'a str,
    envelope: &'a str,
    command: Value,
}

fn invoke_academy_operator(req: AcademyOperatorRequest<'_>) -> Result<Value, String> {
    let AcademyOperatorRequest {
        binary,
        compose_cmd,
        public_key_pem,
        installation_id,
        edition,
        release_commit,
        envelope,
        mut command,
    } = req;
    let pghost = std::env::var("PGHOST").unwrap_or_default();
    let pgdatabase = std::env::var("PGDATABASE").unwrap_or_default();
    let pguser = std::env::var("PGUSER").unwrap_or_default();
    let pgport = std::env::var("PGPORT").unwrap_or_else(|_| "5432".to_owned());
    if pghost.is_empty()
        || !Path::new(&pghost).is_absolute()
        || pguser.is_empty()
        || pgdatabase.is_empty()
        || ["PGHOSTADDR", "PGOPTIONS", "PGSERVICE"]
            .iter()
            .any(|k| std::env::var_os(k).is_some())
    {
        return Err("academy_installation_database_rejected".to_owned());
    }
    if compose_cmd.is_some() && command.get("first_profile").is_some_and(|v| !v.is_null()) {
        return Err("academy_profile_requires_native_handover".to_owned());
    }
    if let Some(cmd) = compose_cmd {
        match_compose_socket(cmd, &pghost, &pgport, &pgdatabase)?;
    }

    command["installation_id"] = Value::String(installation_id.to_owned());
    command["edition"] = Value::String(edition.to_owned());
    command["release_commit"] = Value::String(release_commit.to_owned());
    command["envelope"] = Value::String(envelope.to_owned());

    let mut env = vec![
        ("PGHOST".to_owned(), pghost),
        ("PGDATABASE".to_owned(), pgdatabase),
        ("PGUSER".to_owned(), pguser),
        ("PGPORT".to_owned(), pgport),
        (
            "PORTAL_ACADEMY_VERIFY_KEY".to_owned(),
            public_key_pem.to_owned(),
        ),
    ];
    if let Ok(pw) = std::env::var("PGPASSWORD") {
        env.push(("PGPASSWORD".to_owned(), pw));
    }
    if let Ok(pf) = std::env::var("PGPASSFILE") {
        env.push(("PGPASSFILE".to_owned(), pf));
    }

    let input = serde_json::to_string(&command).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(binary);
    cmd.env_clear();
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|_| "academy_installation_database_rejected".to_owned())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|_| "academy_installation_database_rejected".to_owned())?;
    let action = command.get("action").and_then(Value::as_str).unwrap_or("");
    if output.status.code() == Some(42) && matches!(action, "status" | "exact_status" | "inventory")
    {
        return Err("academy_status_target_mismatch".to_owned());
    }
    if !output.status.success() {
        return Err("academy_installation_database_rejected".to_owned());
    }
    let row: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "academy_installation_database_rejected".to_owned())?;
    if row.get("installation_id").and_then(Value::as_str) != Some(installation_id)
        || row.get("edition").and_then(Value::as_str) != Some(edition)
        || (action != "prepare"
            && row.get("release_commit").and_then(Value::as_str) != Some(release_commit))
    {
        return Err("academy_installation_database_rejected".to_owned());
    }
    Ok(row)
}

fn clean_receipt(
    row: &Value,
    installation_id: &str,
    edition: &str,
    release_commit: &str,
    operational: bool,
) -> Result<Value, String> {
    if row.get("installation_id").and_then(Value::as_str) != Some(installation_id)
        || row.get("edition").and_then(Value::as_str) != Some(edition)
        || row.get("release_commit").and_then(Value::as_str) != Some(release_commit)
    {
        return Err("academy_status_target_mismatch".to_owned());
    }
    let licence_status = row
        .get("licence_status")
        .and_then(Value::as_str)
        .ok_or_else(|| "academy_status_target_mismatch".to_owned())?;
    if !matches!(licence_status, "active" | "grace" | "expired" | "scheduled") {
        return Err("academy_status_target_mismatch".to_owned());
    }
    let course_access = row.get("course_access_status");
    if !course_access.is_some_and(|v| v.is_null() || v.as_str() == Some(licence_status)) {
        return Err("academy_status_target_mismatch".to_owned());
    }
    let ledger = row.get("migration_ledger").cloned().unwrap_or(Value::Null);
    if !ledger.is_null() {
        let count_ok = ledger.get("count").and_then(Value::as_u64).is_some();
        let ver_ok = ledger.get("last_version").is_some_and(|v| {
            v.is_null()
                || v.as_str()
                    .is_some_and(|s| s.len() == 14 && s.bytes().all(|b| b.is_ascii_digit()))
        });
        let sha_ok = !operational
            || ledger
                .get("sha256")
                .is_some_and(|v| v.is_null() || v.as_str().is_some_and(|s| is_hex_str(s, 64)));
        if !count_ok || !ver_ok || !sha_ok {
            return Err("academy_status_target_mismatch".to_owned());
        }
    }
    if operational {
        let seats_ok = row
            .get("quota_usage")
            .and_then(|q| q.get("occupied_seats"))
            .and_then(Value::as_u64)
            .is_some();
        let storage_ok = row
            .get("quota_usage")
            .and_then(|q| q.get("used_storage_bytes"))
            .and_then(Value::as_u64)
            .is_some();
        if !seats_ok || !storage_ok {
            return Err("academy_status_target_mismatch".to_owned());
        }
    }
    let mut out = json!({
        "installation_id": installation_id,
        "edition": edition,
        "release_commit": release_commit,
        "licence_status": licence_status,
        "course_access_status": course_access.cloned().unwrap_or(Value::Null),
        "migration_ledger": if ledger.is_null() {
            Value::Null
        } else if operational {
            json!({
                "count": ledger["count"],
                "last_version": ledger["last_version"],
                "sha256": ledger["sha256"],
            })
        } else {
            json!({
                "count": ledger["count"],
                "last_version": ledger["last_version"],
            })
        }
    });
    if operational {
        out["quota_usage"] = json!({
            "occupied_seats": row["quota_usage"]["occupied_seats"],
            "used_storage_bytes": row["quota_usage"]["used_storage_bytes"],
        });
    }
    Ok(out)
}

fn compose_target_project(
    root: &Path,
    installation_id: &str,
    edition: &str,
    release_commit: &str,
    allow_root: bool,
) -> Result<(String, bool, BTreeMap<String, String>, Value), String> {
    require_private_academy_runtime(root, allow_root)?;
    let browser = root.join("browser");
    if !same_canonical_path(&browser) {
        return Err("academy_database_runtime_path".to_owned());
    }
    let identity_raw = read_academy_operator_input(&root.join("installation.json"), 16_384)?;
    let receipt_raw = read_academy_operator_input(&browser.join("release.json"), 16_384)?;
    let env_raw = read_academy_operator_input(&root.join("runtime.env"), 16_384)?;
    let identity: Value = serde_json::from_slice(&identity_raw).map_err(|e| e.to_string())?;
    let receipt: Value = serde_json::from_slice(&receipt_raw).map_err(|e| e.to_string())?;
    let env = parse_env_str(std::str::from_utf8(&env_raw).map_err(|e| e.to_string())?);

    let maint = sibling_or_env_binary("PORTAL_MAINTENANCE_BIN", "luminovia-maintenance")?;
    let payload = json!({
        "mode": "database",
        "root": root.to_string_lossy(),
        "identity": identity,
        "runtime": {
            "ACADEMY_INSTALLATION_ID": env.get("ACADEMY_INSTALLATION_ID"),
            "ACADEMY_EDITION": env.get("ACADEMY_EDITION"),
            "COMPOSE_PROJECT_NAME": env.get("COMPOSE_PROJECT_NAME"),
            "PORTAL_BACKEND_NETWORK": env.get("PORTAL_BACKEND_NETWORK"),
            "PORTAL_DATA_DIR": env.get("PORTAL_DATA_DIR"),
            "PORTAL_WWW_DIR": env.get("PORTAL_WWW_DIR"),
            "POSTGRES_DB": env.get("POSTGRES_DB"),
        },
        "expected": {
            "installation_id": installation_id,
            "edition": edition,
            "release_commit": release_commit,
        },
        "receipt": {
            "version": receipt.get("version"),
            "state": receipt.get("state"),
            "release": {
                "installation_id": receipt.get("release").and_then(|r| r.get("installation_id")),
                "edition": receipt.get("release").and_then(|r| r.get("edition")),
                "source_revision": receipt.get("release").and_then(|r| r.get("source_revision")),
            }
        }
    });
    let out = run_command_capture(
        &maint,
        &["--academy-target"],
        None,
        Some(&clean_environment()),
        Some(payload.to_string().as_bytes()),
    )
    .map_err(|_| "academy_plan_invalid".to_owned())?;
    let target: Value =
        serde_json::from_str(&out).map_err(|_| "academy_plan_invalid".to_owned())?;
    let project = target
        .get("project")
        .and_then(Value::as_str)
        .filter(|p| {
            p.strip_prefix("academy-")
                .is_some_and(|hex| is_hex_str(hex, 32))
        })
        .ok_or_else(|| "academy_plan_invalid".to_owned())?
        .to_owned();
    let required = std::env::var("PORTAL_RUST_STORAGE_ONLY").as_deref() == Ok("1")
        || env.get("PORTAL_RUST_STORAGE_ONLY").map(String::as_str) == Some("1");
    Ok((project, required, env, receipt))
}

pub async fn run_academy_installation(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --academy-installation <licence> <key> <installation_id> <edition> <release> [--status | --course-access <on|off> | --first-admin <uuid> [--provision-profile <path>]]"
        );
        return ExitCode::SUCCESS;
    }
    match academy_installation_impl(args).await {
        Ok(val) => {
            println!("{val}");
            ExitCode::SUCCESS
        }
        Err(code) => {
            let suffix = if code.starts_with("academy_migration_")
                || matches!(
                    code.as_str(),
                    "academy_native_operator_required"
                        | "academy_invalid_storage_mode"
                        | "academy_native_socket_required"
                        | "academy_native_socket_mismatch"
                        | "academy_install_ingress_must_be_stopped"
                        | "academy_status_target_mismatch"
                ) {
                format!(" ({code})")
            } else {
                String::new()
            };
            eprintln!(
                "Academy database preparation was not confirmed{suffix}. Check the trusted licence, target connection and dedicated database."
            );
            ExitCode::FAILURE
        }
    }
}

async fn academy_installation_impl(args: &[String]) -> Result<Value, String> {
    if args.len() < 5 {
        return Err("academy_installation_usage".to_owned());
    }
    let licence_path = Path::new(&args[0]);
    let key_path = Path::new(&args[1]);
    let installation_id = &args[2];
    let edition = &args[3];
    let release = &args[4];
    let extra = &args[5..];

    let envelope = fs::read_to_string(licence_path)
        .map_err(|e| e.to_string())?
        .trim()
        .to_owned();
    let key_bytes = fs::read(key_path).map_err(|e| e.to_string())?;
    let (pem, _) = spki_pem_and_der_b64(&key_bytes)?;
    let operator_bin = sibling_or_env_binary("PORTAL_ACADEMY_OPERATOR_BIN", "luminovia-academy")?;
    let now_ms = Timestamp::now().as_millisecond();
    let verified = verify_academy_licence_offline(
        &operator_bin,
        &envelope,
        &pem,
        installation_id,
        edition,
        release,
        now_ms,
    )?;
    let state = verified["state"].as_str().unwrap_or("");

    let runtime_root = std::env::var("PORTAL_ACADEMY_RUNTIME_ROOT").ok();
    let compose_cmd = if let Some(ref r) = runtime_root {
        let (project, _, env, _) =
            compose_target_project(Path::new(r), installation_id, edition, release, false)?;
        let _ = academy_mail_profile(&env)?;
        Some(vec![
            "compose".to_owned(),
            "--env-file".to_owned(),
            Path::new(r)
                .join("runtime.env")
                .to_string_lossy()
                .into_owned(),
            "--project-name".to_owned(),
            project,
            "exec".to_owned(),
            "-T".to_owned(),
            "db".to_owned(),
        ])
    } else {
        None
    };

    if extra == ["--status"] {
        let row = invoke_academy_operator(AcademyOperatorRequest {
            binary: &operator_bin,
            compose_cmd: compose_cmd.as_deref(),
            public_key_pem: &pem,
            installation_id,
            edition,
            release_commit: release,
            envelope: &envelope,
            command: json!({ "action": "status" }),
        })?;
        let mut clean = clean_receipt(&row, installation_id, edition, release, false)?;
        clean["licence_expires_at"] = row["licence_expires_at"].clone();
        clean["licence_grace_until"] = row["licence_grace_until"].clone();
        return Ok(clean);
    }

    let brand_root =
        runtime_root.or_else(|| std::env::var("PORTAL_ACADEMY_STAGED_BROWSER_ROOT").ok());

    if extra.len() == 2 && extra[0] == "--course-access" {
        let enabled = match extra[1].as_str() {
            "on" => true,
            "off" => false,
            _ => return Err("academy_installation_usage".to_owned()),
        };
        if enabled && state != "active" {
            return Err("academy_licence_is_not_active".to_owned());
        }
        let brand = if enabled && let Some(ref br) = brand_root {
            Some(read_staged_academy_document_brand(
                Path::new(br),
                installation_id,
                edition,
                release,
            )?)
        } else {
            None
        };
        let row = invoke_academy_operator(AcademyOperatorRequest {
            binary: &operator_bin,
            compose_cmd: compose_cmd.as_deref(),
            public_key_pem: &pem,
            installation_id,
            edition,
            release_commit: release,
            envelope: &envelope,
            command: json!({
                "action": "access",
                "enabled": enabled,
                "brand": brand,
            }),
        })?;
        if row.get("enabled").and_then(Value::as_bool) != Some(enabled) {
            return Err("academy_course_access_confirmation_failed".to_owned());
        }
        return Ok(json!({
            "installation_id": installation_id,
            "edition": edition,
            "release_commit": release,
            "enabled": enabled,
        }));
    }

    let (first_admin, first_profile) = match extra {
        [] => (None, None),
        [opt, val] if opt == "--first-admin" => {
            if !is_valid_uuid(val) {
                return Err("academy_first_administrator_id_invalid".to_owned());
            }
            (Some(val.to_ascii_lowercase()), None)
        }
        [opt, val, p_opt, p_path] if opt == "--first-admin" && p_opt == "--provision-profile" => {
            if !is_valid_uuid(val) {
                return Err("academy_first_administrator_id_invalid".to_owned());
            }
            let handover_bytes = read_academy_operator_input(Path::new(p_path), 2048)?;
            let handover_str = String::from_utf8(handover_bytes)
                .map_err(|_| "academy_profile_handover_path".to_owned())?;
            (Some(val.to_ascii_lowercase()), Some(handover_str))
        }
        _ => return Err("academy_installation_usage".to_owned()),
    };

    if state != "active" {
        return Err("academy_licence_is_not_active".to_owned());
    }
    let brand = if let Some(ref br) = brand_root {
        Some(read_staged_academy_document_brand(
            Path::new(br),
            installation_id,
            edition,
            release,
        )?)
    } else {
        None
    };

    let row = invoke_academy_operator(AcademyOperatorRequest {
        binary: &operator_bin,
        compose_cmd: compose_cmd.as_deref(),
        public_key_pem: &pem,
        installation_id,
        edition,
        release_commit: release,
        envelope: &envelope,
        command: json!({
            "action": "prepare",
            "first_administrator": first_admin,
            "first_profile": first_profile,
            "brand": brand,
        }),
    })?;
    if row.get("licence_status").and_then(Value::as_str) != Some("active")
        || !row.get("customer_ready").is_some_and(Value::is_boolean)
        || (first_admin.is_some()
            && row.get("first_administrator").and_then(Value::as_str) != first_admin.as_deref())
    {
        return Err("academy_installation_confirmation_failed".to_owned());
    }
    Ok(row)
}

fn evaluate_backup_state(
    root: &Path,
    installation_id: &str,
    release_commit: &str,
    backup_receipt: Option<&str>,
    max_backup_age_hours: u64,
    verify_backup: bool,
    now_ms: i64,
) -> Value {
    let Some(receipt_path) = backup_receipt else {
        return json!({ "state": "not_configured" });
    };
    let Ok(bytes) = read_runtime_handoff_file(Path::new(receipt_path), true) else {
        return json!({ "state": "invalid_receipt" });
    };
    let Ok(receipt) = serde_json::from_slice::<Value>(&bytes) else {
        return json!({ "state": "invalid_receipt" });
    };
    let r_id = receipt
        .get("installation_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let r_rel = receipt.get("release").and_then(Value::as_str).unwrap_or("");
    let r_bundle = receipt.get("bundle").and_then(Value::as_str).unwrap_or("");
    let r_sha = receipt.get("sha256").and_then(Value::as_str).unwrap_or("");
    if !is_valid_uuid(r_id)
        || !is_hex_str(r_rel, 40)
        || r_bundle.len() > 400
        || !is_hex_str(r_sha, 64)
    {
        return json!({ "state": "invalid_receipt" });
    }
    if r_id != installation_id || r_rel != release_commit {
        return json!({ "state": "target_mismatch" });
    }

    let backup_root = root.join("backups");
    let bundle_path = Path::new(r_bundle);
    let file_name = bundle_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    let valid_bundle_name = file_name
        .strip_prefix("recovery-")
        .and_then(|s| s.strip_suffix(".tar.gz.age"))
        .is_some_and(|hex| is_hex_str(hex, 32));
    if bundle_path.parent() != Some(backup_root.as_path()) || !valid_bundle_name {
        return json!({ "state": "invalid_receipt" });
    }
    if !same_canonical_path(&backup_root) {
        return json!({ "state": "archive_unavailable" });
    }

    let Ok(mut file) = open_nofollow_readonly(bundle_path) else {
        return json!({ "state": "archive_unavailable" });
    };
    let Ok(before) = file.metadata() else {
        return json!({ "state": "archive_unavailable" });
    };
    if !check_regular_owned_single_link(&before, true) {
        return json!({ "state": "archive_unavailable" });
    }
    const AGE_HEADER: &[u8] = b"age-encryption.org/v1\n";
    let mut header = [0u8; 22];
    if file.read_exact(&mut header).is_err()
        || header != AGE_HEADER
        || before.len() <= AGE_HEADER.len() as u64
    {
        return json!({ "state": "invalid_archive" });
    }
    let Some(captured_at) = receipt.get("captured_at").and_then(Value::as_str) else {
        return json!({ "state": "capture_time_unverified" });
    };
    let Ok(captured_ts) = captured_at.parse::<Timestamp>() else {
        return json!({ "state": "invalid_time" });
    };
    let age_ms = now_ms - captured_ts.as_millisecond();
    if age_ms < 0 {
        return json!({ "state": "invalid_time" });
    }
    let age_minutes = age_ms / 60_000;
    if age_ms as u128 > (max_backup_age_hours as u128) * 3_600_000 {
        return json!({ "state": "stale", "age_minutes": age_minutes });
    }
    if verify_backup {
        let mut hasher = Sha256::new();
        hasher.update(header);
        let mut buf = [0u8; 8192];
        loop {
            match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => hasher.update(&buf[..n]),
                Err(_) => return json!({ "state": "archive_unavailable" }),
            }
        }
        let digest = hasher.finalize();
        let mut hex = String::with_capacity(64);
        for b in digest {
            hex.push_str(&format!("{b:02x}"));
        }
        if hex != r_sha {
            return json!({ "state": "digest_mismatch" });
        }
    }
    let Ok(after) = file.metadata() else {
        return json!({ "state": "archive_unavailable" });
    };
    if metadata_identity(&before) != metadata_identity(&after) {
        return json!({ "state": "archive_changed" });
    }
    json!({
        "state": "fresh",
        "age_minutes": age_minutes,
        "digest_verified": verify_backup,
    })
}

fn native_health(binary: &Path, mode: &str, facts: &Value) -> Result<Value, String> {
    let input = serde_json::to_string(facts).map_err(|_| "academy_health_input".to_owned())?;
    if input.len() > 2 * 1024 * 1024 {
        return Err("academy_health_input".to_owned());
    }
    let out = run_command_capture(binary, &[mode], None, Some(&[]), Some(input.as_bytes()))
        .map_err(|_| "academy_health_operator".to_owned())?;
    let row: Value =
        serde_json::from_str(&out).map_err(|_| "academy_health_operator".to_owned())?;
    if facts.get("native_profile").is_some()
        && row.get("runtime_schema").and_then(Value::as_u64) != Some(5)
    {
        return Err("academy_health_operator".to_owned());
    }
    if mode == "--health-topology" {
        let topology = row.get("topology").and_then(Value::as_str).unwrap_or("");
        let db_ok = row
            .get("services")
            .and_then(|s| s.get("db"))
            .and_then(Value::as_str)
            .is_some();
        if !matches!(topology, "recognised" | "ownership_mismatch") || !db_ok {
            return Err("academy_health_operator".to_owned());
        }
        return Ok(json!({
            "services": row["services"],
            "topology": topology,
        }));
    }
    let status = row.get("status").and_then(Value::as_str).unwrap_or("");
    let file_val = row
        .get("file_validation")
        .and_then(Value::as_str)
        .unwrap_or("");
    let staged = row
        .get("staged_licence")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !matches!(status, "healthy" | "degraded")
        || !matches!(file_val, "format-only" | "unverified")
        || !matches!(staged, "legacy_metadata" | "matched" | "target_mismatch")
        || row.get("database").and_then(|d| d.get("state")).is_none()
        || row.get("quotas").and_then(|q| q.get("seats")).is_none()
        || row.get("quotas").and_then(|q| q.get("storage")).is_none()
    {
        return Err("academy_health_operator".to_owned());
    }
    Ok(json!({
        "status": status,
        "file_validation": file_val,
        "staged_licence": staged,
        "database": row["database"],
        "quotas": row["quotas"],
    }))
}

pub async fn run_academy_health(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --academy-health [--backup-receipt <path>] [--max-backup-age-hours <1..8760>] [--verify-backup] [--expect-ingress] [--native-profile <path>] <root> <licence> <key> <installation_id> <edition> <release_commit>"
        );
        return ExitCode::SUCCESS;
    }
    match academy_health_impl(args).await {
        Ok(report) => {
            println!("{report}");
            if report.get("status").and_then(Value::as_str) == Some("healthy") {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(_) => {
            println!("{}", json!({ "version": 1, "status": "unavailable" }));
            eprintln!(
                "Academy health unavailable. Check the local Docker socket, installation and release, signed licence and operator input."
            );
            ExitCode::from(2)
        }
    }
}

async fn academy_health_impl(args: &[String]) -> Result<Value, String> {
    let mut backup_receipt: Option<String> = None;
    let mut max_backup_age_hours: u64 = 24;
    let mut verify_backup = false;
    let mut expect_ingress = false;
    let mut native_profile: Option<String> = None;
    let mut positionals: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--backup-receipt" => {
                i += 1;
                backup_receipt = Some(
                    args.get(i)
                        .ok_or_else(|| "academy_health_input".to_owned())?
                        .clone(),
                );
            }
            "--max-backup-age-hours" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "academy_health_input".to_owned())?;
                max_backup_age_hours = val
                    .parse::<u64>()
                    .ok()
                    .filter(|h| (1..=8760).contains(h))
                    .ok_or_else(|| "academy_health_input".to_owned())?;
            }
            "--verify-backup" => verify_backup = true,
            "--expect-ingress" => expect_ingress = true,
            "--native-profile" => {
                i += 1;
                native_profile = Some(
                    args.get(i)
                        .ok_or_else(|| "academy_health_input".to_owned())?
                        .clone(),
                );
            }
            other if other.starts_with("--") => {
                return Err("academy_health_input".to_owned());
            }
            other => positionals.push(other.to_owned()),
        }
        i += 1;
    }

    if positionals.len() != 6 {
        return Err("academy_health_input".to_owned());
    }
    let root = Path::new(&positionals[0]);
    let licence_file = Path::new(&positionals[1]);
    let key_file = Path::new(&positionals[2]);
    let installation_id = &positionals[3];
    let edition = &positionals[4];
    let release_commit = &positionals[5];

    let operator_bin = sibling_or_env_binary("PORTAL_ACADEMY_OPERATOR_BIN", "luminovia-academy")?;
    let envelope_bytes = read_runtime_handoff_file(licence_file, true)?;
    let envelope = String::from_utf8(envelope_bytes)
        .map_err(|_| "academy_health_input".to_owned())?
        .trim()
        .to_owned();
    let key_bytes = read_runtime_handoff_file(key_file, false)?;
    let (pem, der_b64) = spki_pem_and_der_b64(&key_bytes)?;

    let now_ms = Timestamp::now().as_millisecond();
    let licence = verify_academy_licence_offline(
        &operator_bin,
        &envelope,
        &pem,
        installation_id,
        edition,
        release_commit,
        now_ms,
    )?;

    let (project, _, env, receipt) =
        compose_target_project(root, installation_id, edition, release_commit, true)?;
    let notifications = env
        .get("ACADEMY_NOTIFICATION_MAIL_ENABLED")
        .map(String::as_str)
        .unwrap_or("false");
    if !matches!(notifications, "true" | "false") {
        return Err("academy_mail_profile_invalid".to_owned());
    }
    let context = json!({
        "project": format!("academy-{}", installation_id.replace('-', "")),
        "bindAddress": env.get("ACADEMY_BIND_ADDRESS"),
        "nativeMail": academy_mail_profile(&env)?,
        "notificationsEnabled": notifications == "true",
        "boundMounts": {
            "db": ["/var/lib/postgresql/data", root.join("data/postgres"), true],
            "storage": ["/var/lib/storage", root.join("data/storage"), true],
            "web": ["/srv", root.join("browser"), false],
            "api-ingress": ["/etc/envoy/academy-ingress.yml", root.join("browser/api-ingress.yml"), false],
        }
    });

    let filter = format!("label=com.docker.compose.project={project}");
    let ids_raw = docker_with_host(
        Some("unix:///var/run/docker.sock"),
        &["ps", "--all", "--quiet", "--no-trunc", "--filter", &filter],
    )
    .map_err(|_| "academy_health_docker".to_owned())?;
    let ids: Vec<&str> = ids_raw.split_whitespace().collect();
    if !ids.iter().all(|id| is_hex_str(id, 64)) {
        return Err("academy_health_docker".to_owned());
    }
    let inspect_fmt = r#"{"id":{{json .Id}},"project":{{json (index .Config.Labels "com.docker.compose.project")}},"service":{{json (index .Config.Labels "com.docker.compose.service")}},"image":{{json .Config.Image}},"status":{{json .State.Status}},"health":{{with index .State "Health"}}{{json .Status}}{{else}}null{{end}},"networkMode":{{json .HostConfig.NetworkMode}},"executable":{{json .Path}},"user":{{json .Config.User}},"networks":{{json .NetworkSettings.Networks}},"ports":{{json .NetworkSettings.Ports}},"mounts":{{json .Mounts}}}"#;
    let records: Vec<Value> = if ids.is_empty() {
        Vec::new()
    } else {
        let mut inspect_args = vec!["inspect", "--type", "container", "--format", inspect_fmt];
        inspect_args.extend(ids.iter().copied());
        let out = docker_with_host(Some("unix:///var/run/docker.sock"), &inspect_args)
            .map_err(|_| "academy_health_docker".to_owned())?;
        out.lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).map_err(|_| "academy_health_docker".to_owned()))
            .collect::<Result<Vec<Value>, _>>()?
    };

    let licence_digest = sha256_hex(envelope.as_bytes());
    let runtime = if let Some(ref np_path) = native_profile {
        let np_bytes = read_runtime_handoff_file(Path::new(np_path), true)?;
        let np_env: Value =
            serde_json::from_slice(&np_bytes).map_err(|_| "academy_health_input".to_owned())?;
        Some(json!({
            "envelope": np_env,
            "public_key": der_b64,
        }))
    } else {
        None
    };

    let mut topo_facts = json!({
        "records": records,
        "context": context,
        "expectIngress": expect_ingress,
    });
    if let Some(ref rt) = runtime {
        topo_facts["native_profile"] = rt.clone();
        topo_facts["expected"] = json!({
            "installation_id": installation_id,
            "edition": edition,
            "release_commit": release_commit,
        });
        topo_facts["licence_digest"] = Value::String(licence_digest.clone());
    }
    let topo = native_health(&operator_bin, "--health-topology", &topo_facts)?;
    let services = &topo["services"];
    let topology = &topo["topology"];

    let mut current: Option<Value> = None;
    let mut target_mismatch = false;
    if services.get("db").and_then(Value::as_str) == Some("healthy")
        && let Some(db_id) = records
            .iter()
            .find(|r| r.get("service").and_then(Value::as_str) == Some("db"))
            .and_then(|r| r.get("id").and_then(Value::as_str))
    {
        match invoke_academy_operator(AcademyOperatorRequest {
            binary: &operator_bin,
            compose_cmd: Some(&["exec".to_owned(), db_id.to_owned()]),
            public_key_pem: &pem,
            installation_id,
            edition,
            release_commit,
            envelope: &envelope,
            command: json!({ "action": "inventory" }),
        }) {
            Ok(row) => {
                if let Ok(mut clean) =
                    clean_receipt(&row, installation_id, edition, release_commit, true)
                {
                    clean["licence_expires_at"] = row["licence_expires_at"].clone();
                    clean["licence_grace_until"] = row["licence_grace_until"].clone();
                    clean["native_inventory"] = json!({
                        "ledger": row.get("storage_baseline").cloned().unwrap_or(Value::Null),
                        "seats": row["quota_states"]["seats"],
                        "storage": row["quota_states"]["storage"],
                    });
                    current = Some(clean);
                }
            }
            Err(code) if code == "academy_status_target_mismatch" => {
                target_mismatch = true;
            }
            Err(_) => {}
        }
    }

    let backup = evaluate_backup_state(
        root,
        installation_id,
        release_commit,
        backup_receipt.as_deref(),
        max_backup_age_hours,
        verify_backup,
        now_ms,
    );

    let mut facts = json!({
        "services": services,
        "topology": topology,
        "current": current,
        "expected_ledger": Value::Null,
        "target_mismatch": target_mismatch,
        "backup": backup,
        "expected": {
            "installation_id": installation_id,
            "edition": edition,
            "release_commit": release_commit,
        },
        "limits": licence["terms"]["limits"],
        "licence_status": licence["state"],
        "licence_digest": licence_digest,
    });
    if let Some(ref rt) = runtime {
        facts["native_profile"] = rt.clone();
    }
    if let Some(staged_lic) = receipt.get("licence") {
        facts["staged_digest"] = staged_lic.get("sha256").cloned().unwrap_or(Value::Null);
    }

    let report = native_health(&operator_bin, "--health-report", &facts)?;
    let mut result = json!({
        "version": 1,
        "status": report["status"],
        "file_validation": report["file_validation"],
        "staged_licence": report["staged_licence"],
        "database": report["database"],
        "quotas": report["quotas"],
        "checked_at": Timestamp::now().to_string(),
        "installation_id": installation_id,
        "edition": edition,
        "release_commit": release_commit,
        "licence_status": licence["state"],
        "topology": topology,
        "services": services,
        "backup": backup,
    });
    if runtime.is_some() {
        result["runtime_schema"] = json!(5);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootstrap_password_policy_matches_js() {
        assert_eq!(
            local_bootstrap_password(None, 0).as_deref(),
            Some(LOCAL_TEST_DEFAULT_PASSWORD)
        );
        assert_eq!(local_bootstrap_password(None, 3), None);
        assert_eq!(local_bootstrap_password(Some(""), 1), None);
        assert_eq!(
            local_bootstrap_password(Some("kept-pw"), 5).as_deref(),
            Some("kept-pw")
        );
    }

    #[test]
    fn stable_id_generates_deterministic_v4_like_uuid() {
        let id = stable_id("python-topic");
        assert_eq!(id.len(), 36);
        assert!(is_valid_uuid(&id));
        assert_eq!(id.chars().nth(14), Some('4'));
        assert_eq!(id.chars().nth(19), Some('a'));
        assert_eq!(id, stable_id("python-topic"));
        assert_ne!(id, stable_id("linux-topic"));
    }

    #[test]
    fn network_name_and_local_url_validation() {
        assert_eq!(
            network_name("luminovia-portal").unwrap(),
            "portal_network_luminovia-portal"
        );
        assert!(network_name("-bad").is_err());
        assert!(network_name("").is_err());
        assert!(local_url("http://127.0.0.1:54321", "Supabase").is_ok());
        assert!(local_url("http://localhost:54321", "Supabase").is_ok());
        assert!(local_url("https://127.0.0.1:54321", "Supabase").is_err());
        assert!(local_url("http://user:pass@127.0.0.1:54321", "Supabase").is_err());
        assert!(local_url("http://example.com:54321", "Supabase").is_err());
    }

    #[test]
    fn callback_link_extraction_unescapes_amp() {
        let html = r#"<p>Click <a href="http://127.0.0.1:5173/auth/callback?type=invite&amp;token_hash=abc123">here</a> or <a href="https://other.invalid/x">ignored</a></p>"#;
        let links = extract_callback_links(html);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].path(), "/auth/callback");
        let pairs: BTreeMap<_, _> = links[0].query_pairs().into_owned().collect();
        assert_eq!(pairs.get("type").map(String::as_str), Some("invite"));
        assert_eq!(pairs.get("token_hash").map(String::as_str), Some("abc123"));
    }

    #[test]
    fn preview_admin_sql_rejects_invalid_inputs_and_renders_atomic_tx() {
        assert!(
            preview_admin_sql(&PreviewMarker {
                id: "not-a-uuid".to_owned(),
                token: "a".repeat(64),
            })
            .is_err()
        );
        let valid = PreviewMarker {
            id: "68fb716d-ffb4-4719-a81a-b332f3e35b08".to_owned(),
            token: "a".repeat(64),
        };
        let sql = preview_admin_sql(&valid).unwrap();
        assert!(sql.contains("68fb716d-ffb4-4719-a81a-b332f3e35b08"));
        assert!(sql.contains("luminovia_preview_bootstrap"));
    }
}
