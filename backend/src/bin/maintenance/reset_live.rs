// Self-contained Rust module implementing the live reset state machine.
// Full behavioral parity with deploy/hostinger/reset-live.py.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use jiff::{SignedDuration, Timestamp};
use luminovia_backend::hex::{encode_lower, is_lower_hex, sha256_hex};
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fmt,
    fs::{self, File, OpenOptions},
    future::Future,
    io::{self, IsTerminal, Read, Write},
    net::IpAddr,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    process::Command,
    time::timeout,
};

const ROOT: &str = "/opt/luminovia-portal";
const ORIGIN: &str = "https://cms.luminovia.org";
const HOST_HEADER: &str = "cms.luminovia.org";
const MOUNTS: [(&str, &str, &str); 3] = [
    ("postgres", "db", "/var/lib/postgresql/data"),
    ("storage", "storage", "/var/lib/storage"),
    ("mailpit", "mailpit", "/data"),
];
const NETWORK: &str = "luminovia-portal-backend";
const WEB_PATH: &str = "/__portal/hosted-reset";
const WEB_CONFIRMATION: &str = "RESET CONFIRM";
const STORAGE_ONLY: &str = "PORTAL_RUST_STORAGE_ONLY";
const MAX_REQUEST: usize = 24 * 1024;
const MAX_HTTP_HEAD: usize = 32 * 1024;
const MAX_AUTH_RESPONSE: usize = 256 * 1024;
const RESET_PLAN: &str = "deploy/hostinger/reset-queries.json";
const PLAN_SHA256: &str = "ee16124c62bc1dbcf6f3a5419565efe3af6ac1059ba21ceab8100336c51d55c2";
const CAPTURE_PLAN: &str = "deploy/hostinger/backups/database-queries.json";
const UPDATER_PLAN_SHA256: &str =
    "fbf2126c0a74fa0189446d086bbca6af72c23570c610b7944345b3d3abe0ca41";
const DB_CONTAINER: &str = "luminovia-supabase-db-1";
const GW_CONTAINER: &str = "luminovia-supabase-api-gw-1";
const MAINTENANCE_LOCK: &str = "/run/lock/luminovia-maintenance.lock";
const COMPLETE_BACKUP_DEST: &str = "/var/backups/luminovia-complete";
const COMPLETE_BACKUP_FORMAT: &str = "luminovia-complete-backup-v1";
const COMPLETE_BACKUP_MAX_AGE_SECS: i64 = 26 * 3600;
const MAX_BACKUP_MANIFEST_BYTES: u64 = 1024 * 1024;
const MIGRATION_LOCK_TIMEOUT_MS: u64 = 5_000;
const MIGRATION_STATEMENT_TIMEOUT_MS: u64 = 180_000;
const MIGRATION_TRANSACTION_TIMEOUT_MS: u64 = 240_000;
const WRITERS: [&str; 6] = ["auth", "rest", "realtime", "storage", "api-gw", "functions"];
const EDGE_WORKERS: [&str; 6] = [
    "entry",
    "files",
    "identity",
    "integration",
    "launch",
    "platform",
];
const TRANSACTION_COMMANDS: [&str; 9] = [
    "BEGIN",
    "START",
    "COMMIT",
    "END",
    "ROLLBACK",
    "ABORT",
    "SAVEPOINT",
    "RELEASE",
    "PREPARE",
];
const WRAPPED_LEGACY_MIGRATION_HASHES: [&str; 5] = [
    "6f818242ba0b1da6f4e001f1ca1b374940cc329c36be49564a6c0e9fe59fafd2",
    "51ea63a26ae826ca177ed5a5c300730d11339ba8df7facf1be86429a9f7d8da5",
    "1af2468506fe28aa26ad29b4dbac6f871fcfec71800fa01377e6201cf13be8a4",
    "a95b69fbca6231edc433a727a25988a81d9e9e2728c22ef7b01ca041a0cef76d",
    "e7f7c2952b40bc2f9416aef07f60f4c75e24e427398a5798f5d477c4ac1e094b",
];

type EnvMap = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
enum ResetError {
    Update(String),
    Permission(&'static str),
}

impl ResetError {
    fn update(code: impl Into<String>) -> Self {
        Self::Update(code.into())
    }

    fn code(&self) -> &str {
        match self {
            Self::Update(code) => code,
            Self::Permission(code) => code,
        }
    }
}

impl fmt::Display for ResetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for ResetError {}

fn require(condition: bool, reason: &'static str) -> Result<(), ResetError> {
    if condition {
        Ok(())
    } else {
        Err(ResetError::update(reason))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Uuid([u8; 16]);

impl Uuid {
    fn parse(raw: &str) -> Result<Self, ResetError> {
        let hex: Vec<u8> = match raw.len() {
            36 => {
                let bytes = raw.as_bytes();
                if bytes[8] != b'-' || bytes[13] != b'-' || bytes[18] != b'-' || bytes[23] != b'-' {
                    return Err(ResetError::update("invalid_reset_identity"));
                }
                bytes
                    .iter()
                    .copied()
                    .enumerate()
                    .filter(|(idx, _)| !matches!(idx, 8 | 13 | 18 | 23))
                    .map(|(_, b)| b)
                    .collect()
            }
            32 => raw.as_bytes().to_vec(),
            _ => return Err(ResetError::update("invalid_reset_identity")),
        };
        if hex.len() != 32 {
            return Err(ResetError::update("invalid_reset_identity"));
        }
        let mut out = [0u8; 16];
        for (idx, pair) in hex.as_chunks::<2>().0.iter().enumerate() {
            let hi = hex_nibble(pair[0])?;
            let lo = hex_nibble(pair[1])?;
            out[idx] = (hi << 4) | lo;
        }
        Ok(Self(out))
    }

    #[cfg(test)]
    fn random() -> Self {
        let mut bytes: [u8; 16] = rand::random();
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Self(bytes)
    }
}

fn hex_nibble(b: u8) -> Result<u8, ResetError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(ResetError::update("invalid_reset_identity")),
    }
}

impl fmt::Display for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for (idx, byte) in self.0.iter().enumerate() {
            if matches!(idx, 4 | 6 | 8 | 10) {
                f.write_str("-")?;
            }
            let chars = [HEX[(byte >> 4) as usize], HEX[(byte & 0x0f) as usize]];
            f.write_str(std::str::from_utf8(&chars).unwrap_or(""))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComposeKind {
    Backend,
}

#[derive(Debug, Clone, Deserialize)]
struct ResetPlan {
    bootstrap: String,
    reload: String,
    quota: String,
    admin: [String; 2],
    identity: [String; 3],
    inventory: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct UpdaterQueries {
    record: [String; 4],
    lock: String,
    history: String,
    probes: String,
}

#[derive(Debug, Clone, Deserialize)]
struct SessionEvidence {
    created_at: String,
    not_after: Option<String>,
    observed_at: String,
}

trait ResetUpdater {
    fn source(&self) -> &Path;
    fn private_dir(&self) -> &Path;
    fn www_dir(&self) -> &Path;
    fn maintenance_flag(&self) -> &Path;
    fn current_commit(&self) -> Option<&str>;
    fn manual_recovery_required(&self) -> bool;

    fn mountinfo(&self) -> Result<String, ResetError>;
    fn command<'a>(
        &'a self,
        args: &'a [&'a str],
        input: Option<&'a [u8]>,
        timeout_secs: u64,
    ) -> impl Future<Output = Result<Vec<u8>, ResetError>> + 'a;
    fn sql<'a>(
        &'a self,
        statement: &'a str,
    ) -> impl Future<Output = Result<String, ResetError>> + 'a;
    fn compose<'a>(
        &'a self,
        kind: ComposeKind,
        args: &'a [&'a str],
    ) -> impl Future<Output = Result<(), ResetError>> + 'a;
    fn health<'a>(
        &'a self,
        env: &'a EnvMap,
        private_api: bool,
    ) -> impl Future<Output = Result<(), ResetError>> + 'a;
    fn private_gateway(&self) -> impl Future<Output = Result<String, ResetError>> + '_ {
        async { default_private_gateway(self).await }
    }
    fn auth_request<'a>(
        &'a self,
        gateway: &'a str,
        key: &'a str,
        route: &'a str,
        body: Option<&'a Value>,
        token: Option<&'a str>,
    ) -> impl Future<Output = Result<Value, ResetError>> + 'a {
        async move { default_auth_request(gateway, key, route, body, token).await }
    }
    fn start_backend(&self) -> impl Future<Output = Result<(), ResetError>> + '_ {
        async { default_start_backend(self).await }
    }
    fn recreate<'a>(
        &'a self,
        env: &'a EnvMap,
        migrations: &'a [String],
        email: &'a str,
        password: &'a str,
    ) -> impl Future<Output = Result<(), ResetError>> + 'a {
        async move { default_recreate(self, env, migrations, email, password).await }
    }
}

fn now_iso() -> String {
    Timestamp::now().to_string()
}

fn is_sha40(value: &str) -> bool {
    is_lower_hex(value, 40)
}

fn is_sha64(value: &str) -> bool {
    is_lower_hex(value, 64)
}

fn is_14_digits(value: &str) -> bool {
    value.len() == 14 && value.bytes().all(|b| b.is_ascii_digit())
}

fn is_migration_name(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn parse_migration_filename(filename: &str) -> Option<(&str, &str)> {
    let stem = filename.strip_suffix(".sql")?;
    if stem.len() < 16 {
        return None;
    }
    let (version, rest) = stem.split_at(14);
    let name = rest.strip_prefix('_')?;
    if is_14_digits(version) && is_migration_name(name) {
        Some((version, name))
    } else {
        None
    }
}

fn random_hex_12() -> String {
    let bytes: [u8; 6] = rand::random();
    encode_lower(&bytes)
}

fn canonical_json_push_str(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c if c.is_ascii() => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{:04x}", unit));
                }
            }
        }
    }
    out.push('"');
}

fn canonical_json_write(out: &mut String, value: &Value) -> Result<(), ResetError> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(v) => out.push_str(if *v { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::String(s) => canonical_json_push_str(out, s),
        Value::Array(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                canonical_json_write(out, item)?;
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            let sorted: BTreeMap<&str, &Value> = map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            for (idx, (k, v)) in sorted.into_iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                canonical_json_push_str(out, k);
                out.push(':');
                canonical_json_write(out, v)?;
            }
            out.push('}');
        }
    }
    Ok(())
}

fn canonical_digest(value: &Value) -> Result<String, ResetError> {
    let mut out = String::new();
    canonical_json_write(&mut out, value)?;
    Ok(sha256_hex(out.as_bytes()))
}

#[cfg(unix)]
fn is_root_user() -> bool {
    rustix::process::geteuid().is_root()
}

#[cfg(not(unix))]
fn is_root_user() -> bool {
    false
}

#[cfg(unix)]
fn trusted_directory(path: &Path) -> Result<(), ResetError> {
    use std::os::unix::fs::MetadataExt;
    let info = fs::symlink_metadata(path)
        .map_err(|_| ResetError::update("unsafe_installation_directory"))?;
    require(
        info.is_dir() && info.uid() == 0 && (info.mode() & 0o022) == 0,
        "unsafe_installation_directory",
    )
}

#[cfg(not(unix))]
fn trusted_directory(path: &Path) -> Result<(), ResetError> {
    let info = fs::symlink_metadata(path)
        .map_err(|_| ResetError::update("unsafe_installation_directory"))?;
    require(info.is_dir(), "unsafe_installation_directory")
}

#[cfg(unix)]
fn same_device(a: &Path, b: &Path) -> Result<bool, ResetError> {
    use std::os::unix::fs::MetadataExt;
    let ma = fs::metadata(a).map_err(|_| ResetError::update("unsafe_data_path"))?;
    let mb = fs::metadata(b).map_err(|_| ResetError::update("unsafe_data_path"))?;
    Ok(ma.dev() == mb.dev())
}

#[cfg(not(unix))]
fn same_device(_a: &Path, _b: &Path) -> Result<bool, ResetError> {
    Ok(true)
}

#[cfg(unix)]
fn create_dir_mode(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(mode).create(path)
}

#[cfg(not(unix))]
fn create_dir_mode(path: &Path, _mode: u32) -> io::Result<()> {
    fs::create_dir(path)
}

#[cfg(unix)]
fn set_file_mode(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_file_mode(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn open_private_new(path: &Path, mode: u32) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
}

#[cfg(not(unix))]
fn open_private_new(path: &Path, _mode: u32) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

#[cfg(unix)]
fn open_nofollow_readonly(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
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

fn private_directory(path: &Path) -> Result<(), ResetError> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(ResetError::update("unsafe_private_directory"));
        }
    } else {
        fs::create_dir_all(path).map_err(|_| ResetError::update("unsafe_private_directory"))?;
        let meta = fs::symlink_metadata(path)
            .map_err(|_| ResetError::update("unsafe_private_directory"))?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(ResetError::update("unsafe_private_directory"));
        }
    }
    set_file_mode(path, 0o700).map_err(|_| ResetError::update("unsafe_private_directory"))
}

fn atomic_json(path: &Path, value: &Value) -> Result<(), ResetError> {
    let parent = path
        .parent()
        .ok_or_else(|| ResetError::update("unsafe_private_directory"))?;
    private_directory(parent)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| ResetError::update("unsafe_private_directory"))?;
    let temp = parent.join(format!("{name}.{}.tmp", random_hex_12()));
    let mut file = open_private_new(&temp, 0o600)
        .map_err(|_| ResetError::update("unsafe_private_directory"))?;
    let result = (|| -> io::Result<()> {
        let mut bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
        bytes.push(b'\n');
        file.write_all(&bytes)?;
        file.flush()?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(&temp);
        return Err(ResetError::update("unsafe_private_directory"));
    }
    if fs::rename(&temp, path).is_err() {
        let _ = fs::remove_file(&temp);
        return Err(ResetError::update("unsafe_private_directory"));
    }
    Ok(())
}

fn unescape_mountinfo_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && (b'0'..=b'7').contains(&bytes[i + 1])
            && (b'0'..=b'7').contains(&bytes[i + 2])
            && (b'0'..=b'7').contains(&bytes[i + 3])
        {
            let val =
                ((bytes[i + 1] - b'0') << 6) | ((bytes[i + 2] - b'0') << 3) | (bytes[i + 3] - b'0');
            out.push(val);
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn check_mounts(data: &Path, mountinfo: &str) -> Result<(), ResetError> {
    // Reject mounted descendants before renaming or recursively removing data.
    for line in mountinfo.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let field = line
            .split_whitespace()
            .nth(4)
            .ok_or_else(|| ResetError::update("separate_data_mount"))?;
        let unescaped = unescape_mountinfo_path(field);
        let mount = Path::new(&unescaped);
        require(
            mount != data && !mount.starts_with(data),
            "separate_data_mount",
        )?;
    }
    let expected: BTreeSet<String> = MOUNTS.iter().map(|(n, _, _)| (*n).to_owned()).collect();
    let mut actual = BTreeSet::new();
    let entries = fs::read_dir(data).map_err(|_| ResetError::update("unsafe_data_path"))?;
    for entry in entries {
        let entry = entry.map_err(|_| ResetError::update("unsafe_data_path"))?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| ResetError::update("unknown_data_entries"))?;
        actual.insert(name);
    }
    require(actual == expected, "unknown_data_entries")?;
    for (name, _, _) in MOUNTS {
        let target = data.join(name);
        let lstat =
            fs::symlink_metadata(&target).map_err(|_| ResetError::update("unsafe_data_path"))?;
        require(
            lstat.is_dir() && same_device(&target, data)?,
            "unsafe_data_path",
        )?;
    }
    Ok(())
}

async fn default_private_gateway(
    updater: &(impl ResetUpdater + ?Sized),
) -> Result<String, ResetError> {
    let raw = updater
        .command(
            &[
                "docker",
                "inspect",
                "--format",
                "{{json .NetworkSettings.Networks}}",
                GW_CONTAINER,
            ],
            None,
            300,
        )
        .await?;
    let networks: Value = serde_json::from_slice(&raw)
        .map_err(|_| ResetError::update("unsafe_private_gateway_address"))?;
    let ip_str = networks
        .get(NETWORK)
        .and_then(|n| n.get("IPAddress"))
        .and_then(Value::as_str)
        .ok_or_else(|| ResetError::update("unsafe_private_gateway_address"))?;
    let addr: IpAddr = ip_str
        .parse()
        .map_err(|_| ResetError::update("unsafe_private_gateway_address"))?;
    match addr {
        IpAddr::V4(v4) if v4.is_private() && !v4.is_loopback() => {
            Ok(format!("http://{v4}:8000/auth/v1"))
        }
        _ => Err(ResetError::update("unsafe_private_gateway_address")),
    }
}

async fn default_auth_request(
    gateway: &str,
    key: &str,
    route: &str,
    body: Option<&Value>,
    token: Option<&str>,
) -> Result<Value, ResetError> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| ResetError::update("auth_request_failed"))?;
    let url = format!("{gateway}{route}");
    let mut request = match body {
        Some(payload) => client.post(&url).json(payload),
        None => client.get(&url),
    };
    request = request
        .header("apikey", key)
        .header("Content-Type", "application/json");
    if let Some(bearer) = token {
        request = request.header("Authorization", format!("Bearer {bearer}"));
    }
    let mut response = request
        .send()
        .await
        .map_err(|_| ResetError::update("auth_request_failed"))?;
    if response.status().is_redirection() {
        return Err(ResetError::update("unexpected_auth_redirect"));
    }
    if !response.status().is_success() {
        return Err(ResetError::update("auth_request_failed"));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| ResetError::update("auth_request_failed"))?
    {
        if bytes.len() + chunk.len() > MAX_AUTH_RESPONSE {
            return Err(ResetError::update("oversized_auth_response"));
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| ResetError::update("auth_request_failed"))
}

fn reset_plan(source: &Path) -> Result<ResetPlan, ResetError> {
    // Bind one immutable set of reviewed operations for this single-use
    // process before authorizing a reset or moving any data directory.
    let path = source.join(RESET_PLAN);
    let file =
        open_nofollow_readonly(&path).map_err(|_| ResetError::update("invalid_reset_plan"))?;
    let info = file
        .metadata()
        .map_err(|_| ResetError::update("invalid_reset_plan"))?;
    require(info.is_file() && info.len() <= 65536, "unsafe_reset_plan")?;
    let mut data = Vec::new();
    file.take(65537)
        .read_to_end(&mut data)
        .map_err(|_| ResetError::update("invalid_reset_plan"))?;
    require(data.len() <= 65536, "unsafe_reset_plan")?;
    require(sha256_hex(&data) == PLAN_SHA256, "unverified_reset_plan")?;
    serde_json::from_slice(&data).map_err(|_| ResetError::update("invalid_reset_plan"))
}

fn session_valid(raw: &str, fresh: bool) -> bool {
    let Ok(info) = serde_json::from_str::<SessionEvidence>(raw) else {
        return false;
    };
    let Ok(created) = info.created_at.parse::<Timestamp>() else {
        return false;
    };
    let Ok(observed) = info.observed_at.parse::<Timestamp>() else {
        return false;
    };
    if created > observed {
        return false;
    }
    if fresh && created.duration_until(observed) >= SignedDuration::from_mins(5) {
        return false;
    }
    match info.not_after {
        None => true,
        Some(not_after) => not_after
            .parse::<Timestamp>()
            .is_ok_and(|expiry| expiry > observed),
    }
}

async fn assert_current_admin(
    updater: &(impl ResetUpdater + ?Sized),
    user: &Uuid,
    session: &Uuid,
    fresh: bool,
) -> Result<(), ResetError> {
    let plan = reset_plan(updater.source())?;
    let [start, middle, end] = &plan.identity;
    let statement = format!("{start}{user}{middle}{session}{end}");
    let raw = updater.sql(&statement).await?;
    require(session_valid(&raw, fresh), "current_administrator_required")
}

#[cfg(test)]
async fn assert_current_admin_raw(
    updater: &(impl ResetUpdater + ?Sized),
    _user: &str,
    _session: &Uuid,
    _fresh: bool,
) -> Result<(), ResetError> {
    let _ = updater;
    Err(ResetError::update("invalid_reset_identity"))
}

fn clean_inventory(raw: &str, user: &Uuid) -> bool {
    let mut rows = Vec::new();
    for line in raw.split('\n') {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return false;
        };
        rows.push(value);
    }
    let user_str = user.to_string();
    rows.len() == 2
        && rows.contains(&json!(["users", user_str]))
        && rows.contains(&json!(["user_roles", user_str, "admin"]))
}

async fn verified_identity(
    updater: &(impl ResetUpdater + ?Sized),
    gateway: &str,
    key: &str,
    token: &str,
) -> Result<(Uuid, Uuid, Option<String>), ResetError> {
    // Trust the decoded session identifier only after native Auth has verified the JWT.
    let identity = updater
        .auth_request(gateway, key, "/user", None, Some(token))
        .await?;
    let mut parts = token.split('.');
    let (_, Some(segment), Some(_), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(ResetError::update("invalid_reset_identity"));
    };
    let decoded = URL_SAFE_NO_PAD
        .decode(segment.trim_end_matches('='))
        .map_err(|_| ResetError::update("invalid_reset_identity"))?;
    let claims: Value = serde_json::from_slice(&decoded)
        .map_err(|_| ResetError::update("invalid_reset_identity"))?;
    let user = identity
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| ResetError::update("invalid_reset_identity"))
        .and_then(Uuid::parse)?;
    let sub = claims
        .get("sub")
        .and_then(Value::as_str)
        .ok_or_else(|| ResetError::update("invalid_reset_identity"))
        .and_then(Uuid::parse)?;
    require(sub == user, "session_identity_mismatch")?;
    let session = claims
        .get("session_id")
        .and_then(Value::as_str)
        .ok_or_else(|| ResetError::update("invalid_reset_identity"))
        .and_then(Uuid::parse)?;
    let email = identity
        .get("email")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok((user, session, email))
}

async fn authenticate(
    updater: &(impl ResetUpdater + ?Sized),
    env: &EnvMap,
    email: &str,
    password: &str,
) -> Result<(Uuid, Uuid), ResetError> {
    let gateway = updater.private_gateway().await?;
    let key = env
        .get("SUPABASE_PUBLISHABLE_KEY")
        .map(String::as_str)
        .ok_or_else(|| ResetError::update("invalid_private_environment"))?;
    let body = json!({"email": email, "password": password});
    let signed_in = updater
        .auth_request(
            &gateway,
            key,
            "/token?grant_type=password",
            Some(&body),
            None,
        )
        .await?;
    let token = signed_in
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| ResetError::update("auth_request_failed"))?;
    let (user, session, _) = verified_identity(updater, &gateway, key, token).await?;
    assert_current_admin(updater, &user, &session, true).await?;
    Ok((user, session))
}

fn read_environment(path: &Path, unique_prefixes: &[&str]) -> Result<EnvMap, ResetError> {
    let text =
        fs::read_to_string(path).map_err(|_| ResetError::update("invalid_private_environment"))?;
    let mut result = BTreeMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, raw_val)) = line.split_once('=') else {
            return Err(ResetError::update("invalid_private_environment"));
        };
        if key.is_empty()
            || !key.as_bytes()[0].is_ascii_uppercase()
            || !key
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(ResetError::update("invalid_private_environment"));
        }
        if result.contains_key(key) && unique_prefixes.iter().any(|p| key.starts_with(p)) {
            return Err(ResetError::update("duplicate_native_setting"));
        }
        let bytes = raw_val.as_bytes();
        let value = if bytes.len() >= 2
            && bytes[0] == bytes[bytes.len() - 1]
            && matches!(bytes[0], b'"' | b'\'')
        {
            &raw_val[1..raw_val.len() - 1]
        } else {
            raw_val
        };
        if value.bytes().any(|b| b < 32) {
            return Err(ResetError::update("invalid_private_environment"));
        }
        result.insert(key.to_owned(), value.to_owned());
    }
    Ok(result)
}

fn visible_sql(source: &str) -> Result<String, ResetError> {
    let bytes = source.as_bytes();
    let mut result = String::with_capacity(source.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if source[index..].starts_with("--") {
            match source[index + 2..].find('\n') {
                Some(offset) => index = index + 2 + offset,
                None => index = bytes.len(),
            }
            result.push(' ');
        } else if source[index..].starts_with("/*") {
            let mut depth = 1usize;
            index += 2;
            while index < bytes.len() && depth > 0 {
                if source[index..].starts_with("/*") {
                    depth += 1;
                    index += 2;
                } else if source[index..].starts_with("*/") {
                    depth -= 1;
                    index += 2;
                } else {
                    let ch_len = source[index..].chars().next().map_or(1, char::len_utf8);
                    index += ch_len;
                }
            }
            require(depth == 0, "invalid_migration_sql")?;
            result.push(' ');
        } else if matches!(bytes[index], b'"' | b'\'') {
            let quote = bytes[index];
            let escaped = quote == b'\''
                && index > 0
                && matches!(bytes[index - 1], b'E' | b'e')
                && (index < 2 || {
                    let prev = source[..index - 1].chars().next_back();
                    prev.is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
                });
            index += 1;
            let mut closed = false;
            while index < bytes.len() {
                if bytes[index] == quote {
                    if index + 1 < bytes.len() && bytes[index + 1] == quote {
                        index += 2;
                        continue;
                    }
                    index += 1;
                    closed = true;
                    break;
                }
                if bytes[index] == b'\\' && escaped {
                    index += 1;
                    require(index < bytes.len(), "invalid_migration_sql")?;
                    let ch_len = source[index..].chars().next().map_or(1, char::len_utf8);
                    index += ch_len;
                } else {
                    let ch_len = source[index..].chars().next().map_or(1, char::len_utf8);
                    index += ch_len;
                }
            }
            require(closed, "invalid_migration_sql")?;
            result.push(' ');
        } else if bytes[index] == b'$'
            && (index == 0 || {
                let prev = source[..index].chars().next_back();
                prev.is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '$'))
            })
        {
            if let Some(delim_len) = dollar_delimiter_len(&source[index..]) {
                let delim = &source[index..index + delim_len];
                let end = source[index + delim_len..]
                    .find(delim)
                    .ok_or_else(|| ResetError::update("invalid_migration_sql"))?;
                index = index + delim_len + end + delim_len;
                result.push(' ');
            } else {
                result.push('$');
                index += 1;
            }
        } else {
            let ch = source[index..]
                .chars()
                .next()
                .ok_or_else(|| ResetError::update("invalid_migration_sql"))?;
            result.push(ch);
            index += ch.len_utf8();
        }
    }
    Ok(result)
}

fn dollar_delimiter_len(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    if bytes.first() != Some(&b'$') {
        return None;
    }
    if bytes.get(1) == Some(&b'$') {
        return Some(2);
    }
    let first = *bytes.get(1)?;
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return None;
    }
    let mut i = 2;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'$' {
            return Some(i + 1);
        }
        if !(b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        i += 1;
    }
    None
}

fn migration_execution_source(source: &str) -> String {
    let hash = sha256_hex(source.as_bytes());
    if WRAPPED_LEGACY_MIGRATION_HASHES.contains(&hash.as_str()) {
        format!("BEGIN;\n{source}\nCOMMIT;\n")
    } else {
        source.to_owned()
    }
}

fn match_migration_begin_end(source: &str) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut idx = 0usize;
    loop {
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if source[idx..].starts_with("--") {
            let nl = source[idx..].find('\n')?;
            idx += nl + 1;
            continue;
        }
        break;
    }
    let rest = &source[idx..];
    let lower = rest.to_ascii_lowercase();
    let after_begin = if lower.starts_with("begin") {
        idx + 5
    } else {
        return None;
    };
    let mut cursor = after_begin;
    while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    if source[cursor..]
        .to_ascii_lowercase()
        .starts_with("transaction")
    {
        if cursor == after_begin {
            return None;
        }
        cursor += "transaction".len();
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
    }
    if bytes.get(cursor) == Some(&b';') {
        Some(cursor + 1)
    } else {
        None
    }
}

fn match_migration_commit_start(source: &str) -> Option<usize> {
    let trimmed_end = source.trim_end();
    let line_start = trimmed_end.rfind('\n').map_or(0, |pos| pos + 1);
    let line = &trimmed_end[line_start..];
    if line.trim().eq_ignore_ascii_case("commit;") {
        Some(line_start)
    } else {
        None
    }
}

fn contains_sql_word(upper: &str, word: &str) -> bool {
    let mut start = 0;
    while let Some(pos) = upper[start..].find(word) {
        let abs = start + pos;
        let before_ok = abs == 0
            || !upper[..abs]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
        let after = abs + word.len();
        let after_ok = after == upper.len()
            || !upper[after..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn has_alter_system(upper: &str) -> bool {
    let tokens: Vec<&str> = upper.split_whitespace().collect();
    tokens
        .windows(2)
        .any(|pair| pair[0] == "ALTER" && pair[1].starts_with("SYSTEM"))
        && contains_sql_word(upper, "ALTER")
        && contains_sql_word(upper, "SYSTEM")
}

fn has_copy_program(upper: &str) -> bool {
    if !contains_sql_word(upper, "COPY") {
        return false;
    }
    let copy_pos = upper.find("COPY").unwrap_or(0);
    contains_sql_word(&upper[copy_pos + 4..], "PROGRAM")
}

fn migration_statements(source: &str) -> Result<Vec<String>, ResetError> {
    let executed = migration_execution_source(source);
    let visible = visible_sql(&executed)?;
    let statements: Vec<String> = visible
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    require(
        statements.len() >= 2
            && matches!(
                statements[0].to_ascii_lowercase().as_str(),
                "begin" | "begin transaction"
            )
            && statements.last().map(|s| s.to_ascii_lowercase()).as_deref() == Some("commit"),
        "migration_requires_single_transaction",
    )?;
    require(
        match_migration_begin_end(&executed).is_some()
            && match_migration_commit_start(&executed).is_some(),
        "migration_transaction_delimiters_require_own_lines",
    )?;
    Ok(statements[1..statements.len() - 1].to_vec())
}

fn reviewed_transaction(source: &str) -> Result<(), ResetError> {
    for statement in migration_statements(source)? {
        let upper = statement.to_ascii_uppercase();
        let first = upper.split_whitespace().next().unwrap_or("");
        require(
            !TRANSACTION_COMMANDS.contains(&first)
                && !contains_sql_word(&upper, "STANDARD_CONFORMING_STRINGS")
                && !has_alter_system(&upper)
                && !has_copy_program(&upper),
            "reviewed_migration_transaction_escape",
        )?;
    }
    Ok(())
}

fn installed_queries(source: &Path) -> Result<UpdaterQueries, ResetError> {
    let path = source.join(CAPTURE_PLAN);
    let file =
        open_nofollow_readonly(&path).map_err(|_| ResetError::update("invalid_updater_queries"))?;
    let info = file
        .metadata()
        .map_err(|_| ResetError::update("invalid_updater_queries"))?;
    if !info.is_file() || info.len() > 1024 * 1024 {
        return Err(ResetError::update("unsafe_updater_queries"));
    }
    let mut payload = Vec::new();
    file.take(1024 * 1024 + 1)
        .read_to_end(&mut payload)
        .map_err(|_| ResetError::update("invalid_updater_queries"))?;
    if payload.len() as u64 != info.len() {
        return Err(ResetError::update("unsafe_updater_queries"));
    }
    let parsed: Value = serde_json::from_slice(&payload)
        .map_err(|_| ResetError::update("invalid_updater_queries"))?;
    let updater_val = parsed
        .get("updater")
        .ok_or_else(|| ResetError::update("invalid_updater_queries"))?;
    require(
        canonical_digest(updater_val)? == UPDATER_PLAN_SHA256,
        "unverified_updater_queries",
    )?;
    serde_json::from_value(updater_val.clone())
        .map_err(|_| ResetError::update("invalid_updater_queries"))
}

fn migration_sql(
    source: &str,
    version: &str,
    name: &str,
    queries: &UpdaterQueries,
) -> Result<String, ResetError> {
    reviewed_transaction(source)?;
    require(
        is_14_digits(version) && is_migration_name(name),
        "invalid_migration_identity",
    )?;
    let queries_val =
        serde_json::to_value(queries).map_err(|_| ResetError::update("invalid_updater_queries"))?;
    require(
        canonical_digest(&queries_val)? == UPDATER_PLAN_SHA256,
        "unverified_updater_queries",
    )?;
    let [prefix, after_version, after_name, suffix] = &queries.record;
    let source_hex = encode_lower(source.as_bytes());
    let record =
        format!("{prefix}{version}{after_version}{name}{after_name}{source_hex}{suffix}\n");
    let execution = migration_execution_source(source);
    let commit_start = match_migration_commit_start(&execution)
        .ok_or_else(|| ResetError::update("migration_transaction_delimiters_require_own_lines"))?;
    let command = format!("{}\n{record}COMMIT;\n", &execution[..commit_start]);
    let begin_end = match_migration_begin_end(&command)
        .ok_or_else(|| ResetError::update("migration_transaction_delimiters_require_own_lines"))?;
    let limits = format!(
        "\nSET LOCAL lock_timeout = {MIGRATION_LOCK_TIMEOUT_MS};\nSET LOCAL statement_timeout = {MIGRATION_STATEMENT_TIMEOUT_MS};\nSET LOCAL transaction_timeout = {MIGRATION_TRANSACTION_TIMEOUT_MS};\n{}\n",
        queries.lock
    );
    Ok(format!(
        "{}{limits}{}",
        &command[..begin_end],
        &command[begin_end..]
    ))
}

fn parse_history(raw: &str) -> Result<BTreeMap<String, String>, ResetError> {
    let mut history = BTreeMap::new();
    if raw.is_empty() {
        return Ok(history);
    }
    for line in raw.split('\n') {
        let row: Value = serde_json::from_str(line)
            .map_err(|_| ResetError::update("invalid_installed_migration_history"))?;
        let obj = row
            .as_object()
            .ok_or_else(|| ResetError::update("invalid_installed_migration_history"))?;
        let version = obj
            .get("version")
            .and_then(Value::as_str)
            .ok_or_else(|| ResetError::update("invalid_installed_migration_history"))?;
        let statements = obj
            .get("statements")
            .and_then(Value::as_array)
            .ok_or_else(|| ResetError::update("invalid_installed_migration_history"))?;
        if !is_14_digits(version)
            || history.contains_key(version)
            || history.len() >= 4096
            || statements.len() != 1
        {
            return Err(ResetError::update("invalid_installed_migration_history"));
        }
        let sql = statements[0]
            .as_str()
            .ok_or_else(|| ResetError::update("invalid_installed_migration_history"))?;
        history.insert(version.to_owned(), sql.to_owned());
    }
    Ok(history)
}

async fn installed_migrations(
    updater: &(impl ResetUpdater + ?Sized),
) -> Result<Vec<String>, ResetError> {
    let queries = installed_queries(updater.source())?;
    let raw_history = updater.sql(&queries.history).await?;
    let history = parse_history(&raw_history)?;
    let directory = updater.source().join("supabase/migrations");
    trusted_directory(&directory)?;
    let mut sql_files = Vec::new();
    let entries = fs::read_dir(&directory)
        .map_err(|_| ResetError::update("unsafe_installation_directory"))?;
    for entry in entries {
        let entry = entry.map_err(|_| ResetError::update("invalid_migration_path"))?;
        let file_name = entry
            .file_name()
            .into_string()
            .map_err(|_| ResetError::update("invalid_migration_path"))?;
        if file_name.ends_with(".sql") {
            sql_files.push((file_name, entry.path()));
        }
    }
    sql_files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut found = BTreeMap::new();
    for (filename, path) in sql_files {
        let meta = fs::symlink_metadata(&path)
            .map_err(|_| ResetError::update("invalid_migration_path"))?;
        let parsed = parse_migration_filename(&filename);
        require(
            parsed.is_some() && !meta.file_type().is_symlink() && meta.is_file(),
            "invalid_migration_path",
        )?;
        let (version, name) = parsed.unwrap();
        require(!found.contains_key(version), "duplicate_migration_version")?;
        let raw_bytes =
            fs::read(&path).map_err(|_| ResetError::update("invalid_migration_path"))?;
        let source = String::from_utf8(raw_bytes)
            .map_err(|_| ResetError::update("invalid_migration_path"))?;
        require(
            history.get(version).map(String::as_str) == Some(source.as_str()),
            "installed_migration_source_mismatch",
        )?;
        let wrapped = migration_sql(&source, version, name, &queries)?;
        found.insert(version.to_owned(), wrapped);
    }
    require(
        !found.is_empty() && found.keys().eq(history.keys()),
        "installed_migration_inventory_mismatch",
    )?;
    Ok(found.into_values().collect())
}

fn line_sets_storage_only(text: &str) -> bool {
    text.lines().any(|line| {
        let trimmed = line.trim_start();
        let after_export = if let Some(rest) = trimmed.strip_prefix("export") {
            if rest.starts_with(char::is_whitespace) {
                rest.trim_start()
            } else {
                trimmed
            }
        } else {
            trimmed
        };
        if let Some(after_name) = after_export.strip_prefix(STORAGE_ONLY) {
            after_name
                .chars()
                .next()
                .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
        } else {
            false
        }
    })
}

fn check_private_web_env(path: &Path) -> Result<(), ResetError> {
    let info =
        fs::symlink_metadata(path).map_err(|_| ResetError::update("unsafe_private_environment"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        require(
            info.is_file() && info.uid() == 0 && (info.mode() & 0o022) == 0,
            "unsafe_private_environment",
        )?;
    }
    #[cfg(not(unix))]
    {
        require(info.is_file(), "unsafe_private_environment")?;
    }
    Ok(())
}

fn require_legacy_reset(
    updater: &(impl ResetUpdater + ?Sized),
    env: &EnvMap,
) -> Result<(), ResetError> {
    // Recreating this backend replays the legacy schema, including its
    // schedules. Reject strict or conflicting settings before moving data.
    let reason = "storage_only_reset_unavailable";
    let env_flag = env.get(STORAGE_ONLY).map_or("0", String::as_str);
    let proc_flag = std::env::var(STORAGE_ONLY).unwrap_or_else(|_| "0".to_owned());
    require(env_flag == "0" && proc_flag == "0", reason)?;
    let web = updater.private_dir().join("web.env");
    if fs::symlink_metadata(&web).is_ok() {
        check_private_web_env(&web)?;
        let content = fs::read_to_string(&web)
            .map_err(|_| ResetError::update("unsafe_private_environment"))?;
        if line_sets_storage_only(&content) {
            let web_env = read_environment(&web, &[STORAGE_ONLY])?;
            require(
                web_env.get(STORAGE_ONLY).map(String::as_str) == Some("0"),
                reason,
            )?;
        }
    }
    Ok(())
}

fn check_private_selfhost_env(path: &Path) -> Result<(), ResetError> {
    let info =
        fs::symlink_metadata(path).map_err(|_| ResetError::update("unsafe_private_environment"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        require(
            info.is_file() && info.uid() == 0 && info.nlink() == 1 && (info.mode() & 0o077) == 0,
            "unsafe_private_environment",
        )?;
    }
    #[cfg(not(unix))]
    {
        require(info.is_file(), "unsafe_private_environment")?;
    }
    Ok(())
}

fn instance_environment(updater: &(impl ResetUpdater + ?Sized)) -> Result<EnvMap, ResetError> {
    require(is_root_user(), "host_root_required")?;
    let root = Path::new(ROOT);
    for sub in ["", "source", "private", "data", "www"] {
        let path = if sub.is_empty() {
            root.to_path_buf()
        } else {
            root.join(sub)
        };
        trusted_directory(&path)?;
    }
    require(
        fs::symlink_metadata(updater.maintenance_flag()).is_err()
            && !updater.manual_recovery_required(),
        "existing_maintenance_or_recovery",
    )?;
    let env_path = updater.private_dir().join("selfhost.env");
    check_private_selfhost_env(&env_path)?;
    let env = read_environment(&env_path, &[STORAGE_ONLY])?;
    require_legacy_reset(updater, &env)?;
    let data = root.join("data");
    require(
        env.get("PORTAL_APP_ORIGIN").map(String::as_str) == Some(ORIGIN)
            && env.get("SUPABASE_PUBLIC_URL").map(String::as_str)
                == Some("https://cms.luminovia.org/backend")
            && env.get("PORTAL_DATA_DIR").map(String::as_str) == data.to_str(),
        "unexpected_portal_instance",
    )?;
    Ok(env)
}

fn open_private_file_owned(path: &Path) -> Result<File, ResetError> {
    let file =
        open_nofollow_readonly(path).map_err(|_| ResetError::update("unsafe_backup_file"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let info = file
            .metadata()
            .map_err(|_| ResetError::update("unsafe_backup_file"))?;
        let euid = rustix::process::geteuid().as_raw();
        require(
            info.is_file() && info.uid() == euid && (info.mode() & 0o077) == 0,
            "unsafe_backup_file",
        )?;
    }
    Ok(file)
}

fn is_backup_candidate_name(name: &str) -> bool {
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
        .is_some_and(|digits| digits.len() == 3 && digits.bytes().all(|b| b.is_ascii_digit()))
}

fn read_backup_manifest(path: &Path) -> Result<Value, ResetError> {
    let meta = fs::symlink_metadata(path).map_err(|_| ResetError::update("unsafe_backup_set"))?;
    require(
        !meta.file_type().is_symlink() && meta.is_dir(),
        "unsafe_backup_set",
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let euid = rustix::process::geteuid().as_raw();
        require(
            meta.uid() == euid && (meta.mode() & 0o077) == 0,
            "unsafe_backup_set",
        )?;
    }
    let manifest_file = open_private_file_owned(&path.join("manifest.json"))?;
    let mut bytes = Vec::new();
    manifest_file
        .take(MAX_BACKUP_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ResetError::update("invalid_backup_manifest"))?;
    require(
        bytes.len() as u64 <= MAX_BACKUP_MANIFEST_BYTES,
        "backup_manifest_too_large",
    )?;
    let manifest: Value = serde_json::from_slice(&bytes)
        .map_err(|_| ResetError::update("invalid_backup_manifest"))?;
    require(
        manifest.get("format").and_then(Value::as_str) == Some(COMPLETE_BACKUP_FORMAT)
            && manifest.get("status").and_then(Value::as_str) == Some("complete"),
        "incomplete_backup_set",
    )?;
    let parts = manifest
        .get("parts")
        .and_then(Value::as_object)
        .ok_or_else(|| ResetError::update("missing_backup_parts"))?;
    for required in ["catalog.json.age", "globals.sql.age", "files.tar.gz.age"] {
        require(parts.contains_key(required), "missing_backup_parts")?;
    }
    let mut database_parts: Vec<&str> = parts
        .keys()
        .map(String::as_str)
        .filter(|name| name.starts_with("database-"))
        .collect();
    database_parts.sort_unstable();
    let expected_dbs: Vec<String> = (0..database_parts.len())
        .map(|i| format!("database-{i:03}.dump.age"))
        .collect();
    let db_count = manifest.get("databaseCount").and_then(Value::as_u64);
    require(
        database_parts.len() >= 2
            && database_parts
                .iter()
                .zip(expected_dbs.iter())
                .all(|(a, b)| *a == b.as_str())
            && db_count == Some(database_parts.len() as u64),
        "missing_database_archives",
    )?;
    for (name, item) in parts {
        require(is_valid_backup_part_name(name), "unsafe_backup_part_name")?;
        let obj = item
            .as_object()
            .ok_or_else(|| ResetError::update("invalid_backup_part_metadata"))?;
        let size = obj.get("bytes").and_then(Value::as_u64);
        let sha = obj.get("sha256").and_then(Value::as_str);
        require(
            size.is_some_and(|n| n >= 22) && sha.is_some_and(is_sha64),
            "invalid_backup_part_metadata",
        )?;
    }
    Ok(manifest)
}

fn verify_complete_backup(path: &Path) -> Result<Value, ResetError> {
    let manifest = read_backup_manifest(path)?;
    let parts = manifest
        .get("parts")
        .and_then(Value::as_object)
        .ok_or_else(|| ResetError::update("missing_backup_parts"))?;
    for (name, item) in parts {
        let expected_len = item
            .get("bytes")
            .and_then(Value::as_u64)
            .ok_or_else(|| ResetError::update("invalid_backup_part_metadata"))?;
        let expected_sha = item
            .get("sha256")
            .and_then(Value::as_str)
            .ok_or_else(|| ResetError::update("invalid_backup_part_metadata"))?;
        let mut file = open_private_file_owned(&path.join(name))?;
        let meta = file
            .metadata()
            .map_err(|_| ResetError::update("ciphertext_checksum_mismatch"))?;
        require(meta.len() == expected_len, "ciphertext_checksum_mismatch")?;
        let mut header = [0u8; 22];
        file.read_exact(&mut header)
            .map_err(|_| ResetError::update("invalid_ciphertext_header"))?;
        require(
            &header == b"age-encryption.org/v1\n",
            "invalid_ciphertext_header",
        )?;
        let mut hasher = Sha256::new();
        hasher.update(header);
        let mut buf = vec![0u8; 1024 * 1024];
        loop {
            let n = file
                .read(&mut buf)
                .map_err(|_| ResetError::update("ciphertext_checksum_mismatch"))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        let actual_sha = format!("{:x}", hasher.finalize());
        require(actual_sha == expected_sha, "ciphertext_checksum_mismatch")?;
    }
    Ok(manifest)
}

fn complete_backup_is_fresh(destination: &Path) -> bool {
    let Ok(entries) = fs::read_dir(destination) else {
        return false;
    };
    let mut candidates: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(is_backup_candidate_name)
        })
        .map(|entry| entry.path())
        .collect();
    candidates.sort();
    let now = Timestamp::now();
    let recent = |manifest: &Value| -> bool {
        let Some(completed_at) = manifest.get("completedAt").and_then(Value::as_str) else {
            return false;
        };
        let Ok(stamp) = completed_at.parse::<Timestamp>() else {
            return false;
        };
        let elapsed = stamp.duration_until(now);
        elapsed >= SignedDuration::ZERO
            && elapsed <= SignedDuration::from_secs(COMPLETE_BACKUP_MAX_AGE_SECS)
    };
    for path in candidates.into_iter().rev() {
        let Ok(manifest) = read_backup_manifest(&path) else {
            continue;
        };
        if !recent(&manifest) {
            continue;
        }
        if let Ok(verified) = verify_complete_backup(&path)
            && recent(&verified)
        {
            return true;
        }
    }
    false
}

fn require_fresh_complete_backup(source: &Path) -> Result<(), ResetError> {
    let helper = source.join("deploy/hostinger/backups/complete_backup.py");
    let meta = fs::symlink_metadata(&helper)
        .map_err(|_| ResetError::update("missing_verified_complete_backup_helper"))?;
    require(
        meta.is_file() && !meta.file_type().is_symlink(),
        "missing_verified_complete_backup_helper",
    )?;
    require(
        complete_backup_is_fresh(Path::new(COMPLETE_BACKUP_DEST)),
        "reviewed_migration_requires_fresh_complete_backup",
    )
}

async fn preflight(
    updater: &(impl ResetUpdater + ?Sized),
) -> Result<(EnvMap, PathBuf, String, Vec<String>), ResetError> {
    let env = instance_environment(updater)?;
    let data = PathBuf::from(ROOT).join("data");
    let active = updater.current_commit().unwrap_or("").to_owned();
    let current_link = fs::read_link(updater.www_dir().join("current"))
        .map_err(|_| ResetError::update("active_release_mismatch"))?;
    require(
        is_sha40(&active) && current_link == Path::new("releases").join(&active),
        "active_release_mismatch",
    )?;
    check_mounts(&data, &updater.mountinfo()?)?;
    for (name, service, destination) in MOUNTS {
        let container = format!("luminovia-supabase-{service}-1");
        let raw = updater
            .command(
                &[
                    "docker",
                    "inspect",
                    "--format",
                    "{{json .Mounts}}",
                    &container,
                ],
                None,
                300,
            )
            .await?;
        let mounts: Vec<Value> = serde_json::from_slice(&raw)
            .map_err(|_| ResetError::update("docker_data_mount_mismatch"))?;
        let matches: Vec<&Value> = mounts
            .iter()
            .filter(|item| item.get("Destination").and_then(Value::as_str) == Some(destination))
            .collect();
        let expected_source = data.join(name);
        require(
            matches.len() == 1
                && matches[0].get("Type").and_then(Value::as_str) == Some("bind")
                && matches[0].get("Source").and_then(Value::as_str) == expected_source.to_str(),
            "docker_data_mount_mismatch",
        )?;
    }
    let probe = r#"{{range .Config.Env}}{{if eq (index (split . "=") 0) "PORTAL_RUST_STORAGE_ONLY"}}{{println .}}{{end}}{{end}}"#;
    for service in ["db", "functions"] {
        let container = format!("luminovia-supabase-{service}-1");
        let raw = updater
            .command(
                &[
                    "docker",
                    "inspect",
                    "--type=container",
                    "--format",
                    probe,
                    &container,
                ],
                None,
                300,
            )
            .await?;
        let text = String::from_utf8(raw)
            .map_err(|_| ResetError::update("storage_only_reset_unavailable"))?;
        let flags: Vec<&str> = text.trim().lines().collect();
        require(
            flags.is_empty() || flags == ["PORTAL_RUST_STORAGE_ONLY=0"],
            "storage_only_reset_unavailable",
        )?;
    }
    reset_plan(updater.source())?;
    require_fresh_complete_backup(updater.source())?;
    let migrations = installed_migrations(updater).await?;
    Ok((env, data, active, migrations))
}

async fn default_start_backend(updater: &(impl ResetUpdater + ?Sized)) -> Result<(), ResetError> {
    updater
        .compose(
            ComposeKind::Backend,
            &["up", "-d", "--wait", "--force-recreate"],
        )
        .await?;
    let plan = reset_plan(updater.source())?;
    updater.sql(&plan.reload).await?;
    Ok(())
}

async fn default_recreate(
    updater: &(impl ResetUpdater + ?Sized),
    env: &EnvMap,
    migrations: &[String],
    email: &str,
    password: &str,
) -> Result<(), ResetError> {
    // Start the full backend so Auth, Storage and Realtime apply their own migrations.
    let plan = reset_plan(updater.source())?;
    updater.start_backend().await?;
    updater.sql(&plan.bootstrap).await?;
    for migration in migrations {
        updater.sql(migration).await?;
    }
    require(
        updater.sql(&plan.quota).await? == "t",
        "reset_quota_missing",
    )?;
    updater.sql(&plan.reload).await?;
    let gateway = updater.private_gateway().await?;
    let service_key = env
        .get("SERVICE_ROLE_KEY")
        .map(String::as_str)
        .ok_or_else(|| ResetError::update("invalid_private_environment"))?;
    let create_body = json!({
        "email": email,
        "password": password,
        "email_confirm": true,
        "user_metadata": {"display_name": "Portal Administrator"},
    });
    let administrator = updater
        .auth_request(
            &gateway,
            service_key,
            "/admin/users",
            Some(&create_body),
            Some(service_key),
        )
        .await?;
    let user = administrator
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| ResetError::update("invalid_reset_identity"))
        .and_then(Uuid::parse)?;
    let [prefix, suffix] = &plan.admin;
    updater.sql(&format!("{prefix}{user}{suffix}")).await?;
    let inventory_raw = updater.sql(&plan.inventory).await?;
    require(
        clean_inventory(&inventory_raw, &user),
        "reset_database_not_clean",
    )?;
    let pub_key = env
        .get("SUPABASE_PUBLISHABLE_KEY")
        .map(String::as_str)
        .ok_or_else(|| ResetError::update("invalid_private_environment"))?;
    let login_body = json!({"email": email, "password": password});
    let login = updater
        .auth_request(
            &gateway,
            pub_key,
            "/token?grant_type=password",
            Some(&login_body),
            None,
        )
        .await?;
    let login_user = login
        .get("user")
        .and_then(|u| u.get("id"))
        .and_then(Value::as_str)
        .ok_or_else(|| ResetError::update("new_administrator_login_failed"))
        .and_then(Uuid::parse)?;
    require(login_user == user, "new_administrator_login_failed")
}

fn write_journal(
    journal: &Path,
    base: &Map<String, Value>,
    status: &str,
) -> Result<(), ResetError> {
    let mut doc = base.clone();
    doc.insert("status".to_owned(), Value::String(status.to_owned()));
    atomic_json(journal, &Value::Object(doc))
}

fn write_exclusive_flag(path: &Path, content: &str) -> Result<(), ResetError> {
    let mut file = open_private_new(path, 0o600)
        .map_err(|_| ResetError::update("existing_maintenance_or_recovery"))?;
    file.write_all(content.as_bytes())
        .map_err(|_| ResetError::update("existing_maintenance_or_recovery"))?;
    file.flush()
        .map_err(|_| ResetError::update("existing_maintenance_or_recovery"))
}

async fn reset(
    updater: &(impl ResetUpdater + ?Sized),
    env: &EnvMap,
    data: &Path,
    migrations: &[String],
    actor: (Uuid, Uuid),
    email: &str,
    password: &str,
) -> Result<(), ResetError> {
    require_legacy_reset(updater, env)?;
    let journal = updater.private_dir().join("reset-state.json");
    if fs::symlink_metadata(&journal).is_ok() {
        let raw = fs::read_to_string(&journal)
            .map_err(|_| ResetError::update("unresolved_previous_reset"))?;
        let prev: Value = serde_json::from_str(&raw)
            .map_err(|_| ResetError::update("unresolved_previous_reset"))?;
        let status = prev.get("status").and_then(Value::as_str);
        require(
            matches!(status, Some("complete" | "rolled_back")),
            "unresolved_previous_reset",
        )?;
    }
    assert_current_admin(updater, &actor.0, &actor.1, true).await?;
    let parent = data
        .parent()
        .ok_or_else(|| ResetError::update("unsafe_data_path"))?;
    let quarantine_name = format!(".reset-data-{}", random_hex_12());
    let quarantine = parent.join(&quarantine_name);
    create_dir_mode(&quarantine, 0o700).map_err(|_| ResetError::update("unsafe_data_path"))?;
    let mut moved: Vec<&'static str> = Vec::new();
    let mut result = Map::new();
    result.insert("instance".to_owned(), Value::String(ORIGIN.to_owned()));
    result.insert(
        "release".to_owned(),
        Value::String(updater.current_commit().unwrap_or("").to_owned()),
    );
    result.insert("actor".to_owned(), Value::String(actor.0.to_string()));
    result.insert("startedAt".to_owned(), Value::String(now_iso()));
    result.insert("quarantine".to_owned(), Value::String(quarantine_name));
    write_journal(&journal, &result, "starting")?;
    write_exclusive_flag(
        updater.maintenance_flag(),
        "Portal data reset in progress.\n",
    )?;

    let attempt = async {
        updater.compose(ComposeKind::Backend, &["stop"]).await?;
        check_mounts(data, &updater.mountinfo()?)?;
        for (name, _, _) in MOUNTS {
            fs::rename(data.join(name), quarantine.join(name))
                .map_err(|_| ResetError::update("unsafe_data_path"))?;
            moved.push(name);
            create_dir_mode(&data.join(name), 0o755)
                .map_err(|_| ResetError::update("unsafe_data_path"))?;
        }
        updater.recreate(env, migrations, email, password).await?;
        updater.health(env, true).await?;
        Ok::<(), ResetError>(())
    }
    .await;

    if let Err(err) = attempt {
        let rollback = async {
            updater.compose(ComposeKind::Backend, &["stop"]).await?;
            for name in moved.iter().rev() {
                let replacement = data.join(name);
                if let Ok(meta) = fs::symlink_metadata(&replacement) {
                    require(!meta.file_type().is_symlink(), "unsafe_new_data_path")?;
                    fs::remove_dir_all(&replacement)
                        .map_err(|_| ResetError::update("reset_rollback_requires_operator"))?;
                }
                fs::rename(quarantine.join(name), &replacement)
                    .map_err(|_| ResetError::update("reset_rollback_requires_operator"))?;
            }
            fs::remove_dir(&quarantine)
                .map_err(|_| ResetError::update("reset_rollback_requires_operator"))?;
            updater.start_backend().await?;
            updater.health(env, true).await?;
            write_journal(&journal, &result, "rolled_back")?;
            fs::remove_file(updater.maintenance_flag())
                .map_err(|_| ResetError::update("reset_rollback_requires_operator"))?;
            Ok::<(), ResetError>(())
        }
        .await;
        if rollback.is_err() {
            let mut codes = vec!["reset_rollback_requires_operator".to_owned()];
            if let Err(journal_err) = write_journal(&journal, &result, "manual_recovery_required") {
                eprintln!("failed to record manual recovery journal: {journal_err}");
                codes.push(journal_err.code().to_owned());
            }
            return Err(ResetError::update(codes.join("; ")));
        }
        return Err(err);
    }

    // After successful private verification, never roll back partially erased data.
    write_journal(&journal, &result, "removing_previous_data")?;
    fs::remove_dir_all(&quarantine)
        .map_err(|_| ResetError::update("reset_aborted_inspect_private_reset_state"))?;
    fs::remove_file(updater.maintenance_flag())
        .map_err(|_| ResetError::update("reset_aborted_inspect_private_reset_state"))?;
    if let Err(err) = updater.health(env, false).await {
        let mut extra = Vec::new();
        if let Err(flag_err) = write_exclusive_flag(
            updater.maintenance_flag(),
            "Portal reset needs a health check.\n",
        ) {
            eprintln!("failed to write maintenance flag: {flag_err}");
            extra.push(flag_err.code().to_owned());
        }
        if let Err(journal_err) = write_journal(&journal, &result, "manual_recovery_required") {
            eprintln!("failed to record manual recovery journal: {journal_err}");
            extra.push(journal_err.code().to_owned());
        }
        if extra.is_empty() {
            return Err(err);
        }
        return Err(ResetError::update(format!(
            "{}; {}",
            err.code(),
            extra.join("; ")
        )));
    }
    result.insert("finishedAt".to_owned(), Value::String(now_iso()));
    write_journal(&journal, &result, "complete")?;
    Ok(())
}

trait WebResetFlow {
    fn lock(&self) -> Result<HostLock, ResetError>;
    fn instance_environment(&self) -> Result<EnvMap, ResetError>;
    fn private_gateway(&self) -> impl Future<Output = Result<String, ResetError>> + '_;
    fn verified_identity<'a>(
        &'a self,
        gateway: &'a str,
        key: &'a str,
        token: &'a str,
    ) -> impl Future<Output = Result<(Uuid, Uuid, Option<String>), ResetError>> + 'a;
    fn assert_current_admin<'a>(
        &'a self,
        user: &'a Uuid,
        session: &'a Uuid,
        fresh: bool,
    ) -> impl Future<Output = Result<(), ResetError>> + 'a;
    fn preflight(
        &self,
    ) -> impl Future<Output = Result<(EnvMap, PathBuf, String, Vec<String>), ResetError>> + '_;
    fn authenticate<'a>(
        &'a self,
        env: &'a EnvMap,
        email: &'a str,
        password: &'a str,
    ) -> impl Future<Output = Result<(Uuid, Uuid), ResetError>> + 'a;
    fn reset<'a>(
        &'a self,
        env: &'a EnvMap,
        data: &'a Path,
        migrations: &'a [String],
        actor: (Uuid, Uuid),
        email: &'a str,
        password: &'a str,
    ) -> impl Future<Output = Result<(), ResetError>> + 'a;
}

async fn apply_web_reset_with(
    flow: &(impl WebResetFlow + ?Sized),
    token: &str,
    current_password: &str,
    new_password: &str,
) -> Result<(), ResetError> {
    let env = flow.instance_environment()?;
    let (user, session, email) = async {
        let gateway = flow.private_gateway().await?;
        let key = env
            .get("SUPABASE_PUBLISHABLE_KEY")
            .map(String::as_str)
            .ok_or_else(|| ResetError::update("invalid_private_environment"))?;
        let (user, session, email) = flow.verified_identity(&gateway, key, token).await?;
        flow.assert_current_admin(&user, &session, false).await?;
        let email = email
            .filter(|value| !value.is_empty())
            .ok_or_else(|| ResetError::update("missing_administrator_email"))?;
        Ok::<(Uuid, Uuid, String), ResetError>((user, session, email))
    }
    .await
    .map_err(|_| ResetError::Permission("reset_authorization_failed"))?;

    let _lock = flow.lock()?;
    let (env, data, _, migrations) = flow.preflight().await?;
    let actor = async {
        flow.assert_current_admin(&user, &session, false).await?;
        let actor = flow.authenticate(&env, &email, current_password).await?;
        require(actor.0 == user, "password_session_identity_mismatch")?;
        Ok::<(Uuid, Uuid), ResetError>(actor)
    }
    .await
    .map_err(|_| ResetError::Permission("reset_authorization_failed"))?;
    require(
        flow.instance_environment()? == env,
        "reset_environment_changed",
    )?;
    flow.reset(&env, &data, &migrations, actor, &email, new_password)
        .await
}

struct HostFlow<'a>(&'a HostUpdater);

impl WebResetFlow for HostFlow<'_> {
    fn lock(&self) -> Result<HostLock, ResetError> {
        reviewed_host_lock()
    }
    fn instance_environment(&self) -> Result<EnvMap, ResetError> {
        instance_environment(self.0)
    }
    async fn private_gateway(&self) -> Result<String, ResetError> {
        self.0.private_gateway().await
    }
    async fn verified_identity(
        &self,
        gateway: &str,
        key: &str,
        token: &str,
    ) -> Result<(Uuid, Uuid, Option<String>), ResetError> {
        verified_identity(self.0, gateway, key, token).await
    }
    async fn assert_current_admin(
        &self,
        user: &Uuid,
        session: &Uuid,
        fresh: bool,
    ) -> Result<(), ResetError> {
        assert_current_admin(self.0, user, session, fresh).await
    }
    async fn preflight(&self) -> Result<(EnvMap, PathBuf, String, Vec<String>), ResetError> {
        preflight(self.0).await
    }
    async fn authenticate(
        &self,
        env: &EnvMap,
        email: &str,
        password: &str,
    ) -> Result<(Uuid, Uuid), ResetError> {
        authenticate(self.0, env, email, password).await
    }
    async fn reset(
        &self,
        env: &EnvMap,
        data: &Path,
        migrations: &[String],
        actor: (Uuid, Uuid),
        email: &str,
        password: &str,
    ) -> Result<(), ResetError> {
        reset(self.0, env, data, migrations, actor, email, password).await
    }
}

trait WebResetHandler {
    fn apply<'a>(
        &'a self,
        token: &'a str,
        current_password: &'a str,
        new_password: &'a str,
    ) -> impl Future<Output = Result<(), ResetError>> + 'a;
}

struct LiveWebResetHandler;

impl WebResetHandler for LiveWebResetHandler {
    async fn apply(
        &self,
        token: &str,
        current_password: &str,
        new_password: &str,
    ) -> Result<(), ResetError> {
        let updater = HostUpdater::new(PathBuf::from(ROOT));
        let flow = HostFlow(&updater);
        apply_web_reset_with(&flow, token, current_password, new_password).await
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WebResetBody {
    confirmation: String,
    password: String,
    #[serde(rename = "newPassword")]
    new_password: String,
}

fn is_bearer_jwt_header(value: &str) -> Option<&str> {
    let token = value.strip_prefix("Bearer ")?;
    if token.len() > 8192 {
        return None;
    }
    let mut parts = token.split('.');
    let (Some(h), Some(p), Some(s), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let valid_seg = |seg: &str| {
        !seg.is_empty()
            && seg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    };
    if valid_seg(h) && valid_seg(p) && valid_seg(s) {
        Some(token)
    } else {
        None
    }
}

fn parse_content_length(value: &str) -> Option<usize> {
    if !(1..=5).contains(&value.len()) || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let len: usize = value.parse().ok()?;
    if (1..=MAX_REQUEST).contains(&len) {
        Some(len)
    } else {
        None
    }
}

struct ParsedHttpHead {
    method: String,
    path: String,
    headers: BTreeMap<String, Vec<String>>,
}

impl ParsedHttpHead {
    fn get_all(&self, name: &str) -> &[String] {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    fn expected_target(&self) -> bool {
        self.path == WEB_PATH && self.get_all("host") == [HOST_HEADER]
    }
}

async fn read_http_head<S: AsyncRead + Unpin>(
    reader: &mut BufReader<S>,
) -> io::Result<Option<ParsedHttpHead>> {
    let mut request_line = Vec::new();
    let n = (&mut *reader)
        .take(MAX_HTTP_HEAD as u64)
        .read_until(b'\n', &mut request_line)
        .await?;
    if n == 0 {
        return Ok(None);
    }
    if !request_line.ends_with(b"\n") {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "oversized head"));
    }
    let line = std::str::from_utf8(&request_line)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid utf8"))?
        .trim_end_matches(['\r', '\n']);
    let mut parts = line.split_whitespace();
    let (Some(method), Some(path), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid request line",
        ));
    };
    if !version.starts_with("HTTP/1.") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unsupported http version",
        ));
    }
    let mut total = n;
    let mut headers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let remaining = MAX_HTTP_HEAD.saturating_sub(total);
        if remaining == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "oversized head"));
        }
        let read = (&mut *reader)
            .take(remaining as u64)
            .read_until(b'\n', &mut buf)
            .await?;
        if read == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated headers",
            ));
        }
        total += read;
        let header_line = std::str::from_utf8(&buf)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid utf8"))?
            .trim_end_matches(['\r', '\n']);
        if header_line.is_empty() {
            break;
        }
        let (name, val) = header_line
            .split_once(':')
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid header"))?;
        headers
            .entry(name.trim().to_ascii_lowercase())
            .or_default()
            .push(val.trim().to_owned());
    }
    Ok(Some(ParsedHttpHead {
        method: method.to_owned(),
        path: path.to_owned(),
        headers,
    }))
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        412 => "Precondition Failed",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

async fn write_http_response<S: AsyncWrite + Unpin>(
    writer: &mut S,
    status: u16,
    result: Value,
) -> io::Result<()> {
    let body = serde_json::to_string(&result).map_err(io::Error::other)?;
    let reason = reason_phrase(status);
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    timeout(Duration::from_secs(10), async {
        writer.write_all(head.as_bytes()).await?;
        writer.write_all(body.as_bytes()).await?;
        writer.flush().await
    })
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "write timeout"))?
}

async fn handle_web_connection<S, H>(stream: S, handler: &H) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
    H: WebResetHandler + ?Sized,
{
    let (read_half, mut write_half) = tokio::io::split(stream);
    let mut reader = BufReader::new(read_half);
    let head = match timeout(Duration::from_secs(10), read_http_head(&mut reader)).await {
        Ok(Ok(Some(head))) => head,
        Ok(Ok(None)) => return Ok(()),
        Ok(Err(_)) | Err(_) => return Ok(()),
    };
    if head.method == "GET" {
        if !head.expected_target() {
            return write_http_response(&mut write_half, 404, json!({"status": "unavailable"}))
                .await;
        }
        return write_http_response(&mut write_half, 200, json!({"instance": ORIGIN})).await;
    }
    if head.method != "POST" {
        return write_http_response(&mut write_half, 501, json!({"status": "unsupported"})).await;
    }
    if !head.expected_target() || head.get_all("origin") != [ORIGIN] {
        return write_http_response(&mut write_half, 403, json!({"status": "denied"})).await;
    }
    let auth_headers = head.get_all("authorization");
    let Some(token) = (if auth_headers.len() == 1 {
        is_bearer_jwt_header(&auth_headers[0]).map(str::to_owned)
    } else {
        None
    }) else {
        return write_http_response(&mut write_half, 403, json!({"status": "denied"})).await;
    };
    let lengths = head.get_all("content-length");
    let length = if head.get_all("content-type") == ["application/json"]
        && head.get_all("transfer-encoding").is_empty()
        && lengths.len() == 1
    {
        parse_content_length(&lengths[0])
    } else {
        None
    };
    let Some(length) = length else {
        return write_http_response(&mut write_half, 400, json!({"status": "invalid"})).await;
    };
    let mut raw = vec![0u8; length];
    match timeout(Duration::from_secs(10), reader.read_exact(&mut raw)).await {
        Ok(Ok(_)) => {}
        _ => return write_http_response(&mut write_half, 400, json!({"status": "invalid"})).await,
    }
    let Ok(body) = serde_json::from_slice::<WebResetBody>(&raw) else {
        return write_http_response(&mut write_half, 400, json!({"status": "invalid"})).await;
    };
    let pw_chars = body.password.chars().count();
    let new_pw_chars = body.new_password.chars().count();
    if body.confirmation != WEB_CONFIRMATION
        || !(1..=1024).contains(&pw_chars)
        || !(16..=1024).contains(&new_pw_chars)
        || body.new_password == body.password
    {
        return write_http_response(&mut write_half, 400, json!({"status": "invalid"})).await;
    }

    // A disconnect during the operation does not interrupt the locked reset or rollback.
    match handler
        .apply(&token, &body.password, &body.new_password)
        .await
    {
        Ok(()) => write_http_response(&mut write_half, 200, json!({"status": "complete"})).await,
        Err(ResetError::Permission(_)) => {
            write_http_response(&mut write_half, 403, json!({"status": "denied"})).await
        }
        Err(ResetError::Update(code))
            if code == "reviewed_migration_requires_fresh_complete_backup" =>
        {
            write_http_response(&mut write_half, 412, json!({"status": "backup_required"})).await
        }
        Err(_) => {
            eprintln!("Hosted reset failed. Inspect the private reset state and backup status.");
            write_http_response(&mut write_half, 503, json!({"status": "unconfirmed"})).await
        }
    }
}

#[cfg(unix)]
async fn serve_web_request() -> Result<(), ResetError> {
    use std::os::fd::AsFd;
    require(is_root_user(), "host_root_required")?;
    let owned = std::io::stdin()
        .as_fd()
        .try_clone_to_owned()
        .map_err(|_| ResetError::update("private_reset_socket_required"))?;
    let std_stream = std::os::unix::net::UnixStream::from(owned);
    std_stream
        .local_addr()
        .map_err(|_| ResetError::update("private_reset_socket_required"))?;
    std_stream
        .set_nonblocking(true)
        .map_err(|_| ResetError::update("private_reset_socket_required"))?;
    let stream = tokio::net::UnixStream::from_std(std_stream)
        .map_err(|_| ResetError::update("private_reset_socket_required"))?;
    let _ = handle_web_connection(stream, &LiveWebResetHandler).await;
    Ok(())
}

#[cfg(not(unix))]
async fn serve_web_request() -> Result<(), ResetError> {
    Err(ResetError::update("host_root_required"))
}

struct HostLock {
    #[cfg(unix)]
    _file: Option<File>,
}

#[cfg(unix)]
fn reviewed_host_lock() -> Result<HostLock, ResetError> {
    use rustix::fs::{FlockOperation, flock};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

    let lock_path = Path::new(MAINTENANCE_LOCK);
    let parent = lock_path
        .parent()
        .ok_or_else(|| ResetError::update("unsafe_maintenance_lock_directory"))?;
    let parent_meta = fs::symlink_metadata(parent)
        .map_err(|_| ResetError::update("unsafe_maintenance_lock_directory"))?;
    require(
        !parent_meta.file_type().is_symlink() && parent_meta.is_dir(),
        "unsafe_maintenance_lock_directory",
    )?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(lock_path)
        .map_err(|_| ResetError::update("unsafe_maintenance_lock"))?;
    let info = file
        .metadata()
        .map_err(|_| ResetError::update("unsafe_maintenance_lock"))?;
    require(
        info.is_file() && info.uid() == 0 && (info.mode() & 0o022) == 0 && info.nlink() == 1,
        "unsafe_maintenance_lock",
    )?;
    let mut inherited = false;
    if let Ok(entries) = fs::read_dir("/proc/self/fd") {
        use std::os::fd::AsRawFd;
        let own_fd = file.as_raw_fd();
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Ok(other) = name.parse::<i32>() else {
                continue;
            };
            if other == own_fd {
                continue;
            }
            let Ok(candidate) = fs::metadata(format!("/proc/self/fd/{other}")) else {
                continue;
            };
            if (candidate.dev(), candidate.ino()) != (info.dev(), info.ino()) {
                continue;
            }
            let Ok(held) = fs::read_to_string(format!("/proc/self/fdinfo/{other}")) else {
                continue;
            };
            if !held
                .lines()
                .any(|l| l.starts_with("lock:") && l.contains("FLOCK") && l.contains("WRITE"))
            {
                continue;
            }
            match other {
                0 => flock(io::stdin(), FlockOperation::NonBlockingLockExclusive)
                    .map_err(|_| ResetError::update("another_host_maintenance_running"))?,
                1 => flock(io::stdout(), FlockOperation::NonBlockingLockExclusive)
                    .map_err(|_| ResetError::update("another_host_maintenance_running"))?,
                2 => flock(io::stderr(), FlockOperation::NonBlockingLockExclusive)
                    .map_err(|_| ResetError::update("another_host_maintenance_running"))?,
                _ => {}
            }
            inherited = true;
            break;
        }
    }
    if !inherited {
        flock(&file, FlockOperation::NonBlockingLockExclusive)
            .map_err(|_| ResetError::update("another_host_maintenance_running"))?;
    }
    Ok(HostLock { _file: Some(file) })
}

#[cfg(not(unix))]
fn reviewed_host_lock() -> Result<HostLock, ResetError> {
    Err(ResetError::update("host_root_required"))
}

struct HostUpdater {
    source: PathBuf,
    private: PathBuf,
    www: PathBuf,
    maintenance: PathBuf,
    state: Value,
}

impl HostUpdater {
    fn new(root: PathBuf) -> Self {
        let private = root.join("private");
        let control = private.join("updates");
        let source = root.join("source");
        let www = root.join("www");
        let maintenance = www.join("maintenance.enabled");
        let state_file = control.join("state.json");
        let state = fs::read_to_string(&state_file)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .unwrap_or_else(|| json!({}));
        Self {
            source,
            private,
            www,
            maintenance,
            state,
        }
    }

    fn native_compose_tree(&self, tree: &Path) -> Result<bool, ResetError> {
        let path = tree.join("deploy/hostinger/rust/build.json");
        if fs::symlink_metadata(&path).is_err() {
            return Ok(false);
        }
        let meta = fs::symlink_metadata(&path)
            .map_err(|_| ResetError::update("invalid_native_compose_identity"))?;
        require(
            !meta.file_type().is_symlink() && meta.is_file() && meta.len() <= 16384,
            "invalid_native_compose_identity",
        )?;
        let bytes =
            fs::read(&path).map_err(|_| ResetError::update("invalid_native_compose_identity"))?;
        let build: Value = serde_json::from_slice(&bytes)
            .map_err(|_| ResetError::update("invalid_native_compose_identity"))?;
        let obj = build
            .as_object()
            .ok_or_else(|| ResetError::update("invalid_native_compose_identity"))?;
        let schema = obj
            .get("schemaVersion")
            .and_then(Value::as_i64)
            .ok_or_else(|| ResetError::update("invalid_native_compose_identity"))?;
        if matches!(schema, 1..=4) && !obj.contains_key("composeOwner") {
            return Ok(false);
        }
        require(
            schema == 5
                && obj.get("composeOwner").and_then(Value::as_str) == Some("native-compose-v1"),
            "invalid_native_compose_identity",
        )?;
        Ok(true)
    }

    fn mail_relay(&self) -> Vec<&'static str> {
        let path = self.source.join("deploy/hostinger/selfhost/compose.yml");
        if let Ok(meta) = fs::symlink_metadata(&path)
            && meta.is_file()
            && !meta.file_type().is_symlink()
            && let Ok(text) = fs::read_to_string(&path)
            && text.lines().any(|l| {
                l.strip_prefix("  mail-relay:")
                    .is_some_and(|rest| rest.trim().is_empty())
            })
        {
            return vec!["mail-relay"];
        }
        Vec::new()
    }

    fn writers(&self, config: &EnvMap) -> Vec<&'static str> {
        if config.get("PORTAL_RUST_NO_EDGE").map(String::as_str) == Some("1") {
            WRITERS.into_iter().filter(|s| *s != "functions").collect()
        } else {
            WRITERS.to_vec()
        }
    }
}

fn removal_accounts_enabled(env: &EnvMap) -> Result<bool, ResetError> {
    let flag = env
        .get("PORTAL_RUST_REMOVAL_ACCOUNT")
        .map_or("0", String::as_str);
    let proc_flag =
        std::env::var("PORTAL_RUST_REMOVAL_ACCOUNT").unwrap_or_else(|_| flag.to_owned());
    require(
        matches!(flag, "0" | "1") && proc_flag == flag,
        "native_account_removal_review_required",
    )?;
    if flag == "0" {
        require(
            fs::symlink_metadata("/run/luminovia-removal-auth/auth.sock").is_err(),
            "native_account_removal_review_required",
        )?;
        return Ok(false);
    }
    require(
        env.get("PORTAL_RUST_REMOVAL_WORKER").map(String::as_str) == Some("1")
            && env.get("PORTAL_RUST_RUNTIME").map(String::as_str) == Some("1"),
        "native_account_removal_review_required",
    )?;
    Ok(true)
}

#[cfg(unix)]
fn check_mail_relay_env(env: &EnvMap) -> Result<bool, ResetError> {
    use std::os::unix::fs::MetadataExt;
    let enabled = env
        .get("PORTAL_RUST_MAIL_WORKER")
        .map_or("0", String::as_str);
    if enabled == "0" {
        return Ok(false);
    }
    require(
        enabled == "1" && env.get("PORTAL_RUST_RUNTIME").map(String::as_str) == Some("1"),
        "invalid_native_mail_flag",
    )?;
    let key = Path::new("/etc/luminovia/mail-relay/ipc.key");
    let mut cur = key.parent();
    while let Some(dir) = cur {
        let info = fs::symlink_metadata(dir)
            .map_err(|_| ResetError::update("native_relay_provisioning_required"))?;
        require(
            info.is_dir()
                && info.uid() == 0
                && (info.mode() & 0o022) == 0
                && (Some(dir) != key.parent() || (info.mode() & 0o777) == 0o700),
            "unsafe_native_relay_directory",
        )?;
        cur = dir.parent();
    }
    let info = fs::symlink_metadata(key)
        .map_err(|_| ResetError::update("native_relay_provisioning_required"))?;
    let mail_gid = env
        .get("PORTAL_RUST_MAIL_GID")
        .and_then(|g| g.parse::<u32>().ok())
        .filter(|g| *g != 0)
        .ok_or_else(|| ResetError::update("unsafe_native_relay_configuration"))?;
    let proc_gid = std::env::var("PORTAL_RUST_MAIL_GID").unwrap_or_else(|_| mail_gid.to_string());
    require(
        proc_gid == mail_gid.to_string()
            && info.is_file()
            && info.uid() == 10001
            && info.nlink() == 1
            && (info.mode() & 0o777) == 0o600
            && matches!(info.len(), 64 | 65),
        "unsafe_native_relay_configuration",
    )?;
    Ok(true)
}

#[cfg(not(unix))]
fn check_mail_relay_env(env: &EnvMap) -> Result<bool, ResetError> {
    let enabled = env
        .get("PORTAL_RUST_MAIL_WORKER")
        .map_or("0", String::as_str);
    if enabled == "0" {
        return Ok(false);
    }
    Err(ResetError::update("native_relay_provisioning_required"))
}

fn database_socket_enabled(env: &EnvMap) -> Result<bool, ResetError> {
    let val = env.get("PORTAL_RUST_DB_SOCKET").map_or("0", String::as_str);
    require(
        matches!(val, "0" | "1")
            && (val == "0" || env.get("PORTAL_RUST_RUNTIME").map(String::as_str) == Some("1")),
        "invalid_native_database_socket_flag",
    )?;
    Ok(val == "1")
}

impl ResetUpdater for HostUpdater {
    fn source(&self) -> &Path {
        &self.source
    }
    fn private_dir(&self) -> &Path {
        &self.private
    }
    fn www_dir(&self) -> &Path {
        &self.www
    }
    fn maintenance_flag(&self) -> &Path {
        &self.maintenance
    }
    fn current_commit(&self) -> Option<&str> {
        self.state.get("currentCommit").and_then(Value::as_str)
    }
    fn manual_recovery_required(&self) -> bool {
        self.state
            .get("manualRecoveryRequired")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    fn mountinfo(&self) -> Result<String, ResetError> {
        #[cfg(unix)]
        {
            fs::read_to_string("/proc/self/mountinfo")
                .map_err(|_| ResetError::update("separate_data_mount"))
        }
        #[cfg(not(unix))]
        {
            Err(ResetError::update("host_root_required"))
        }
    }

    async fn command(
        &self,
        args: &[&str],
        input: Option<&[u8]>,
        timeout_secs: u64,
    ) -> Result<Vec<u8>, ResetError> {
        let program = args
            .first()
            .copied()
            .ok_or_else(|| ResetError::update("subprocess_command_failed"))?;
        let prog_name = Path::new(program)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("command");
        let fail = || ResetError::update(format!("subprocess_{prog_name}_failed"));
        let mut cmd = Command::new(program);
        cmd.args(&args[1..])
            .kill_on_drop(true)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|_| fail())?;
        if let Some(data) = input
            && let Some(mut stdin) = child.stdin.take()
        {
            stdin.write_all(data).await.map_err(|_| fail())?;
        }
        let output = timeout(Duration::from_secs(timeout_secs), child.wait_with_output())
            .await
            .map_err(|_| fail())?
            .map_err(|_| fail())?;
        if !output.status.success() {
            return Err(fail());
        }
        Ok(output.stdout)
    }

    async fn sql(&self, statement: &str) -> Result<String, ResetError> {
        let out = self
            .command(
                &[
                    "docker",
                    "exec",
                    "-i",
                    DB_CONTAINER,
                    "psql",
                    "-U",
                    "postgres",
                    "-d",
                    "postgres",
                    "-X",
                    "-qAt",
                    "-v",
                    "ON_ERROR_STOP=1",
                ],
                Some(statement.as_bytes()),
                300,
            )
            .await?;
        let text =
            String::from_utf8(out).map_err(|_| ResetError::update("subprocess_docker_failed"))?;
        Ok(text.trim().to_owned())
    }

    async fn compose(&self, kind: ComposeKind, args: &[&str]) -> Result<(), ResetError> {
        let hostinger = self.source.join("deploy/hostinger");
        let directory = match kind {
            ComposeKind::Backend => hostinger.join("selfhost"),
        };
        let env_path = self.private.join(match kind {
            ComposeKind::Backend => "selfhost.env",
        });
        let mut cmd_args: Vec<String> = vec![
            "docker".into(),
            "compose".into(),
            "--project-directory".into(),
            directory.to_string_lossy().into_owned(),
            "--env-file".into(),
            env_path.to_string_lossy().into_owned(),
            "-f".into(),
            directory.join("compose.yml").to_string_lossy().into_owned(),
        ];
        if kind == ComposeKind::Backend && env_path.is_file() {
            let config = read_environment(&env_path, &[])?;
            let edge_free = self.native_compose_tree(&self.source)?;
            let runtime_on = config.get("PORTAL_RUST_RUNTIME").map(String::as_str) == Some("1");
            let edge_users_on =
                config.get("PORTAL_RUST_EDGE_USERS").map(String::as_str) == Some("1");
            let any_edge_worker = EDGE_WORKERS.iter().any(|family| {
                let key = format!("PORTAL_RUST_{}_WORKER", family.to_ascii_uppercase());
                config.get(&key).map(String::as_str) == Some("1")
            });
            if !edge_free && runtime_on && (edge_users_on || any_edge_worker) {
                cmd_args.push("-f".into());
                cmd_args.push(
                    hostinger
                        .join("finance/native-compose.yml")
                        .to_string_lossy()
                        .into_owned(),
                );
            }
            if removal_accounts_enabled(&config)? {
                cmd_args.push("-f".into());
                cmd_args.push(
                    hostinger
                        .join("finance/native-removal-auth.yml")
                        .to_string_lossy()
                        .into_owned(),
                );
            }
            if check_mail_relay_env(&config)? {
                cmd_args.push("-f".into());
                cmd_args.push(
                    hostinger
                        .join("finance/native-mail.yml")
                        .to_string_lossy()
                        .into_owned(),
                );
                if config
                    .get("PORTAL_RUST_MAIL_ADMIN_INGRESS")
                    .map(String::as_str)
                    == Some("1")
                {
                    cmd_args.push("-f".into());
                    cmd_args.push(
                        hostinger
                            .join("finance/native-mail-admin.yml")
                            .to_string_lossy()
                            .into_owned(),
                    );
                }
            }
            if config.get("PORTAL_RUST_NO_EDGE").map(String::as_str) == Some("1") {
                cmd_args.push("-f".into());
                cmd_args.push(
                    directory
                        .join("compose.native.yml")
                        .to_string_lossy()
                        .into_owned(),
                );
                if !edge_free && args.first().copied() == Some("config") {
                    cmd_args.push("--profile".into());
                    cmd_args.push("deno".into());
                }
            }
            if database_socket_enabled(&config)? {
                cmd_args.push("-f".into());
                cmd_args.push(
                    hostinger
                        .join("finance/native-database.yml")
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
        cmd_args.extend(args.iter().map(|s| (*s).to_owned()));
        let refs: Vec<&str> = cmd_args.iter().map(String::as_str).collect();
        self.command(&refs, None, 600).await?;
        Ok(())
    }

    async fn health(&self, env: &EnvMap, private_api: bool) -> Result<(), ResetError> {
        let selfhost_env = self.private.join("selfhost.env");
        let config = if selfhost_env.is_file() {
            read_environment(&selfhost_env, &[])?
        } else {
            env.clone()
        };
        let mut backend_services = self.writers(&config);
        backend_services.extend(self.mail_relay());
        backend_services.push("db");
        backend_services.push("mailpit");

        for (project, services) in [
            ("luminovia-supabase", backend_services.as_slice()),
            ("luminovia-portal", &["web"][..]),
        ] {
            for service in services {
                let container = format!("{project}-{service}-1");
                let raw = self
                    .command(
                        &[
                            "docker",
                            "inspect",
                            "--format",
                            "{{json .State}}",
                            &container,
                        ],
                        None,
                        300,
                    )
                    .await?;
                let state: Value = serde_json::from_slice(&raw)
                    .map_err(|_| ResetError::update("runtime_container_health_failed"))?;
                let running = state.get("Running").and_then(Value::as_bool) == Some(true);
                let paused = state.get("Paused").and_then(Value::as_bool) == Some(true);
                let oom = state.get("OOMKilled").and_then(Value::as_bool) == Some(true);
                let health_ok = *service == "web"
                    || state
                        .get("Health")
                        .and_then(|h| h.get("Status"))
                        .and_then(Value::as_str)
                        == Some("healthy");
                require(
                    running && !paused && !oom && health_ok,
                    "runtime_container_health_failed",
                )?;
            }
        }

        let mut api_url = env
            .get("SUPABASE_PUBLIC_URL")
            .cloned()
            .ok_or_else(|| ResetError::update("public_api_health_failed"))?;
        if private_api {
            let raw = self
                .command(
                    &[
                        "docker",
                        "inspect",
                        "--format",
                        "{{json .NetworkSettings.Networks}}",
                        GW_CONTAINER,
                    ],
                    None,
                    300,
                )
                .await?;
            let network: Value = serde_json::from_slice(&raw)
                .map_err(|_| ResetError::update("unsafe_private_gateway_address"))?;
            let address = network
                .get(NETWORK)
                .and_then(|n| n.get("IPAddress"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let parsed: IpAddr = address
                .parse()
                .map_err(|_| ResetError::update("unsafe_private_gateway_address"))?;
            match parsed {
                IpAddr::V4(v4) if v4.is_private() => {
                    api_url = format!("http://{v4}:8000");
                }
                _ => return Err(ResetError::update("unsafe_private_gateway_address")),
            }
        }

        let key = env
            .get("SUPABASE_PUBLISHABLE_KEY")
            .map(String::as_str)
            .ok_or_else(|| ResetError::update("public_api_health_failed"))?;
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| ResetError::update("public_api_health_failed"))?;

        for endpoint in ["/auth/v1/health", "/auth/v1/.well-known/jwks.json"] {
            let mut resp = client
                .get(format!("{api_url}{endpoint}"))
                .header("apikey", key)
                .header("Cache-Control", "no-cache")
                .send()
                .await
                .map_err(|_| ResetError::update("public_api_health_failed"))?;
            if resp.status().as_u16() != 200 {
                return Err(ResetError::update("public_api_health_failed"));
            }
            let mut body = Vec::new();
            while let Some(chunk) = resp
                .chunk()
                .await
                .map_err(|_| ResetError::update("public_api_health_failed"))?
            {
                if body.len() + chunk.len() > 2 * 1024 * 1024 {
                    return Err(ResetError::update("public_api_health_failed"));
                }
                body.extend_from_slice(&chunk);
            }
            if endpoint.ends_with("jwks.json") {
                let data: Value = serde_json::from_slice(&body)
                    .map_err(|_| ResetError::update("public_api_health_failed"))?;
                let keys = data
                    .get("keys")
                    .and_then(Value::as_array)
                    .ok_or_else(|| ResetError::update("private_signing_material_in_public_jwks"))?;
                let valid = !keys.is_empty()
                    && keys.iter().all(|k| {
                        k.as_object().is_some_and(|obj| {
                            matches!(
                                obj.get("kty").and_then(Value::as_str),
                                Some("EC" | "RSA" | "OKP")
                            ) && !["d", "k", "p", "q", "dp", "dq", "qi", "oth"]
                                .iter()
                                .any(|priv_k| obj.contains_key(*priv_k))
                        })
                    });
                require(valid, "private_signing_material_in_public_jwks")?;
            }
        }

        let runtime = env.get("PORTAL_RUST_RUNTIME").map_or("0", String::as_str);
        require(matches!(runtime, "0" | "1"), "invalid_native_runtime_flag")?;
        let (capabilities_url, direct_native) = if private_api && runtime == "1" {
            ("http://127.0.0.1:18765", true)
        } else {
            (api_url.as_str(), false)
        };
        let cap_client = if direct_native {
            reqwest::Client::builder()
                .no_proxy()
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(8))
                .build()
                .map_err(|_| ResetError::update("public_rest_health_failed"))?
        } else {
            reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(8))
                .build()
                .map_err(|_| ResetError::update("public_rest_health_failed"))?
        };
        let mut resp = cap_client
            .get(format!(
                "{capabilities_url}/rest/v1/rpc/installation_capabilities"
            ))
            .header("apikey", key)
            .header("Cache-Control", "no-cache")
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|_| ResetError::update("public_rest_health_failed"))?;
        if resp.status().as_u16() != 200 {
            return Err(ResetError::update("public_rest_health_failed"));
        }
        let mut cap_body = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|_| ResetError::update("public_rest_health_failed"))?
        {
            if cap_body.len() + chunk.len() > 4096 {
                return Err(ResetError::update("public_rest_health_failed"));
            }
            cap_body.extend_from_slice(&chunk);
        }
        let cap: Value = serde_json::from_slice(&cap_body)
            .map_err(|_| ResetError::update("public_rest_health_failed"))?;
        require(
            cap.get("edition").and_then(Value::as_str) == Some("internal")
                && cap.get("licence_status").and_then(Value::as_str) == Some("not-required"),
            "public_rest_health_failed",
        )
    }
}

#[cfg(unix)]
struct EchoGuard;

#[cfg(unix)]
impl Drop for EchoGuard {
    fn drop(&mut self) {
        let _ = std::process::Command::new("/bin/stty")
            .arg("echo")
            .stdin(Stdio::inherit())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

#[cfg(unix)]
fn read_password(prompt: &str) -> Result<String, ResetError> {
    eprint!("{prompt}");
    let _ = io::stderr().flush();
    let status = std::process::Command::new("/bin/stty")
        .arg("-echo")
        .stdin(Stdio::inherit())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| ResetError::update("interactive_tty_required"))?;
    if !status.success() {
        return Err(ResetError::update("interactive_tty_required"));
    }
    let _guard = EchoGuard;
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|_| ResetError::update("interactive_tty_required"))?;
    eprintln!();
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

#[cfg(not(unix))]
fn read_password(_prompt: &str) -> Result<String, ResetError> {
    Err(ResetError::update("host_root_required"))
}

fn read_prompt_line(prompt: &str) -> Result<String, ResetError> {
    print!("{prompt}");
    io::stdout()
        .flush()
        .map_err(|_| ResetError::update("interactive_tty_required"))?;
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|_| ResetError::update("interactive_tty_required"))?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

async fn cli_plan_or_apply(apply: bool) -> Result<(), ResetError> {
    require(is_root_user(), "host_root_required")?;
    let updater = HostUpdater::new(PathBuf::from(ROOT));
    let _lock = reviewed_host_lock()?;
    let (env, data, release, migrations) = preflight(&updater).await?;
    println!("Verified reset target: {ORIGIN}, release {release}.");
    println!(
        "Reset deletes database records, accounts, sessions, uploaded files and captured mail."
    );
    println!(
        "A fresh administrator is created. Deployment settings and encrypted backups are retained."
    );
    if !apply {
        return Ok(());
    }
    require(
        io::stdin().is_terminal() && io::stderr().is_terminal(),
        "interactive_tty_required",
    )?;
    let email = read_prompt_line("Current administrator email: ")?
        .trim()
        .to_owned();
    let current_password = read_password("Current administrator password: ")?;
    let password = read_password("New administrator password: ")?;
    let repeated = read_password("Repeat new password: ")?;
    require(
        password.chars().count() >= 16 && password != current_password && password == repeated,
        "new_password_confirmation_failed",
    )?;
    let token: [u8; 4] = rand::random();
    let signature = format!("RESET {ORIGIN} {}", encode_lower(&token));
    let entered = read_prompt_line(&format!(
        "Type {signature} to irreversibly replace all active data: "
    ))?;
    require(entered == signature, "reset_confirmation_failed")?;
    let actor = authenticate(&updater, &env, &email, &current_password).await?;
    require(
        instance_environment(&updater)? == env,
        "reset_environment_changed",
    )?;
    reset(&updater, &env, &data, &migrations, actor, &email, &password).await?;
    println!("Verified fresh portal and new administrator. Reset complete.");
    Ok(())
}

pub(crate) async fn run(args: &[OsString]) -> Result<(), String> {
    let outcome = match args {
        [flag] if flag == "--serve-web-request" => serve_web_request().await,
        [flag] if flag == "--plan" => cli_plan_or_apply(false).await,
        [flag] if flag == "--apply" => cli_plan_or_apply(true).await,
        _ => {
            return Err("expected --plan, --apply or --serve-web-request".to_owned());
        }
    };
    outcome.map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::{
        ColumnDef, ColumnType, Expr, ExprTrait, Func, JoinType, OnConflict, PostgresQueryBuilder,
        Query, SelectStatement, Table, UnionType,
    };
    use std::cell::RefCell;
    use std::collections::VecDeque;

    fn plan_bytes() -> Vec<u8> {
        const USER: &str = "__luminovia_reset_user_uuid__";
        const SESSION: &str = "__luminovia_reset_session_uuid__";
        let uuid_expr = |marker: &'static str| Expr::val(marker).cast_as("uuid");

        let bootstrap_table = Table::create()
            .table(("supabase_migrations", "schema_migrations"))
            .if_not_exists()
            .col(ColumnDef::new("version").text().primary_key())
            .col(ColumnDef::new("statements").array(ColumnType::Text))
            .col(ColumnDef::new("name").text())
            .to_string(PostgresQueryBuilder);
        let bootstrap =
            format!("CREATE SCHEMA IF NOT EXISTS supabase_migrations;\n{bootstrap_table};");

        let admin_sql = Query::insert()
            .into_table(("public", "user_roles"))
            .columns(["user_id", "role"])
            .values_panic([uuid_expr(USER), Expr::val("admin")])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .to_string(PostgresQueryBuilder);
        let (a_prefix, a_suffix) = admin_sql.split_once(USER).unwrap();
        let admin = [a_prefix.to_owned(), format!("{a_suffix};\n")];

        let identity_inner = Query::select()
            .columns([("s", "created_at"), ("s", "not_after")])
            .expr_as(Func::cust("pg_catalog.statement_timestamp"), "observed_at")
            .from_as(("public", "user_roles"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("r", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id"))
                    .equals(("r", "user_id"))
                    .and(Expr::col(("u", "email_confirmed_at")).is_not_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("auth", "sessions"),
                "s",
                Expr::col(("s", "user_id")).equals(("u", "id")),
            )
            .and_where(Expr::col(("u", "id")).eq(uuid_expr(USER)))
            .and_where(Expr::col(("s", "id")).eq(uuid_expr(SESSION)))
            .and_where(Expr::col(("r", "role")).eq("admin"))
            .limit(2)
            .take();
        let mut identity_sql = Query::select()
            .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("fact")))
            .from_subquery(identity_inner, "fact")
            .to_string(PostgresQueryBuilder);
        identity_sql.push_str(";\n");
        let (i_prefix, i_tail) = identity_sql.split_once(USER).unwrap();
        let (i_between, i_suffix) = i_tail.split_once(SESSION).unwrap();
        let identity = [
            i_prefix.to_owned(),
            i_between.to_owned(),
            i_suffix.to_owned(),
        ];

        let facts = |schema: &'static str,
                     table: &'static str,
                     fields: &[&'static str]|
         -> SelectStatement {
            let record = Func::cust("pg_catalog.json_build_array").args(
                std::iter::once(Expr::val(table)).chain(fields.iter().copied().map(Expr::col)),
            );
            Query::select()
                .expr_as(record, "fact")
                .from((schema, table))
                .limit(if fields.is_empty() { 1 } else { 2 })
                .take()
        };
        let mut inv_query = Query::select();
        inv_query
            .column("fact")
            .from_subquery(facts("auth", "users", &["id"]), "account");
        for projection in [
            facts("public", "user_roles", &["user_id", "role"]),
            facts("storage", "objects", &[]),
            facts("public", "organisations", &[]),
        ] {
            inv_query.union(UnionType::All, projection);
        }
        let inventory = format!("{};\n", inv_query.to_string(PostgresQueryBuilder));

        let reload = Query::select()
            .expr(
                Func::cust("pg_catalog.pg_notify")
                    .arg("pgrst")
                    .arg("reload schema"),
            )
            .to_string(PostgresQueryBuilder);
        let quota = Query::update()
            .table(("private", "document_storage_limits"))
            .values([
                ("total_quota_bytes", Expr::val(10_737_418_240_i64)),
                ("owner_quota_bytes", Expr::val(1_073_741_824_i64)),
            ])
            .and_where(Expr::col("singleton"))
            .returning(Query::returning().columns(["singleton"]))
            .to_string(PostgresQueryBuilder);

        let doc = json!({
            "bootstrap": bootstrap,
            "reload": format!("{reload};\n"),
            "quota": format!("{quota};\n"),
            "admin": admin,
            "identity": identity,
            "inventory": inventory,
        });
        let bytes = format!("{doc}\n").into_bytes();
        assert_eq!(sha256_hex(&bytes), PLAN_SHA256);
        bytes
    }

    fn session(created: &str, expires: Option<&str>) -> String {
        json!({
            "created_at": created,
            "not_after": expires,
            "observed_at": "2026-03-26T12:01:00+00:00",
        })
        .to_string()
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum RecordedCmd {
        Label(&'static str),
        Compose(ComposeKind, String),
    }

    struct AuthCall {
        route: String,
        body: Option<Value>,
    }

    type RecreateHook = Box<dyn Fn() -> Result<(), ResetError>>;

    struct RecordedUpdater {
        source: PathBuf,
        private: PathBuf,
        www: PathBuf,
        maintenance: PathBuf,
        commit: String,
        commands: RefCell<Vec<RecordedCmd>>,
        statements: RefCell<Vec<String>>,
        authorized: RefCell<bool>,
        sql_responses: RefCell<VecDeque<String>>,
        gateway: RefCell<Option<String>>,
        auth_responses: RefCell<VecDeque<Value>>,
        auth_calls: RefCell<Vec<AuthCall>>,
        recreate_hook: RefCell<Option<RecreateHook>>,
        skip_start_backend: bool,
    }

    impl RecordedUpdater {
        fn new(root: &Path) -> Self {
            let source = root.join("source");
            let plan_path = source.join(RESET_PLAN);
            fs::create_dir_all(plan_path.parent().unwrap()).unwrap();
            fs::write(&plan_path, plan_bytes()).unwrap();
            let private = root.join("private");
            fs::create_dir_all(&private).unwrap();
            let www = root.join("www");
            fs::create_dir_all(&www).unwrap();
            Self {
                source,
                private,
                www: www.clone(),
                maintenance: root.join("maintenance.enabled"),
                commit: "1".repeat(40),
                commands: RefCell::new(Vec::new()),
                statements: RefCell::new(Vec::new()),
                authorized: RefCell::new(true),
                sql_responses: RefCell::new(VecDeque::new()),
                gateway: RefCell::new(None),
                auth_responses: RefCell::new(VecDeque::new()),
                auth_calls: RefCell::new(Vec::new()),
                recreate_hook: RefCell::new(None),
                skip_start_backend: false,
            }
        }
    }

    impl ResetUpdater for RecordedUpdater {
        fn source(&self) -> &Path {
            &self.source
        }
        fn private_dir(&self) -> &Path {
            &self.private
        }
        fn www_dir(&self) -> &Path {
            &self.www
        }
        fn maintenance_flag(&self) -> &Path {
            &self.maintenance
        }
        fn current_commit(&self) -> Option<&str> {
            Some(&self.commit)
        }
        fn manual_recovery_required(&self) -> bool {
            false
        }
        fn mountinfo(&self) -> Result<String, ResetError> {
            Ok(String::new())
        }
        async fn command(
            &self,
            _args: &[&str],
            _input: Option<&[u8]>,
            _timeout_secs: u64,
        ) -> Result<Vec<u8>, ResetError> {
            Ok(Vec::new())
        }
        async fn sql(&self, statement: &str) -> Result<String, ResetError> {
            self.statements.borrow_mut().push(statement.to_owned());
            self.commands.borrow_mut().push(RecordedCmd::Label(
                if statement.contains("\"auth\".\"sessions\"") {
                    "authorize"
                } else {
                    "reload"
                },
            ));
            if let Some(next) = self.sql_responses.borrow_mut().pop_front() {
                return Ok(next);
            }
            Ok(if *self.authorized.borrow() {
                session("2026-03-26T12:00:00+00:00", None)
            } else {
                String::new()
            })
        }
        async fn compose(&self, kind: ComposeKind, args: &[&str]) -> Result<(), ResetError> {
            self.commands
                .borrow_mut()
                .push(RecordedCmd::Compose(kind, args[0].to_owned()));
            Ok(())
        }
        async fn health(&self, _env: &EnvMap, private_api: bool) -> Result<(), ResetError> {
            self.commands
                .borrow_mut()
                .push(RecordedCmd::Label(if private_api {
                    "private-health"
                } else {
                    "public-health"
                }));
            Ok(())
        }
        async fn private_gateway(&self) -> Result<String, ResetError> {
            if let Some(gw) = self.gateway.borrow().as_ref() {
                return Ok(gw.clone());
            }
            default_private_gateway(self).await
        }
        async fn auth_request(
            &self,
            _gateway: &str,
            _key: &str,
            route: &str,
            body: Option<&Value>,
            _token: Option<&str>,
        ) -> Result<Value, ResetError> {
            self.auth_calls.borrow_mut().push(AuthCall {
                route: route.to_owned(),
                body: body.cloned(),
            });
            Ok(self
                .auth_responses
                .borrow_mut()
                .pop_front()
                .expect("queued auth response"))
        }
        async fn start_backend(&self) -> Result<(), ResetError> {
            if self.skip_start_backend {
                return Ok(());
            }
            default_start_backend(self).await
        }
        async fn recreate(
            &self,
            env: &EnvMap,
            migrations: &[String],
            email: &str,
            password: &str,
        ) -> Result<(), ResetError> {
            if let Some(hook) = self.recreate_hook.borrow().as_ref() {
                return hook();
            }
            default_recreate(self, env, migrations, email, password).await
        }
    }

    struct ResetFixture {
        _workspace: tempfile::TempDir,
        root: PathBuf,
        data: PathBuf,
        updater: RecordedUpdater,
        actor: (Uuid, Uuid),
        fake_backup: PathBuf,
    }

    impl ResetFixture {
        fn new() -> Self {
            let workspace = tempfile::tempdir().unwrap();
            let root = workspace.path().to_path_buf();
            let data = root.join("data");
            fs::create_dir(&data).unwrap();
            for (name, _, _) in MOUNTS {
                let path = data.join(name);
                fs::create_dir(&path).unwrap();
                fs::write(path.join("old"), name).unwrap();
            }
            let updater = RecordedUpdater::new(&root);
            assert!(updater.www_dir().is_dir());
            let actor = (Uuid::random(), Uuid::random());
            let fake_backup = root.join("off-site-encrypted");
            fs::write(&fake_backup, "fixture").unwrap();
            Self {
                _workspace: workspace,
                root,
                data,
                updater,
                actor,
                fake_backup,
            }
        }

        async fn perform(
            &self,
            hook: impl Fn() -> Result<(), ResetError> + 'static,
        ) -> Result<(), ResetError> {
            *self.updater.recreate_hook.borrow_mut() = Some(Box::new(hook));
            reset(
                &self.updater,
                &EnvMap::new(),
                &self.data,
                &[],
                self.actor,
                "admin@example.invalid",
                "synthetic",
            )
            .await
        }

        fn state(&self) -> String {
            let raw = fs::read_to_string(self.updater.private.join("reset-state.json")).unwrap();
            let parsed: Value = serde_json::from_str(&raw).unwrap();
            parsed["status"].as_str().unwrap().to_owned()
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn test_reset_verifies_fresh_state_then_removes_all_previous_data() {
        let fx = ResetFixture::new();
        let data = fx.data.clone();
        let maintenance = fx.updater.maintenance.clone();
        fx.perform(move || {
            for (name, _, _) in MOUNTS {
                assert_eq!(fs::read_dir(data.join(name)).unwrap().count(), 0);
                fs::write(data.join(name).join("fresh"), name).unwrap();
            }
            assert!(maintenance.exists());
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(fx.state(), "complete");
        assert!(!fx.updater.maintenance.exists());
        let leftover: Vec<_> = fs::read_dir(&fx.root)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with(".reset-data-"))
            .collect();
        assert!(leftover.is_empty());
        assert!(fx.fake_backup.exists());
        assert!(
            MOUNTS
                .iter()
                .all(|(name, _, _)| fx.data.join(name).join("fresh").is_file())
        );
        assert_eq!(
            *fx.updater.commands.borrow(),
            vec![
                RecordedCmd::Label("authorize"),
                RecordedCmd::Compose(ComposeKind::Backend, "stop".into()),
                RecordedCmd::Label("private-health"),
                RecordedCmd::Label("public-health"),
            ]
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn test_failed_boot_restores_all_original_paths() {
        let fx = ResetFixture::new();
        let data = fx.data.clone();
        let err = fx
            .perform(move || {
                fs::write(data.join("storage").join("partial"), b"").unwrap();
                Err(ResetError::update("failed_boot"))
            })
            .await
            .unwrap_err();
        assert_eq!(err.code(), "failed_boot");
        assert_eq!(fx.state(), "rolled_back");
        assert!(!fx.updater.maintenance.exists());
        assert!(
            MOUNTS
                .iter()
                .all(|(name, _, _)| fx.data.join(name).join("old").is_file())
        );
        assert!(!fx.data.join("storage").join("partial").exists());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn test_fresh_password_identity_is_checked_without_factor_requests() {
        let fx = ResetFixture::new();
        let (user, session_id) = fx.actor;
        let claims = URL_SAFE_NO_PAD.encode(
            json!({
                "sub": user.to_string(),
                "session_id": session_id.to_string(),
                "aal": "aal1",
            })
            .to_string(),
        );
        let token = format!("header.{claims}.signature");
        *fx.updater.gateway.borrow_mut() = Some("http://fictional".into());
        fx.updater.auth_responses.borrow_mut().extend([
            json!({"access_token": token}),
            json!({"id": user.to_string()}),
        ]);
        let mut env = EnvMap::new();
        env.insert("SUPABASE_PUBLISHABLE_KEY".into(), "fictional".into());
        let actor = authenticate(&fx.updater, &env, "admin@example.invalid", "synthetic")
            .await
            .unwrap();
        assert_eq!(actor, fx.actor);
        let routes: Vec<String> = fx
            .updater
            .auth_calls
            .borrow()
            .iter()
            .map(|c| c.route.clone())
            .collect();
        assert_eq!(routes, vec!["/token?grant_type=password", "/user"]);
        assert_eq!(
            *fx.updater.commands.borrow(),
            vec![RecordedCmd::Label("authorize")]
        );
        let stmt = &fx.updater.statements.borrow()[0];
        assert!(stmt.contains("\"r\".\"role\" = 'admin'"));
        assert!(stmt.contains(&user.to_string()));
        assert!(stmt.contains(&session_id.to_string()));
        assert!(!stmt.contains("'owner'"));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn test_recreate_assigns_and_verifies_only_the_new_admin_role() {
        let mut fx = ResetFixture::new();
        fx.updater.skip_start_backend = true;
        let user = fx.actor.0;
        let facts = format!(
            "{}\n{}",
            json!(["users", user.to_string()]),
            json!(["user_roles", user.to_string(), "admin"])
        );
        fx.updater.sql_responses.borrow_mut().extend([
            "".into(),
            "t".into(),
            "".into(),
            "".into(),
            facts,
        ]);
        *fx.updater.gateway.borrow_mut() = Some("http://fictional".into());
        fx.updater.auth_responses.borrow_mut().extend([
            json!({"id": user.to_string()}),
            json!({"user": {"id": user.to_string()}}),
        ]);
        let mut env = EnvMap::new();
        env.insert("SERVICE_ROLE_KEY".into(), "fictional-service".into());
        env.insert("SUPABASE_PUBLISHABLE_KEY".into(), "fictional".into());
        default_recreate(&fx.updater, &env, &[], "admin@example.invalid", "synthetic")
            .await
            .unwrap();
        let plan = reset_plan(&fx.updater.source).unwrap();
        let assignment = format!("{}{user}{}", plan.admin[0], plan.admin[1]);
        assert_eq!(
            *fx.updater.statements.borrow(),
            vec![
                plan.bootstrap,
                plan.quota,
                plan.reload,
                assignment.clone(),
                plan.inventory,
            ]
        );
        assert!(assignment.contains(&format!("CAST('{user}' AS uuid), 'admin'")));
        assert!(!assignment.contains("'owner'"));
        let calls = fx.updater.auth_calls.borrow();
        assert_eq!(
            calls[0].body.as_ref().unwrap()["user_metadata"],
            json!({"display_name": "Portal Administrator"})
        );
        assert_eq!(calls[1].route, "/token?grant_type=password");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn test_missing_modified_and_linked_plans_stop_before_any_action() {
        let fx = ResetFixture::new();
        let path = fx.updater.source.join(RESET_PLAN);
        fs::remove_file(&path).unwrap();

        // Missing
        assert!(fx.perform(|| panic!("unexpected reset")).await.is_err());
        assert!(fx.updater.commands.borrow().is_empty());
        assert!(!fx.updater.maintenance.exists());

        // Changed
        let mut modified = plan_bytes();
        modified.push(b' ');
        fs::write(&path, modified).unwrap();
        assert!(fx.perform(|| panic!("unexpected reset")).await.is_err());
        assert!(fx.updater.commands.borrow().is_empty());
        assert!(!fx.updater.maintenance.exists());

        // Symlink
        let target = fx.root.join("other");
        fs::rename(&path, &target).unwrap();
        fs::write(&target, plan_bytes()).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, &path).unwrap();
            assert!(fx.perform(|| panic!("unexpected reset")).await.is_err());
            assert!(fx.updater.commands.borrow().is_empty());
            assert!(!fx.updater.maintenance.exists());
        }
        #[cfg(not(unix))]
        {
            if std::os::windows::fs::symlink_file(&target, &path).is_ok() {
                assert!(fx.perform(|| panic!("unexpected reset")).await.is_err());
                assert!(fx.updater.commands.borrow().is_empty());
                assert!(!fx.updater.maintenance.exists());
            }
        }
    }

    #[test]
    fn test_session_age_expiry_and_ambiguous_evidence() {
        assert!(session_valid(
            &session("2026-03-26T13:56:01+02:00", None),
            true
        ));
        let boundary = session("2026-03-26T11:56:00+00:00", None);
        assert!(!session_valid(&boundary, true));
        assert!(session_valid(&boundary, false));
        let s = session("2026-03-26T12:00:00+00:00", None);
        let dup = format!("{s}\n{s}");
        for bad in [
            "",
            "null",
            "{}",
            dup.as_str(),
            &session("2026-03-26T12:01:01+00:00", None),
            &session("2026-03-26T12:00:00", None),
            &session(
                "2026-03-26T12:00:00+00:00",
                Some("2026-03-26T12:01:00+00:00"),
            ),
        ] {
            for fresh in [true, false] {
                assert!(!session_valid(bad, fresh), "bad={bad} fresh={fresh}");
            }
        }
    }

    #[test]
    fn test_postcondition_refuses_extra_rows_or_different_identity() {
        let user = Uuid::random();
        let account = json!(["users", user.to_string()]).to_string();
        let role = json!(["user_roles", user.to_string(), "admin"]).to_string();
        let good = format!("{role}\n{account}");
        assert!(clean_inventory(&good, &user));
        for bad in [
            account,
            format!("{good}\n{role}"),
            format!("{good}\n[\"objects\"]"),
            format!("{good}\n[\"organisations\"]"),
            good.replace("admin", "lecturer"),
            "not-json".to_owned(),
        ] {
            assert!(!clean_inventory(&bad, &user));
        }
        assert!(!clean_inventory(&good, &Uuid::random()));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn test_identity_accepts_only_uuid_values() {
        let fx = ResetFixture::new();
        let user_str = fx.actor.0.to_string();
        let err = assert_current_admin_raw(&fx.updater, &user_str, &fx.actor.1, true)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "invalid_reset_identity");
        assert!(Uuid::parse("not-a-uuid").is_err());
        assert!(fx.updater.commands.borrow().is_empty());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn test_rechecks_live_admin_before_removing_data() {
        let fx = ResetFixture::new();
        *fx.updater.authorized.borrow_mut() = false;
        let err = fx
            .perform(|| panic!("revoked actor reached reset"))
            .await
            .unwrap_err();
        assert_eq!(err.code(), "current_administrator_required");
        assert!(
            MOUNTS
                .iter()
                .all(|(name, _, _)| fx.data.join(name).join("old").is_file())
        );
    }

    #[test]
    fn test_scope_refuses_nested_mount_extra_entry_and_symlink() {
        let fx = ResetFixture::new();
        let mountinfo = format!(
            "1 2 3:4 / {}/storage/nested rw - tmpfs tmpfs rw",
            fx.data.display()
        );
        assert_eq!(
            check_mounts(&fx.data, &mountinfo).unwrap_err().code(),
            "separate_data_mount"
        );
        fs::create_dir(fx.data.join("unexpected")).unwrap();
        assert_eq!(
            check_mounts(&fx.data, "").unwrap_err().code(),
            "unknown_data_entries"
        );
        fs::remove_dir(fx.data.join("unexpected")).unwrap();

        let unrelated = fx.root.join("unrelated");
        fs::rename(fx.data.join("storage"), &unrelated).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&unrelated, fx.data.join("storage")).unwrap();
        #[cfg(not(unix))]
        {
            if std::os::windows::fs::symlink_dir(&unrelated, fx.data.join("storage")).is_err() {
                fs::write(fx.data.join("storage"), b"not-a-directory").unwrap();
            }
        }
        assert_eq!(
            check_mounts(&fx.data, "").unwrap_err().code(),
            "unsafe_data_path"
        );
        assert!(unrelated.join("old").is_file());
    }

    struct MockWebHandler {
        calls: RefCell<Vec<(String, String, String)>>,
        next: RefCell<VecDeque<Result<(), ResetError>>>,
    }

    impl MockWebHandler {
        fn new() -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                next: RefCell::new(VecDeque::new()),
            }
        }
    }

    impl WebResetHandler for MockWebHandler {
        async fn apply(
            &self,
            token: &str,
            current_password: &str,
            new_password: &str,
        ) -> Result<(), ResetError> {
            self.calls.borrow_mut().push((
                token.to_owned(),
                current_password.to_owned(),
                new_password.to_owned(),
            ));
            self.next.borrow_mut().pop_front().unwrap_or(Ok(()))
        }
    }

    const TEST_TOKEN: &str = "header.claims.signature";
    const TEST_PASSWORD: &str = "fictional-current";
    const TEST_REPLACEMENT: &str = "fictional-replacement";

    fn default_fields() -> Value {
        json!({
            "confirmation": "RESET CONFIRM",
            "password": TEST_PASSWORD,
            "newPassword": TEST_REPLACEMENT,
        })
    }

    async fn send_web_request(
        handler: &MockWebHandler,
        method: &str,
        fields: Option<Value>,
        overrides: &[(&str, &str)],
    ) -> (u16, Value) {
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        let body = fields.unwrap_or_else(default_fields).to_string();
        let mut headers = BTreeMap::from([
            ("Host", HOST_HEADER.to_owned()),
            ("Origin", ORIGIN.to_owned()),
            ("Content-Type", "application/json".to_owned()),
            ("Authorization", format!("Bearer {TEST_TOKEN}")),
            ("Content-Length", body.len().to_string()),
        ]);
        for (k, v) in overrides {
            headers.insert(*k, (*v).to_owned());
        }
        let mut raw_req = format!("{method} {WEB_PATH} HTTP/1.1\r\n");
        for (k, v) in &headers {
            raw_req.push_str(&format!("{k}: {v}\r\n"));
        }
        raw_req.push_str("\r\n");
        raw_req.push_str(&body);

        let server_fut = handle_web_connection(server, handler);
        let client_fut = async {
            client.write_all(raw_req.as_bytes()).await.unwrap();
            client.flush().await.unwrap();
            let mut resp = Vec::new();
            client.read_to_end(&mut resp).await.unwrap();
            resp
        };
        let (server_res, resp_bytes) = tokio::join!(server_fut, client_fut);
        server_res.unwrap();
        let resp_str = String::from_utf8(resp_bytes).unwrap();
        let (head, resp_body) = resp_str.split_once("\r\n\r\n").unwrap();
        let mut lines = head.lines();
        let status_line = lines.next().unwrap();
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            lines.any(|l| l.eq_ignore_ascii_case("Cache-Control: no-store")),
            "missing Cache-Control: no-store in {head}"
        );
        let parsed: Value = serde_json::from_str(resp_body).unwrap();
        (status, parsed)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn test_discovery_and_success_use_the_private_socket() {
        let handler = MockWebHandler::new();
        assert_eq!(
            send_web_request(&handler, "GET", None, &[]).await,
            (200, json!({"instance": ORIGIN}))
        );
        assert!(handler.calls.borrow().is_empty());
        assert_eq!(
            send_web_request(&handler, "POST", None, &[]).await,
            (200, json!({"status": "complete"}))
        );
        assert_eq!(
            *handler.calls.borrow(),
            vec![(
                TEST_TOKEN.to_owned(),
                TEST_PASSWORD.to_owned(),
                TEST_REPLACEMENT.to_owned(),
            )]
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn test_rejects_wrong_origin_host_confirmation_and_body_before_controller() {
        let handler = MockWebHandler::new();
        for overrides in [
            vec![("Origin", "https://example.invalid")],
            vec![("Host", "example.invalid")],
            vec![("Authorization", "Bearer invalid")],
        ] {
            assert_eq!(
                send_web_request(&handler, "POST", None, &overrides).await.0,
                403
            );
        }
        for fields in [
            json!({"confirmation": "DELETE", "password": TEST_PASSWORD, "newPassword": TEST_REPLACEMENT}),
            json!({"confirmation": "RESET CONFIRM", "password": TEST_PASSWORD, "newPassword": TEST_PASSWORD}),
            json!({"confirmation": "RESET CONFIRM", "password": TEST_PASSWORD, "newPassword": TEST_REPLACEMENT, "email": "different@example.invalid"}),
            json!({"confirmation": "RESET CONFIRM", "password": "x".repeat(MAX_REQUEST), "newPassword": TEST_REPLACEMENT}),
        ] {
            assert_eq!(
                send_web_request(&handler, "POST", Some(fields), &[])
                    .await
                    .0,
                400
            );
        }
        assert!(handler.calls.borrow().is_empty());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn test_missing_backup_and_rejected_auth_are_never_reported_as_success() {
        let cases = [
            (
                ResetError::Permission("reset_authorization_failed"),
                403,
                "denied",
            ),
            (
                ResetError::update("reviewed_migration_requires_fresh_complete_backup"),
                412,
                "backup_required",
            ),
            (
                ResetError::update("reset_rollback_requires_operator"),
                503,
                "unconfirmed",
            ),
        ];
        for (failure, expected_status, expected_result) in cases {
            let handler = MockWebHandler::new();
            handler.next.borrow_mut().push_back(Err(failure));
            assert_eq!(
                send_web_request(&handler, "POST", None, &[]).await,
                (expected_status, json!({"status": expected_result}))
            );
        }
    }

    type RecordedResetCall = (EnvMap, PathBuf, Vec<String>, (Uuid, Uuid), String, String);

    struct MockWebFlow {
        env: EnvMap,
        user: Uuid,
        browser_session: Uuid,
        password_session: Uuid,
        email: String,
        auth_actor_user: RefCell<Uuid>,
        admin_checks: RefCell<Vec<(Uuid, Uuid, bool)>>,
        auth_calls: RefCell<Vec<(EnvMap, String, String)>>,
        reset_calls: RefCell<Vec<RecordedResetCall>>,
    }

    impl WebResetFlow for MockWebFlow {
        fn lock(&self) -> Result<HostLock, ResetError> {
            Ok(HostLock {
                #[cfg(unix)]
                _file: None,
            })
        }
        fn instance_environment(&self) -> Result<EnvMap, ResetError> {
            Ok(self.env.clone())
        }
        async fn private_gateway(&self) -> Result<String, ResetError> {
            Ok("http://fictional".into())
        }
        async fn verified_identity(
            &self,
            _gateway: &str,
            _key: &str,
            _token: &str,
        ) -> Result<(Uuid, Uuid, Option<String>), ResetError> {
            Ok((self.user, self.browser_session, Some(self.email.clone())))
        }
        async fn assert_current_admin(
            &self,
            user: &Uuid,
            session: &Uuid,
            fresh: bool,
        ) -> Result<(), ResetError> {
            self.admin_checks
                .borrow_mut()
                .push((*user, *session, fresh));
            Ok(())
        }
        async fn preflight(&self) -> Result<(EnvMap, PathBuf, String, Vec<String>), ResetError> {
            Ok((
                self.env.clone(),
                PathBuf::from("data"),
                "release".into(),
                Vec::new(),
            ))
        }
        async fn authenticate(
            &self,
            env: &EnvMap,
            email: &str,
            password: &str,
        ) -> Result<(Uuid, Uuid), ResetError> {
            self.auth_calls
                .borrow_mut()
                .push((env.clone(), email.to_owned(), password.to_owned()));
            Ok((*self.auth_actor_user.borrow(), self.password_session))
        }
        async fn reset(
            &self,
            env: &EnvMap,
            data: &Path,
            migrations: &[String],
            actor: (Uuid, Uuid),
            email: &str,
            password: &str,
        ) -> Result<(), ResetError> {
            self.reset_calls.borrow_mut().push((
                env.clone(),
                data.to_path_buf(),
                migrations.to_vec(),
                actor,
                email.to_owned(),
                password.to_owned(),
            ));
            Ok(())
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn test_different_password_identity_cannot_reset_the_browser_account() {
        let mut env = EnvMap::new();
        env.insert("SUPABASE_PUBLISHABLE_KEY".into(), "fictional".into());
        let user = Uuid::random();
        let browser_session = Uuid::random();
        let password_session = Uuid::random();
        let flow = MockWebFlow {
            env: env.clone(),
            user,
            browser_session,
            password_session,
            email: "admin@example.invalid".into(),
            auth_actor_user: RefCell::new(Uuid::random()),
            admin_checks: RefCell::new(Vec::new()),
            auth_calls: RefCell::new(Vec::new()),
            reset_calls: RefCell::new(Vec::new()),
        };

        let err = apply_web_reset_with(&flow, TEST_TOKEN, TEST_PASSWORD, TEST_REPLACEMENT)
            .await
            .unwrap_err();
        assert_eq!(err, ResetError::Permission("reset_authorization_failed"));
        assert!(flow.reset_calls.borrow().is_empty());
        assert_eq!(
            *flow.auth_calls.borrow(),
            vec![(
                env.clone(),
                "admin@example.invalid".to_owned(),
                TEST_PASSWORD.to_owned()
            )]
        );
        assert_eq!(
            *flow.admin_checks.borrow(),
            vec![
                (user, browser_session, false),
                (user, browser_session, false)
            ]
        );

        *flow.auth_actor_user.borrow_mut() = user;
        apply_web_reset_with(&flow, TEST_TOKEN, TEST_PASSWORD, TEST_REPLACEMENT)
            .await
            .unwrap();
        assert_eq!(
            *flow.reset_calls.borrow(),
            vec![(
                env,
                PathBuf::from("data"),
                Vec::new(),
                (user, password_session),
                "admin@example.invalid".to_owned(),
                TEST_REPLACEMENT.to_owned(),
            )]
        );
    }
}
