//! Native Rust CLI parity for live portal data reset (`reset-live`).
//!
//! Enforces trusted root ownership and permissions, parses `/proc/self/mountinfo`
//! with octal escape decoding to reject mounts equal to or nested beneath `data/`,
//! requires the exact `{postgres, storage, mailpit}` directory set on the same
//! device, validates private RFC1918/loopback gateway URLs, requires exact
//! `"RESET CONFIRM"` confirmation plus live administrator re-authentication via
//! `admin_reset::authorize_reset_live`, quiesces services, resets data directories
//! through a quarantine rename, and writes atomic receipts.

use super::{
    complete_backup::{acquire_exclusive_lock, ensure_no_symlink_ancestors},
    host_files,
};
use crate::ops::admin_reset::{authorize_reset_live, extract_bearer_token};
use jiff::Timestamp;
use luminovia_domain::hex::random_hex;
use rustix::process::geteuid;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs::{self, DirBuilder, OpenOptions},
    future::Future,
    io::{self, Read, Write},
    net::IpAddr,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
    process::{ExitCode, Stdio},
    time::Duration,
};
use tokio::{process::Command, time::timeout};
use url::{Host, Url};

pub(crate) const FORMAT: &str = "luminovia-reset-live-v1";
pub(crate) const DEFAULT_ROOT: &str = "/opt/luminovia-portal";
pub(crate) const ORIGIN: &str = "https://cms.luminovia.org";
pub(crate) const REQUIRED_CONFIRMATION: &str = "RESET CONFIRM";
pub(crate) const REQUIRED_DATA_ENTRIES: [&str; 3] = ["postgres", "storage", "mailpit"];
pub(crate) const BACKEND_NETWORK: &str = "luminovia-portal-backend";
const GLOBAL_LOCK_PATH: &str = "/run/lock/luminovia-maintenance.lock";
const STORAGE_ONLY_ENV: &str = "PORTAL_RUST_STORAGE_ONLY";
const MAX_PASSWORD_LEN: usize = 1024;
const MAX_TOKEN_LEN: usize = 8192;
const COMPOSE_TIMEOUT_SECS: u64 = 180;
const CONFLICTING_UNITS: [&str; 2] = [
    "luminovia-daily-updates.service",
    "luminovia-complete-backup.service",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResetLiveConfig {
    pub(crate) root: PathBuf,
    pub(crate) confirm: Option<String>,
    pub(crate) gateway_url: Option<String>,
    pub(crate) apikey_env: String,
    pub(crate) token_env: String,
    pub(crate) password_env: String,
    pub(crate) password_stdin: bool,
    pub(crate) receipt_path: PathBuf,
    pub(crate) plan: bool,
    pub(crate) dry_run: bool,
}

impl Default for ResetLiveConfig {
    fn default() -> Self {
        let root = PathBuf::from(DEFAULT_ROOT);
        Self {
            receipt_path: root.join("private/reset-state.json"),
            root,
            confirm: None,
            gateway_url: None,
            apikey_env: "SUPABASE_PUBLISHABLE_KEY".to_owned(),
            token_env: "LUMINOVIA_RESET_ADMIN_TOKEN".to_owned(),
            password_env: "LUMINOVIA_RESET_ADMIN_PASSWORD".to_owned(),
            password_stdin: false,
            plan: false,
            dry_run: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ResetCommand {
    Help,
    Execute(ResetLiveConfig),
}

const USAGE: &str = "Usage: reset-live [--root PATH] [--confirm \"RESET CONFIRM\"] [--gateway-url URL] [--apikey-env VAR] [--token-env VAR] [--password-env VAR] [--password-stdin] [--receipt PATH] [--plan] [--dry-run]";

fn take_value(args: &[String], index: &mut usize) -> Result<String, &'static str> {
    *index += 1;
    args.get(*index)
        .filter(|value| !value.is_empty())
        .cloned()
        .ok_or("missing_flag_value")
}

pub(crate) fn parse_args(args: &[String]) -> Result<ResetCommand, &'static str> {
    let mut root: Option<PathBuf> = None;
    let mut confirm: Option<String> = None;
    let mut gateway_url: Option<String> = None;
    let mut apikey_env: Option<String> = None;
    let mut token_env: Option<String> = None;
    let mut password_env: Option<String> = None;
    let mut password_stdin = false;
    let mut receipt_path: Option<PathBuf> = None;
    let mut plan = false;
    let mut dry_run = false;

    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--help" | "-h" => return Ok(ResetCommand::Help),
            "--root" => {
                if root.is_some() {
                    return Err("duplicate_flag");
                }
                root = Some(PathBuf::from(take_value(args, &mut i)?));
            }
            "--confirm" => {
                if confirm.is_some() {
                    return Err("duplicate_flag");
                }
                confirm = Some(take_value(args, &mut i)?);
            }
            "--gateway-url" => {
                if gateway_url.is_some() {
                    return Err("duplicate_flag");
                }
                gateway_url = Some(take_value(args, &mut i)?);
            }
            "--apikey-env" => {
                if apikey_env.is_some() {
                    return Err("duplicate_flag");
                }
                apikey_env = Some(take_value(args, &mut i)?);
            }
            "--token-env" => {
                if token_env.is_some() {
                    return Err("duplicate_flag");
                }
                token_env = Some(take_value(args, &mut i)?);
            }
            "--password-env" => {
                if password_env.is_some() {
                    return Err("duplicate_flag");
                }
                password_env = Some(take_value(args, &mut i)?);
            }
            "--password-stdin" => {
                if password_stdin {
                    return Err("duplicate_flag");
                }
                password_stdin = true;
            }
            "--receipt" => {
                if receipt_path.is_some() {
                    return Err("duplicate_flag");
                }
                receipt_path = Some(PathBuf::from(take_value(args, &mut i)?));
            }
            "--plan" => {
                if plan {
                    return Err("duplicate_flag");
                }
                plan = true;
            }
            "--dry-run" => {
                if dry_run {
                    return Err("duplicate_flag");
                }
                dry_run = true;
            }
            _ => return Err("unknown_flag"),
        }
        i += 1;
    }

    let resolved_root = root.unwrap_or_else(|| PathBuf::from(DEFAULT_ROOT));
    let defaults = ResetLiveConfig::default();
    Ok(ResetCommand::Execute(ResetLiveConfig {
        receipt_path: receipt_path
            .unwrap_or_else(|| resolved_root.join("private/reset-state.json")),
        root: resolved_root,
        confirm,
        gateway_url,
        apikey_env: apikey_env.unwrap_or(defaults.apikey_env),
        token_env: token_env.unwrap_or(defaults.token_env),
        password_env: password_env.unwrap_or(defaults.password_env),
        password_stdin,
        plan,
        dry_run,
    }))
}

pub(crate) fn validate_confirmation(confirm: Option<&str>) -> Result<(), &'static str> {
    if confirm == Some(REQUIRED_CONFIRMATION) {
        Ok(())
    } else {
        Err("invalid_confirmation")
    }
}

/// Validates that `path` is an absolute, symlink-free directory that is not
/// group- or world-writable and is owned by root (or also `euid` in dry-run/test mode).
pub(crate) fn validate_trusted_directory(
    path: &Path,
    allow_owner_euid: bool,
) -> Result<(), &'static str> {
    ensure_no_symlink_ancestors(path).map_err(|_| "unsafe_installation_directory")?;
    let meta = fs::symlink_metadata(path).map_err(|_| "unsafe_installation_directory")?;
    let uid = meta.uid();
    let euid = geteuid().as_raw();
    let owner_ok = uid == 0 || (allow_owner_euid && uid == euid);
    if !meta.is_dir() || meta.file_type().is_symlink() || !owner_ok || meta.mode() & 0o022 != 0 {
        return Err("unsafe_installation_directory");
    }
    Ok(())
}

/// Decodes kernel `/proc/self/mountinfo` octal escapes such as `\040` and `\011`.
pub(crate) fn decode_mountinfo_escapes(raw: &str) -> Result<String, &'static str> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            if i + 3 >= bytes.len() {
                return Err("invalid_mountinfo_escape");
            }
            let d0 = bytes[i + 1];
            let d1 = bytes[i + 2];
            let d2 = bytes[i + 3];
            if !(matches!(d0, b'0'..=b'3')
                && matches!(d1, b'0'..=b'7')
                && matches!(d2, b'0'..=b'7'))
            {
                return Err("invalid_mountinfo_escape");
            }
            let decoded = ((d0 - b'0') << 6) | ((d1 - b'0') << 3) | (d2 - b'0');
            if decoded == 0 {
                return Err("invalid_mountinfo_escape");
            }
            out.push(decoded);
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "invalid_mountinfo_escape")
}

pub(crate) fn check_mountinfo_against_data(
    data: &Path,
    mountinfo: &str,
) -> Result<(), &'static str> {
    if !data.is_absolute()
        || data
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("unsafe_data_path");
    }
    for line in mountinfo.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let field = line
            .split_whitespace()
            .nth(4)
            .ok_or("invalid_mountinfo_entry")?;
        let decoded = decode_mountinfo_escapes(field)?;
        let mount_path = Path::new(&decoded);
        if !mount_path.is_absolute()
            || mount_path
                .components()
                .any(|component| matches!(component, Component::ParentDir))
        {
            return Err("invalid_mountinfo_entry");
        }
        if mount_path == data || mount_path.starts_with(data) {
            return Err("separate_data_mount");
        }
    }
    Ok(())
}

pub(crate) fn check_data_dir_entries(data: &Path) -> Result<(), &'static str> {
    let data_meta = fs::symlink_metadata(data).map_err(|_| "unsafe_data_path")?;
    if !data_meta.is_dir() || data_meta.file_type().is_symlink() {
        return Err("unsafe_data_path");
    }
    let expected: BTreeSet<&str> = REQUIRED_DATA_ENTRIES.into_iter().collect();
    let mut actual = BTreeSet::new();
    for entry in fs::read_dir(data).map_err(|_| "unsafe_data_path")? {
        let entry = entry.map_err(|_| "unsafe_data_path")?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "unknown_data_entries")?;
        actual.insert(name);
    }
    if actual.len() != expected.len() || expected.iter().any(|name| !actual.contains(*name)) {
        return Err("unknown_data_entries");
    }
    let data_dev = data_meta.dev();
    for name in REQUIRED_DATA_ENTRIES {
        let target = data.join(name);
        let meta = fs::symlink_metadata(&target).map_err(|_| "unsafe_data_path")?;
        if !meta.is_dir() || meta.file_type().is_symlink() || meta.dev() != data_dev {
            return Err("unsafe_data_path");
        }
    }
    Ok(())
}

pub(crate) fn check_mounts(data: &Path, mountinfo: &str) -> Result<(), &'static str> {
    check_mountinfo_against_data(data, mountinfo)?;
    check_data_dir_entries(data)
}

/// Validates that a gateway URL targets a literal RFC1918 IPv4 address or
/// loopback IP (`127.0.0.0/8` or `::1`) over HTTP with no credentials, query,
/// fragment, or unexpected path prefix.
pub(crate) fn validate_private_gateway_url(raw: &str) -> Result<String, &'static str> {
    let parsed = Url::parse(raw).map_err(|_| "unsafe_private_gateway_address")?;
    if parsed.scheme() != "http"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err("unsafe_private_gateway_address");
    }
    let path = parsed.path();
    if path != "/" && !path.is_empty() {
        return Err("unsafe_private_gateway_address");
    }
    if parsed.port() == Some(0) {
        return Err("unsafe_private_gateway_address");
    }
    let is_allowed_ip = match parsed.host() {
        Some(Host::Ipv4(ip)) => ip.is_private() || ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(_)) | None => false,
    };
    if !is_allowed_ip {
        return Err("unsafe_private_gateway_address");
    }
    Ok(parsed.origin().ascii_serialization())
}

fn gateway_url_from_docker_networks(networks_json: &[u8]) -> Result<String, &'static str> {
    let value: Value =
        serde_json::from_slice(networks_json).map_err(|_| "unsafe_private_gateway_address")?;
    let raw_ip = value
        .get(BACKEND_NETWORK)
        .and_then(|net| net.get("IPAddress"))
        .and_then(Value::as_str)
        .ok_or("unsafe_private_gateway_address")?;
    let ip: IpAddr = raw_ip
        .parse()
        .map_err(|_| "unsafe_private_gateway_address")?;
    match ip {
        IpAddr::V4(v4) if v4.is_private() && !v4.is_loopback() => {
            validate_private_gateway_url(&format!("http://{v4}:8000"))
        }
        _ => Err("unsafe_private_gateway_address"),
    }
}

fn normalize_bearer_token(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_TOKEN_LEN {
        return Err("reset_authorization_failed");
    }
    let candidate = if let Some(extracted) = extract_bearer_token(trimmed) {
        extracted
    } else {
        let header = format!("Bearer {trimmed}");
        if extract_bearer_token(&header).is_some() {
            trimmed
        } else {
            return Err("reset_authorization_failed");
        }
    };
    Ok(candidate.to_owned())
}

fn validate_password(password: &str) -> Result<(), &'static str> {
    if password.is_empty() || password.len() > MAX_PASSWORD_LEN {
        return Err("reset_authorization_failed");
    }
    Ok(())
}

fn read_env_map(path: &Path) -> Result<std::collections::BTreeMap<String, String>, &'static str> {
    ensure_no_symlink_ancestors(path).map_err(|_| "unsafe_private_environment")?;
    let before = fs::symlink_metadata(path).map_err(|_| "unsafe_private_environment")?;
    if !before.is_file()
        || before.file_type().is_symlink()
        || before.uid() != 0
        || before.nlink() != 1
        || before.mode() & 0o077 != 0
        || before.len() > 1024 * 1024
    {
        return Err("unsafe_private_environment");
    }
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .map_err(|_| "unsafe_private_environment")?;
    let opened = file.metadata().map_err(|_| "unsafe_private_environment")?;
    if !opened.is_file()
        || opened.uid() != 0
        || opened.nlink() != 1
        || opened.mode() & 0o077 != 0
        || opened.dev() != before.dev()
        || opened.ino() != before.ino()
        || opened.len() > 1024 * 1024
    {
        return Err("unsafe_private_environment");
    }
    let mut text = String::new();
    (&mut file)
        .take(1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "unsafe_private_environment")?;
    if text.len() > 1024 * 1024 {
        return Err("unsafe_private_environment");
    }
    let mut map = std::collections::BTreeMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let stripped = trimmed.strip_prefix("export ").unwrap_or(trimmed);
        let Some((key, value)) = stripped.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        let unquoted = value
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .or_else(|| value.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
            .unwrap_or(value);
        map.insert(key.to_owned(), unquoted.to_owned());
    }
    Ok(map)
}

fn check_legacy_storage_mode(
    root: &Path,
    env_map: &std::collections::BTreeMap<String, String>,
) -> Result<(), &'static str> {
    let env_flag = env_map
        .get(STORAGE_ONLY_ENV)
        .map(String::as_str)
        .unwrap_or("0");
    let proc_flag = std::env::var(STORAGE_ONLY_ENV).unwrap_or_else(|_| "0".to_owned());
    if env_flag != "0" || proc_flag != "0" {
        return Err("storage_only_reset_unavailable");
    }
    let web_env = root.join("private/web.env");
    if let Ok(meta) = fs::symlink_metadata(&web_env) {
        if !meta.is_file()
            || meta.file_type().is_symlink()
            || meta.uid() != 0
            || meta.mode() & 0o022 != 0
        {
            return Err("unsafe_private_environment");
        }
        let web_text = fs::read_to_string(&web_env).map_err(|_| "unsafe_private_environment")?;
        for line in web_text.lines() {
            let trimmed = line.trim_start();
            let stripped = trimmed.strip_prefix("export ").unwrap_or(trimmed);
            if let Some(rest) = stripped.strip_prefix(STORAGE_ONLY_ENV)
                && let Some(rhs) = rest.trim_start().strip_prefix('=')
            {
                let val = rhs.trim().trim_matches('"').trim_matches('\'');
                if val != "0" {
                    return Err("storage_only_reset_unavailable");
                }
            }
        }
    }
    Ok(())
}

fn check_previous_receipt(receipt_path: &Path) -> Result<(), &'static str> {
    match fs::symlink_metadata(receipt_path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Ok(_) => {
            let bytes = host_files::read(receipt_path).map_err(|_| "unresolved_previous_reset")?;
            let value: Value =
                serde_json::from_slice(&bytes).map_err(|_| "unresolved_previous_reset")?;
            match value.get("status").and_then(Value::as_str) {
                Some("complete" | "rolled_back") => Ok(()),
                _ => Err("unresolved_previous_reset"),
            }
        }
        Err(_) => Err("unresolved_previous_reset"),
    }
}

async fn run_command_ok(
    program: &str,
    args: &[&str],
    err_code: &'static str,
) -> Result<(), &'static str> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| err_code)?;
    let result = timeout(Duration::from_secs(COMPOSE_TIMEOUT_SECS), child.wait())
        .await
        .map_err(|_| err_code)?
        .map_err(|_| err_code)?;
    if !result.success() {
        return Err(err_code);
    }
    Ok(())
}

async fn resolve_gateway_url(configured: Option<&str>) -> Result<String, &'static str> {
    if let Some(raw) = configured {
        return validate_private_gateway_url(raw);
    }
    let child = Command::new("docker")
        .args([
            "inspect",
            "--format",
            "{{json .NetworkSettings.Networks}}",
            "luminovia-supabase-api-gw-1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "unsafe_private_gateway_address")?;
    let output = timeout(Duration::from_secs(15), child.wait_with_output())
        .await
        .map_err(|_| "unsafe_private_gateway_address")?
        .map_err(|_| "unsafe_private_gateway_address")?;
    if !output.status.success() || output.stdout.len() > 64 * 1024 {
        return Err("unsafe_private_gateway_address");
    }
    gateway_url_from_docker_networks(&output.stdout)
}

async fn ensure_no_conflicting_systemd_units() -> Result<(), &'static str> {
    for unit in CONFLICTING_UNITS {
        let mut child = Command::new("systemctl")
            .args(["is-active", "--quiet", unit])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| "systemd_guard_unavailable")?;
        let status = timeout(Duration::from_secs(10), child.wait())
            .await
            .map_err(|_| "systemd_guard_unavailable")?
            .map_err(|_| "systemd_guard_unavailable")?;
        if status.success() {
            return Err("conflicting_systemd_unit_active");
        }
    }
    Ok(())
}

fn read_password(config: &ResetLiveConfig) -> Result<String, &'static str> {
    let raw = if config.password_stdin {
        let mut buf = Vec::new();
        io::stdin()
            .lock()
            .take((MAX_PASSWORD_LEN + 2) as u64)
            .read_to_end(&mut buf)
            .map_err(|_| "reset_authorization_failed")?;
        let text = String::from_utf8(buf).map_err(|_| "reset_authorization_failed")?;
        text.trim_end_matches(['\r', '\n']).to_owned()
    } else {
        std::env::var(&config.password_env).map_err(|_| "reset_authorization_failed")?
    };
    validate_password(&raw)?;
    Ok(raw)
}

fn write_maintenance_marker(path: &Path) -> Result<(), &'static str> {
    ensure_no_symlink_ancestors(path).map_err(|_| "existing_maintenance_or_recovery")?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|_| "existing_maintenance_or_recovery")?;
    file.write_all(b"Portal data reset in progress.\n")
        .map_err(|_| "existing_maintenance_or_recovery")?;
    file.sync_all()
        .map_err(|_| "existing_maintenance_or_recovery")
}

fn quarantine_and_recreate(data: &Path, quarantine: &Path) -> Result<(), &'static str> {
    let mut builder = DirBuilder::new();
    builder.mode(0o700);
    builder
        .create(quarantine)
        .map_err(|_| "reset_quarantine_failed")?;
    let mut moved = Vec::new();
    for name in REQUIRED_DATA_ENTRIES {
        let src = data.join(name);
        let dst = quarantine.join(name);
        if fs::rename(&src, &dst).is_err() {
            rollback_quarantine(data, quarantine, &moved)?;
            return Err("reset_data_move_failed");
        }
        moved.push(name);
        let mut dir_builder = DirBuilder::new();
        dir_builder.mode(0o755);
        if dir_builder.create(&src).is_err() {
            rollback_quarantine(data, quarantine, &moved)?;
            return Err("reset_data_recreate_failed");
        }
    }
    Ok(())
}

fn rollback_quarantine(
    data: &Path,
    quarantine: &Path,
    moved: &[&'static str],
) -> Result<(), &'static str> {
    for name in moved.iter().rev() {
        let replacement = data.join(name);
        if fs::symlink_metadata(&replacement).is_ok() {
            let meta = fs::symlink_metadata(&replacement)
                .map_err(|_| "reset_rollback_requires_operator")?;
            if meta.file_type().is_symlink() {
                return Err("reset_rollback_requires_operator");
            }
            fs::remove_dir_all(&replacement).map_err(|_| "reset_rollback_requires_operator")?;
        }
        fs::rename(quarantine.join(name), &replacement)
            .map_err(|_| "reset_rollback_requires_operator")?;
    }
    let _ = fs::remove_dir(quarantine);
    Ok(())
}

pub(crate) struct ResetAuthCredentials<'a> {
    pub(crate) gateway_url: &'a str,
    pub(crate) apikey: &'a str,
    pub(crate) bearer_token: &'a str,
    pub(crate) password: &'a str,
}

pub(crate) async fn execute_reset_with_auth<F, Fut>(
    config: &ResetLiveConfig,
    creds: ResetAuthCredentials<'_>,
    mountinfo: &str,
    auth: F,
) -> Result<Value, &'static str>
where
    F: FnOnce(String, String, String, String) -> Fut,
    Fut: Future<Output = Result<bool, String>>,
{
    validate_confirmation(config.confirm.as_deref())?;
    let gateway = validate_private_gateway_url(creds.gateway_url)?;
    let token = normalize_bearer_token(creds.bearer_token)?;
    validate_password(creds.password)?;
    if creds.apikey.is_empty() {
        return Err("reset_authorization_failed");
    }

    let allow_owner_euid = config.dry_run;
    validate_trusted_directory(&config.root, allow_owner_euid)?;
    for rel in ["source", "private", "data", "www"] {
        validate_trusted_directory(&config.root.join(rel), allow_owner_euid)?;
    }
    let data = config.root.join("data");
    check_mounts(&data, mountinfo)?;
    check_previous_receipt(&config.receipt_path)?;

    let authorized = auth(
        gateway.clone(),
        creds.apikey.to_owned(),
        token,
        creds.password.to_owned(),
    )
    .await
    .map_err(|_| "reset_authorization_failed")?;
    if !authorized {
        return Err("reset_authorization_failed");
    }

    if config.dry_run {
        return Ok(json!({
            "format": FORMAT,
            "status": "dry_run_authorized",
            "instance": ORIGIN,
            "gateway": gateway,
            "entries": REQUIRED_DATA_ENTRIES,
        }));
    }

    if !geteuid().is_root() {
        return Err("host_root_required");
    }

    let global_lock_path = if config.root == Path::new(DEFAULT_ROOT) {
        PathBuf::from(GLOBAL_LOCK_PATH)
    } else {
        config.root.parent().map_or_else(
            || PathBuf::from(GLOBAL_LOCK_PATH),
            |p| p.join("global-maintenance.lock"),
        )
    };
    let _global_guard = acquire_exclusive_lock(&global_lock_path, false, Duration::ZERO)?;
    let _updater_guard = acquire_exclusive_lock(
        &config.root.join("private/updates/updater.lock"),
        true,
        Duration::ZERO,
    )?;
    ensure_no_conflicting_systemd_units().await?;

    let compose_file = config
        .root
        .join("source/deploy/hostinger/selfhost/compose.yml");
    ensure_no_symlink_ancestors(&compose_file).map_err(|_| "service_quiesce_failed")?;
    let maintenance = config.root.join("www/maintenance.enabled");
    if fs::symlink_metadata(&maintenance).is_ok() {
        return Err("existing_maintenance_or_recovery");
    }
    let quarantine_name = format!(
        ".reset-data-{}",
        random_hex(12).map_err(|_| "random_unavailable")?
    );
    let quarantine = config.root.join(&quarantine_name);
    let started_at = Timestamp::now().to_string();
    let base_receipt = json!({
        "format": FORMAT,
        "instance": ORIGIN,
        "startedAt": started_at,
        "quarantine": quarantine_name,
        "entries": REQUIRED_DATA_ENTRIES,
    });
    let mut starting = base_receipt.clone();
    if let Some(obj) = starting.as_object_mut() {
        obj.insert("status".to_owned(), Value::String("starting".to_owned()));
    }
    host_files::save(&config.receipt_path, &starting).map_err(|_| "reset_receipt_write_failed")?;
    write_maintenance_marker(&maintenance)?;

    let compose_arg = compose_file.to_string_lossy().into_owned();
    let stop_result = run_command_ok(
        "docker",
        &[
            "compose",
            "-p",
            "luminovia-supabase",
            "-f",
            &compose_arg,
            "stop",
        ],
        "service_quiesce_failed",
    )
    .await;
    if let Err(err) = stop_result {
        let mut rolled_back = base_receipt.clone();
        if let Some(obj) = rolled_back.as_object_mut() {
            obj.insert("status".to_owned(), Value::String("rolled_back".to_owned()));
        }
        let _ = host_files::save(&config.receipt_path, &rolled_back);
        let _ = fs::remove_file(&maintenance);
        return Err(err);
    }

    let post_stop_mountinfo =
        fs::read_to_string("/proc/self/mountinfo").map_err(|_| "invalid_mountinfo_entry")?;
    if let Err(err) = check_mounts(&data, &post_stop_mountinfo) {
        let mut rolled_back = base_receipt.clone();
        if let Some(obj) = rolled_back.as_object_mut() {
            obj.insert("status".to_owned(), Value::String("rolled_back".to_owned()));
        }
        let _ = host_files::save(&config.receipt_path, &rolled_back);
        let _ = fs::remove_file(&maintenance);
        return Err(err);
    }

    if let Err(err) = quarantine_and_recreate(&data, &quarantine) {
        let mut failed = base_receipt.clone();
        if let Some(obj) = failed.as_object_mut() {
            obj.insert("status".to_owned(), Value::String("rolled_back".to_owned()));
        }
        let _ = host_files::save(&config.receipt_path, &failed);
        let _ = fs::remove_file(&maintenance);
        return Err(err);
    }

    let mut removing = base_receipt.clone();
    if let Some(obj) = removing.as_object_mut() {
        obj.insert(
            "status".to_owned(),
            Value::String("removing_previous_data".to_owned()),
        );
    }
    host_files::save(&config.receipt_path, &removing).map_err(|_| "reset_receipt_write_failed")?;
    if fs::remove_dir_all(&quarantine).is_err() {
        let mut manual = base_receipt.clone();
        if let Some(obj) = manual.as_object_mut() {
            obj.insert(
                "status".to_owned(),
                Value::String("manual_recovery_required".to_owned()),
            );
        }
        let _ = host_files::save(&config.receipt_path, &manual);
        return Err("reset_cleanup_requires_operator");
    }
    let _ = fs::remove_file(&maintenance);

    let mut complete = base_receipt;
    if let Some(obj) = complete.as_object_mut() {
        obj.insert("status".to_owned(), Value::String("complete".to_owned()));
        obj.insert(
            "finishedAt".to_owned(),
            Value::String(Timestamp::now().to_string()),
        );
    }
    host_files::save(&config.receipt_path, &complete).map_err(|_| "reset_receipt_write_failed")?;
    Ok(complete)
}

fn execute_plan(config: &ResetLiveConfig) -> Result<Value, &'static str> {
    let allow_owner_euid = true;
    validate_trusted_directory(&config.root, allow_owner_euid)?;
    for rel in ["source", "private", "data", "www"] {
        validate_trusted_directory(&config.root.join(rel), allow_owner_euid)?;
    }
    let mountinfo =
        fs::read_to_string("/proc/self/mountinfo").map_err(|_| "invalid_mountinfo_entry")?;
    check_mounts(&config.root.join("data"), &mountinfo)?;
    let gateway = config
        .gateway_url
        .as_deref()
        .map(validate_private_gateway_url)
        .transpose()?;
    check_previous_receipt(&config.receipt_path)?;
    Ok(json!({
        "format": FORMAT,
        "status": "plan_verified",
        "instance": ORIGIN,
        "root": config.root,
        "gateway": gateway,
        "entries": REQUIRED_DATA_ENTRIES,
        "confirmationRequired": REQUIRED_CONFIRMATION,
    }))
}

pub(crate) async fn run_strings(args: &[String]) -> Result<(), String> {
    let command = parse_args(args).map_err(str::to_owned)?;
    let config = match command {
        ResetCommand::Help => {
            println!("{USAGE}");
            return Ok(());
        }
        ResetCommand::Execute(cfg) => cfg,
    };
    if config.plan {
        let output = execute_plan(&config).map_err(str::to_owned)?;
        println!("{output}");
        return Ok(());
    }
    validate_confirmation(config.confirm.as_deref()).map_err(str::to_owned)?;
    let env_map = if !config.dry_run {
        if !geteuid().is_root() {
            return Err("host_root_required".to_owned());
        }
        let map = read_env_map(&config.root.join("private/selfhost.env")).map_err(str::to_owned)?;
        check_legacy_storage_mode(&config.root, &map).map_err(str::to_owned)?;
        map
    } else {
        std::collections::BTreeMap::new()
    };
    let gateway = resolve_gateway_url(config.gateway_url.as_deref())
        .await
        .map_err(str::to_owned)?;
    let apikey = std::env::var(&config.apikey_env)
        .ok()
        .or_else(|| env_map.get(&config.apikey_env).cloned())
        .ok_or_else(|| "reset_authorization_failed".to_owned())?;
    let token =
        std::env::var(&config.token_env).map_err(|_| "reset_authorization_failed".to_owned())?;
    let password = read_password(&config).map_err(str::to_owned)?;
    let mountinfo = fs::read_to_string("/proc/self/mountinfo")
        .map_err(|_| "invalid_mountinfo_entry".to_owned())?;
    let output = execute_reset_with_auth(
        &config,
        ResetAuthCredentials {
            gateway_url: &gateway,
            apikey: &apikey,
            bearer_token: &token,
            password: &password,
        },
        &mountinfo,
        |api, key, tok, pw| async move { authorize_reset_live(&api, &key, &tok, &pw).await },
    )
    .await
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
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn make_layout(root: &Path) {
        fs::create_dir_all(root.join("source")).unwrap();
        fs::create_dir_all(root.join("private")).unwrap();
        fs::set_permissions(root.join("private"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::create_dir_all(root.join("www")).unwrap();
        for name in REQUIRED_DATA_ENTRIES {
            fs::create_dir_all(root.join("data").join(name)).unwrap();
        }
        for rel in ["", "source", "data", "www"] {
            let p = if rel.is_empty() {
                root.to_path_buf()
            } else {
                root.join(rel)
            };
            fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn parses_cli_flags_and_requires_exact_confirmation() {
        let args: Vec<String> = [
            "--root",
            "/srv/portal",
            "--confirm",
            "RESET CONFIRM",
            "--gateway-url",
            "http://127.0.0.1:54321",
            "--dry-run",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let ResetCommand::Execute(cfg) = parse_args(&args).unwrap() else {
            panic!("expected Execute command");
        };
        assert_eq!(cfg.root, PathBuf::from("/srv/portal"));
        assert_eq!(cfg.confirm.as_deref(), Some("RESET CONFIRM"));
        assert_eq!(cfg.gateway_url.as_deref(), Some("http://127.0.0.1:54321"));
        assert!(cfg.dry_run);

        assert_eq!(validate_confirmation(Some("RESET CONFIRM")), Ok(()));
        for bad in [
            None,
            Some("reset confirm"),
            Some("RESET CONFIRM "),
            Some("DELETE"),
            Some(""),
        ] {
            assert_eq!(validate_confirmation(bad), Err("invalid_confirmation"));
        }
        assert_eq!(parse_args(&["--bogus".to_owned()]), Err("unknown_flag"));
        assert_eq!(
            parse_args(&["--confirm".to_owned()]),
            Err("missing_flag_value")
        );
    }

    #[test]
    fn decodes_mountinfo_octal_escapes_and_rejects_descendant_mounts() {
        assert_eq!(
            decode_mountinfo_escapes(r"/mnt/portal\040data\011copy\134dir").unwrap(),
            "/mnt/portal data\tcopy\\dir"
        );
        assert_eq!(
            decode_mountinfo_escapes(r"/mnt/bad\08"),
            Err("invalid_mountinfo_escape")
        );
        assert_eq!(
            decode_mountinfo_escapes(r"/mnt/nul\000byte"),
            Err("invalid_mountinfo_escape")
        );

        let data = Path::new("/opt/luminovia portal/data");
        let sibling_mount =
            "36 35 98:0 / /opt/luminovia\\040portal/data2 rw,relatime - ext4 /dev/sda1 rw\n";
        assert_eq!(check_mountinfo_against_data(data, sibling_mount), Ok(()));

        let equal_mount =
            "36 35 98:0 / /opt/luminovia\\040portal/data rw,relatime - ext4 /dev/sda1 rw\n";
        assert_eq!(
            check_mountinfo_against_data(data, equal_mount),
            Err("separate_data_mount")
        );

        let nested_mount = "36 35 98:0 / /opt/luminovia\\040portal/data/postgres rw,relatime - ext4 /dev/sdb1 rw\n";
        assert_eq!(
            check_mountinfo_against_data(data, nested_mount),
            Err("separate_data_mount")
        );

        assert_eq!(
            check_mountinfo_against_data(data, "malformed line\n"),
            Err("invalid_mountinfo_entry")
        );
    }

    #[test]
    fn enforces_exact_data_entries_and_trusted_directory_rules() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("portal");
        make_layout(&root);
        assert_eq!(validate_trusted_directory(&root, true), Ok(()));
        assert_eq!(check_data_dir_entries(&root.join("data")), Ok(()));

        fs::create_dir(root.join("data/unexpected")).unwrap();
        assert_eq!(
            check_data_dir_entries(&root.join("data")),
            Err("unknown_data_entries")
        );
        fs::remove_dir(root.join("data/unexpected")).unwrap();

        fs::remove_dir(root.join("data/mailpit")).unwrap();
        assert_eq!(
            check_data_dir_entries(&root.join("data")),
            Err("unknown_data_entries")
        );
        let elsewhere = temp.path().join("mailpit-elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        symlink(&elsewhere, root.join("data/mailpit")).unwrap();
        assert_eq!(
            check_data_dir_entries(&root.join("data")),
            Err("unsafe_data_path")
        );

        let writable = temp.path().join("writable");
        fs::create_dir(&writable).unwrap();
        fs::set_permissions(&writable, fs::Permissions::from_mode(0o775)).unwrap();
        assert_eq!(
            validate_trusted_directory(&writable, true),
            Err("unsafe_installation_directory")
        );

        let link = temp.path().join("root-link");
        symlink(&root, &link).unwrap();
        assert_eq!(
            validate_trusted_directory(&link, true),
            Err("unsafe_installation_directory")
        );
    }

    #[test]
    fn validates_private_rfc1918_and_loopback_gateway_urls_only() {
        assert_eq!(
            validate_private_gateway_url("http://127.0.0.1:54321").unwrap(),
            "http://127.0.0.1:54321"
        );
        assert_eq!(
            validate_private_gateway_url("http://10.20.30.40:8000/").unwrap(),
            "http://10.20.30.40:8000"
        );
        assert_eq!(
            validate_private_gateway_url("http://172.18.0.5:8000").unwrap(),
            "http://172.18.0.5:8000"
        );
        assert_eq!(
            validate_private_gateway_url("http://192.168.1.10:8000").unwrap(),
            "http://192.168.1.10:8000"
        );
        assert_eq!(
            validate_private_gateway_url("http://[::1]:8000").unwrap(),
            "http://[::1]:8000"
        );

        for rejected in [
            "http://8.8.8.8:8000",
            "http://169.254.169.254:80",
            "http://0.0.0.0:8000",
            "http://example.com:8000",
            "http://localhost:8000",
            "https://127.0.0.1:8000",
            "http://user:pass@127.0.0.1:8000",
            "http://127.0.0.1:8000/redirect",
            "http://127.0.0.1:8000?next=https://evil.example",
            "http://127.0.0.1:0",
        ] {
            assert_eq!(
                validate_private_gateway_url(rejected),
                Err("unsafe_private_gateway_address"),
                "{rejected}"
            );
        }

        let docker_nets = json!({
            BACKEND_NETWORK: { "IPAddress": "172.19.0.7" }
        });
        assert_eq!(
            gateway_url_from_docker_networks(docker_nets.to_string().as_bytes()).unwrap(),
            "http://172.19.0.7:8000"
        );
        let loopback_docker = json!({
            BACKEND_NETWORK: { "IPAddress": "127.0.0.1" }
        });
        assert_eq!(
            gateway_url_from_docker_networks(loopback_docker.to_string().as_bytes()),
            Err("unsafe_private_gateway_address")
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn execute_reset_with_auth_gates_confirmation_and_authorization() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("portal");
        make_layout(&root);
        let mountinfo = "22 21 8:1 / / rw,relatime - ext4 /dev/sda1 rw\n";

        let mut cfg = ResetLiveConfig {
            root: root.clone(),
            receipt_path: root.join("private/reset-state.json"),
            confirm: Some("WRONG".to_owned()),
            dry_run: true,
            ..Default::default()
        };
        let mut called = false;
        let err = execute_reset_with_auth(
            &cfg,
            ResetAuthCredentials {
                gateway_url: "http://127.0.0.1:8000",
                apikey: "publishable",
                bearer_token: "abc.def.ghi",
                password: "secret",
            },
            mountinfo,
            |_, _, _, _| {
                called = true;
                async { Ok(true) }
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err, "invalid_confirmation");
        assert!(!called);

        cfg.confirm = Some(REQUIRED_CONFIRMATION.to_owned());
        let denied = execute_reset_with_auth(
            &cfg,
            ResetAuthCredentials {
                gateway_url: "http://127.0.0.1:8000",
                apikey: "publishable",
                bearer_token: "abc.def.ghi",
                password: "wrong",
            },
            mountinfo,
            |_, _, _, _| async { Ok(false) },
        )
        .await
        .unwrap_err();
        assert_eq!(denied, "reset_authorization_failed");

        let ok = execute_reset_with_auth(
            &cfg,
            ResetAuthCredentials {
                gateway_url: "http://127.0.0.1:8000",
                apikey: "publishable",
                bearer_token: "abc.def.ghi",
                password: "correct",
            },
            mountinfo,
            |api, key, tok, pw| async move {
                assert_eq!(api, "http://127.0.0.1:8000");
                assert_eq!(key, "publishable");
                assert_eq!(tok, "abc.def.ghi");
                assert_eq!(pw, "correct");
                Ok(true)
            },
        )
        .await
        .unwrap();
        assert_eq!(ok["status"], "dry_run_authorized");
    }
}
