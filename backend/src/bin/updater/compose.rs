//! Docker Compose lifecycle, `WRITERS` fencing/recreation, container health
//! checks, systemd unit/worker verification, and digest-checked cleanup of
//! retired database, Edge, and Compose files.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::{self, File},
    io::{self, Read},
    net::Ipv4Addr,
    path::{Component, Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::{Instant, sleep, timeout},
};

#[cfg(unix)]
use std::os::unix::fs::{FileTypeExt, MetadataExt};
#[cfg(unix)]
use tokio::net::UnixStream;

pub(super) const BACKEND_PROJECT: &str = "luminovia-supabase";
pub(super) const WEB_PROJECT: &str = "luminovia-portal";
pub(super) const DB_CONTAINER: &str = "luminovia-supabase-db-1";
pub(super) const API_GW_CONTAINER: &str = "luminovia-supabase-api-gw-1";
pub(super) const WEB_CONTAINER: &str = "luminovia-portal-web-1";
pub(super) const REMOVAL_AUTH_SERVICE: &str = "removal-auth";
pub(super) const MAIL_RELAY_SERVICE: &str = "mail-relay";
pub(super) const NATIVE_PREFIX: &str = "deploy/hostinger/rust/";

pub(super) const WRITERS: [&str; 6] =
    ["auth", "rest", "realtime", "storage", "api-gw", "functions"];

pub(super) const EDGE_WORKERS: [&str; 6] = [
    "entry",
    "files",
    "identity",
    "integration",
    "launch",
    "platform",
];

pub(super) const NATIVE_API_UNIT: &str = "luminovia-finance.service";
pub(super) const WEBSITE_ENQUIRY_UNIT: &str = "luminovia-website-enquiry.service";
pub(super) const WEBSITE_ENQUIRY_BIN: &str = "deploy/hostinger/finance/luminovia-website-enquiry";
pub(super) const INVITE_HTTP_UNIT: &str = "luminovia-invite-http.service";
pub(super) const DELETIONS_HTTP_UNIT: &str = "luminovia-deletions-http.service";
pub(super) const REMOVAL_UNIT: &str = "luminovia-worker@removal.service";
pub(super) const WEBHOOK_UNIT: &str = "luminovia-webhook.service";
pub(super) const WEBHOOK_BIN: &str = "deploy/hostinger/finance/luminovia-webhook";
pub(super) const MONITOR_UNIT: &str = "luminovia-deployment-monitor.service";

pub(super) const MAIL_ADMIN_DROPIN: &str = "luminovia-finance.service.d/mail-admin.conf";
pub(super) const LOGIN_DROPIN: &str = "luminovia-worker@entry.service.d/login.conf";
pub(super) const LTI_DROPIN: &str = "luminovia-worker@launch.service.d/lti.conf";
pub(super) const DOCUMENTS_DROPIN: &str = "luminovia-worker@files.service.d/documents.conf";
pub(super) const BRANDING_DROPIN: &str = "luminovia-worker@platform.service.d/branding.conf";
pub(super) const INVITE_CREATION_DROPIN: &str = "luminovia-invite-http.service.d/creation.conf";

pub(super) const CAPTURE_PLAN: &str = "deploy/hostinger/backups/database-queries.json";
pub(super) const OLD_SUMMARY: &str = "deploy/hostinger/backups/database-summary.sql";
pub(super) const OLD_SUMMARY_HASH: &str =
    "3d61275808ecf0a67d10887f7a1435aa75603a4c8f0e597728b8966c31ba109b";
pub(super) const MONITOR_SCRIPT: &str = "deploy/hostinger/maintenance/deployment_monitor.py";
pub(super) const MONITOR_SERVICE: &str =
    "deploy/hostinger/maintenance/luminovia-deployment-monitor.service";
pub(super) const MONITOR_LAUNCHER_HASH: &str =
    "93c1adfd6b26b41faeeba123454dbd332bf6b78653ef75857a514e98bd066a66";
pub(super) const PDF_NOTICES: &str = "deploy/hostinger/licenses/DejaVu/";
pub(super) const PDF_LICENSE_HASH: &str =
    "7a083b136e64d064794c3419751e5c7dd10d2f64c108fe5ba161eae5e5958a93";

pub(super) const MAX_FILE: u64 = 64 * 1024 * 1024;
pub(super) const MAX_RELEASE_PATH: usize = 250;
const MAX_COMMAND_OUTPUT: usize = 16 * 1024 * 1024;
const MAX_CONTAINER_INSPECT: usize = 16 * 1024;
const MAX_BUILD_JSON: u64 = 16 * 1024;
const MAX_JWKS_BYTES: usize = 2 * 1024 * 1024;
const MAX_CAPABILITIES_BYTES: usize = 4096;
const MAX_PROC_ENVIRON: usize = 1024 * 1024;
const COMPOSE_TIMEOUT_SECS: u64 = 600;
const SYSTEMCTL_TIMEOUT_SECS: u64 = 10;

pub(super) const RETIRED_DATABASE_HELPERS: [(&str, &str); 2] = [
    (
        "deploy/hostinger/maintenance/pg_preflight.py",
        "e6e7b7ff3b1eb939fdbffd069ed1e77ed5a983dbf390abc5a453803b7548cfcd",
    ),
    (
        "deploy/hostinger/finance/native-database.py",
        "1d418244f20fd794186ddc79e4bbf297ce12c190fe18d8f8e286b1acca8d7262",
    ),
];

pub(super) const NATIVE_COMPOSE_RETIREMENTS: [(&str, &str); 4] = [
    (
        "deploy/hostinger/finance/native-compose.yml",
        "c733fa40d88cbfa56b33d2d847d592ac08d57f2ead098750a418bf05e3bcbd9e",
    ),
    (
        "deploy/hostinger/supabase/upstream/volumes/db/logs.sql",
        "f0463ce5030907acef49326d2bffd36002df0718035071be7c99bd7fc897c63d",
    ),
    (
        "deploy/hostinger/supabase/upstream/volumes/db/pooler.sql",
        "df97ebe148d94cfb92a5e37ebf972dfd496be195f0915ecf14396b2cf50efecb",
    ),
    (
        "deploy/hostinger/supabase/upstream/volumes/db/webhooks.sql",
        "05a61316b899374253891cbba66ce073d9273f33983c3f47961eda3aa26c2823",
    ),
];

pub(super) const RETIRED_EDGE_MODULES: [&str; 43] = [
    "supabase/functions/_shared/invitation-rejection-legacy.ts",
    "supabase/functions/_shared/portal-http-methods.ts",
    "supabase/functions/_shared/rpc-client-legacy.ts",
    "supabase/functions/accounts/invitation-legacy.ts",
    "supabase/functions/accounts/deletion-legacy.ts",
    "supabase/functions/accounts/deletion-worker.ts",
    "supabase/functions/accounts/roles-legacy.ts",
    "supabase/functions/calendar-feed/handler.ts",
    "supabase/functions/calendar-feed/index.ts",
    "supabase/functions/calendar-feed/legacy.ts",
    "supabase/functions/company-integration/handler.ts",
    "supabase/functions/company-integration/legacy.ts",
    "supabase/functions/course-documents/attendance-csv.ts",
    "supabase/functions/course-documents/legacy.ts",
    "supabase/functions/course-documents/passport.ts",
    "supabase/functions/course-documents/pdf.ts",
    "supabase/functions/course-documents/pdf-render.ts",
    "supabase/functions/course-documents/vendor/pdf-runtime.js",
    "supabase/functions/course-documents/vendor/pdf-runtime.d.ts",
    "supabase/functions/files/evidence-legacy.ts",
    "supabase/functions/files/avatar.ts",
    "supabase/functions/files/academy-pwa-assets.ts",
    "supabase/functions/files/asset-gateway-legacy.ts",
    "supabase/functions/files/asset-query-legacy.ts",
    "supabase/functions/files/academy-material.ts",
    "supabase/functions/files/pwa-legacy.ts",
    "supabase/functions/files/qualification-download.ts",
    "supabase/functions/files/format-legacy.ts",
    "supabase/functions/files/upload-legacy.ts",
    "supabase/functions/files/scanner-legacy.ts",
    "supabase/functions/files/upload-modes.ts",
    "supabase/functions/human-login/legacy.ts",
    "supabase/functions/human-recovery/index.ts",
    "supabase/functions/invite-lecturer/invitation-legacy.ts",
    "supabase/functions/learning-lti/advantage-legacy.ts",
    "supabase/functions/learning-lti/ags-legacy.ts",
    "supabase/functions/learning-lti/tool-jwt-legacy.ts",
    "supabase/functions/learning-lti/authorization-legacy.ts",
    "supabase/functions/learning-lti/deep-link-legacy.ts",
    "supabase/functions/learning-lti/message-legacy.ts",
    "supabase/functions/learning-lti/registration-legacy.ts",
    "supabase/functions/portal-api/legacy-route.ts",
    "supabase/functions/website-enquiries/legacy.ts",
];

pub(super) const LEGACY_PDF_ASSETS: [(&str, &[&str]); 3] = [
    (
        "supabase/functions/course-documents/assets/DejaVuSans.ttf",
        &["6038a160b491e121c1f12c7bccb4a9c8730296e3adc1086a059404ed84b7451c"],
    ),
    (
        "supabase/functions/course-documents/assets/LICENSE-DejaVu.txt",
        &[PDF_LICENSE_HASH],
    ),
    (
        "supabase/functions/course-documents/assets/README.md",
        &[
            "2cb3545d91179ff310c9c27e105bc449869dc3c4aae160df5339f6f7f8b0d6f0",
            "e16b53da19e49441f0cf3246dde06819ce9dc8e7279a433e48a75f673fda29f4",
        ],
    ),
];

pub(super) const LEGACY_DELIVERY_FILES: [&str; 10] = [
    "deploy/hostinger/company-course-webhook/worker.mjs",
    "deploy/hostinger/notification-mail/luminovia-notification-mail.service",
    "deploy/hostinger/notification-mail/luminovia-notification-mail.timer",
    "deploy/hostinger/notification-mail/worker.env.example",
    "deploy/hostinger/notification-mail/worker.py",
    "deploy/hostinger/notification-push/luminovia-notification-push.service",
    "deploy/hostinger/notification-push/luminovia-notification-push.timer",
    "deploy/hostinger/notification-push/provenance.json",
    "deploy/hostinger/notification-push/worker.env.example",
    "deploy/hostinger/notification-push/worker.mjs",
];

pub(super) const LEGACY_RELAY_INPUTS: [&str; 2] = [
    "scripts/mail-relay.py",
    "deploy/hostinger/selfhost/migrate-mail-relay-env.mjs",
];

const REMOTE_ENV_KEYS: [&str; 4] = [
    "LUMINOVIA_CALENDAR_SERVICE_ROLE_KEY",
    "LUMINOVIA_CALENDAR_SUPABASE_URL",
    "SUPABASE_SERVICE_ROLE_KEY",
    "SERVICE_ROLE_KEY",
];

const FORBIDDEN_SYSTEMD_PREFIXES: [&str; 8] = [
    "LUMINOVIA_PORTAL_",
    "LUMINOVIA_MAIL_ADMIN_",
    "LUMINOVIA_INVITE_",
    "LUMINOVIA_LTI_",
    "LUMINOVIA_DOCUMENTS_",
    "LUMINOVIA_UPLOAD_",
    "LUMINOVIA_BRANDING_",
    "LUMINOVIA_DELETIONS_",
];

/// Stable operator error code without leaking subprocess stderr or secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ComposeError {
    code: &'static str,
    runtime_image_pull: bool,
}

impl ComposeError {
    pub(super) const fn new(code: &'static str) -> Self {
        Self {
            code,
            runtime_image_pull: false,
        }
    }

    pub(super) const fn runtime_image_pull_failed() -> Self {
        Self {
            code: "runtime_image_pull_failed",
            runtime_image_pull: true,
        }
    }

    pub(super) const fn code(&self) -> &'static str {
        self.code
    }

    pub(super) const fn is_runtime_image_pull(&self) -> bool {
        self.runtime_image_pull
    }
}

impl fmt::Display for ComposeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code)
    }
}

impl std::error::Error for ComposeError {}

impl From<ComposeError> for &'static str {
    fn from(err: ComposeError) -> Self {
        err.code
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ComposeKind {
    Backend,
    Web,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ComposeProfile {
    pub(super) no_edge: bool,
    pub(super) all_edge_handlers_native: bool,
    pub(super) removal_accounts: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ContainerHealthState {
    pub(super) name: String,
    pub(super) running: bool,
    pub(super) paused: bool,
    pub(super) oom: bool,
    pub(super) restarting: bool,
    pub(super) health: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RetirementTargetInfo {
    pub(super) name: String,
    pub(super) path: PathBuf,
    pub(super) size: u64,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    ctime: i64,
    #[cfg(unix)]
    ctime_nsec: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PlannedCleanup {
    pub(super) original: BTreeMap<String, bool>,
    pub(super) deferred: BTreeMap<String, String>,
    pub(super) retirements: Vec<RetirementTargetInfo>,
}

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

pub(super) fn digest_file(path: &Path) -> Result<String, ComposeError> {
    let mut file =
        File::open(path).map_err(|_| ComposeError::new("unsafe_existing_source_path"))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|_| ComposeError::new("unsafe_existing_source_path"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub(super) fn is_hex_64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg_attr(not(unix), allow(dead_code))]
pub(super) fn is_positive_pid(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty() && matches!(bytes[0], b'1'..=b'9') && bytes.iter().all(|b| b.is_ascii_digit())
}

pub(super) fn is_immutable_image_ref(image: &str) -> bool {
    let Some((repo_and_tag, digest)) = image.split_once("@sha256:") else {
        return false;
    };
    if !is_hex_64(digest) || repo_and_tag.is_empty() {
        return false;
    }
    let valid_repo = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'/' | b'_' | b'-'))
    };
    let valid_tag = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    match repo_and_tag.split_once(':') {
        Some((repo, tag)) => valid_repo(repo) && valid_tag(tag),
        None => valid_repo(repo_and_tag),
    }
}

pub(super) fn is_postgres17_image(image: &str) -> bool {
    let Some(rest) = image.strip_prefix("supabase/postgres:17.") else {
        return false;
    };
    let Some((tag_tail, digest)) = rest.split_once("@sha256:") else {
        return false;
    };
    !tag_tail.is_empty() && !tag_tail.contains('@') && is_hex_64(digest)
}

pub(super) fn allowed_path(name: &str) -> bool {
    if name.is_empty()
        || name.len() > MAX_RELEASE_PATH
        || name.encode_utf16().count() > MAX_RELEASE_PATH
        || name.contains(['\\', '\0'])
        || name.starts_with('/')
    {
        return false;
    }
    let parts: Vec<&str> = name.split('/').collect();
    if parts.iter().any(|p| matches!(*p, "" | "." | "..")) {
        return false;
    }
    if parts
        .iter()
        .any(|p| matches!(*p, "private" | ".local" | ".git" | "node_modules"))
    {
        return false;
    }
    if parts
        .iter()
        .any(|p| p.starts_with(".env") && *p != ".env.example")
    {
        return false;
    }
    if name.starts_with("site/") {
        return !parts.iter().any(|p| p.starts_with(".env"));
    }
    name == "scripts/mail-relay.py"
        || name.starts_with("supabase/functions/")
        || name.starts_with("supabase/migrations/")
        || name.starts_with("deploy/hostinger/")
}

fn valid_env_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    !bytes.is_empty()
        && bytes[0].is_ascii_uppercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_')
}

/// Read simple `KEY=VALUE` environment assignments as data without shell expansion.
pub(super) fn read_environment(
    path: &Path,
    unique_prefixes: &[&str],
) -> Result<BTreeMap<String, String>, ComposeError> {
    let raw =
        fs::read_to_string(path).map_err(|_| ComposeError::new("invalid_private_environment"))?;
    let mut result = BTreeMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, raw_value)) = trimmed.split_once('=') else {
            return Err(ComposeError::new("invalid_private_environment"));
        };
        if !valid_env_key(key) {
            return Err(ComposeError::new("invalid_private_environment"));
        }
        if result.contains_key(key) && unique_prefixes.iter().any(|prefix| key.starts_with(prefix))
        {
            return Err(ComposeError::new("duplicate_native_setting"));
        }
        let mut value = raw_value;
        if value.len() >= 2
            && ((value.starts_with('"') && value.ends_with('"'))
                || (value.starts_with('\'') && value.ends_with('\'')))
        {
            value = &value[1..value.len() - 1];
        }
        if value.bytes().any(|b| b < 32) {
            return Err(ComposeError::new("invalid_private_environment"));
        }
        result.insert(key.to_owned(), value.to_owned());
    }
    Ok(result)
}

pub(super) fn writers(no_edge: bool) -> Vec<&'static str> {
    WRITERS
        .into_iter()
        .filter(|service| !no_edge || *service != "functions")
        .collect()
}

pub(super) fn mail_relay_services(tree: &Path) -> Result<Vec<&'static str>, ComposeError> {
    let path = tree.join("deploy/hostinger/selfhost/compose.yml");
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return Ok(Vec::new());
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
        return Err(ComposeError::new("invalid_native_compose"));
    }
    let content =
        fs::read_to_string(&path).map_err(|_| ComposeError::new("invalid_native_compose"))?;
    let has_relay = content.lines().any(|line| {
        line.strip_prefix("  mail-relay:")
            .is_some_and(|rest| rest.trim().is_empty())
    });
    Ok(if has_relay {
        vec![MAIL_RELAY_SERVICE]
    } else {
        Vec::new()
    })
}

/// Inspect `<tree>/deploy/hostinger/rust/build.json` to determine whether the
/// release tree uses Schema 5 (`native-compose-v1`) without an Edge runtime.
pub(super) fn native_compose_tree(tree: &Path) -> Result<bool, ComposeError> {
    let path = tree.join(NATIVE_PREFIX).join("build.json");
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(ComposeError::new("invalid_native_compose_identity")),
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_BUILD_JSON {
        return Err(ComposeError::new("invalid_native_compose_identity"));
    }
    let bytes =
        fs::read(&path).map_err(|_| ComposeError::new("invalid_native_compose_identity"))?;
    let build: Value = serde_json::from_slice(&bytes)
        .map_err(|_| ComposeError::new("invalid_native_compose_identity"))?;
    let Some(obj) = build.as_object() else {
        return Err(ComposeError::new("invalid_native_compose_identity"));
    };
    let Some(version) = obj.get("schemaVersion").and_then(Value::as_i64) else {
        return Err(ComposeError::new("invalid_native_compose_identity"));
    };
    if (1..=4).contains(&version) && !obj.contains_key("composeOwner") {
        return Ok(false);
    }
    if version != 5 || obj.get("composeOwner").and_then(Value::as_str) != Some("native-compose-v1")
    {
        return Err(ComposeError::new("invalid_native_compose_identity"));
    }
    Ok(true)
}

fn flag_enabled(config: &BTreeMap<String, String>, key: &str) -> bool {
    config.get(key).map(String::as_str) == Some("1")
}

fn native_mail_relay_enabled(config: &BTreeMap<String, String>) -> Result<bool, ComposeError> {
    match config.get("PORTAL_RUST_MAIL_WORKER").map(String::as_str) {
        None | Some("0") => Ok(false),
        Some("1") if flag_enabled(config, "PORTAL_RUST_RUNTIME") => Ok(true),
        _ => Err(ComposeError::new("invalid_native_mail_flag")),
    }
}

fn native_database_socket_enabled(config: &BTreeMap<String, String>) -> Result<bool, ComposeError> {
    match config.get("PORTAL_RUST_DB_SOCKET").map(String::as_str) {
        None | Some("0") => Ok(false),
        Some("1") if flag_enabled(config, "PORTAL_RUST_RUNTIME") => Ok(true),
        _ => Err(ComposeError::new("invalid_native_database_socket_flag")),
    }
}

/// Build the validated `docker compose` argument list for the known backend or web project.
pub(super) fn compose_command_args(
    private_dir: &Path,
    tree: &Path,
    kind: ComposeKind,
    profile: &ComposeProfile,
    base_database: bool,
    arguments: &[&str],
) -> Result<(PathBuf, PathBuf, Vec<String>), ComposeError> {
    let directory = match kind {
        ComposeKind::Backend => tree.join("deploy/hostinger/selfhost"),
        ComposeKind::Web => tree.join("deploy/hostinger"),
    };
    let env_file = private_dir.join(match kind {
        ComposeKind::Backend => "selfhost.env",
        ComposeKind::Web => "web.env",
    });
    let mut compose_args = vec![
        "compose".to_owned(),
        "--project-directory".to_owned(),
        directory.to_string_lossy().into_owned(),
        "--env-file".to_owned(),
        env_file.to_string_lossy().into_owned(),
        "-f".to_owned(),
        directory.join("compose.yml").to_string_lossy().into_owned(),
    ];

    if kind == ComposeKind::Backend && env_file.is_file() {
        let config = read_environment(&env_file, &[])?;
        let edge_free = native_compose_tree(tree)?;
        if edge_free && !(profile.no_edge && profile.all_edge_handlers_native) {
            return Err(ComposeError::new("native_compose_handoff_required"));
        }
        let any_edge_worker = EDGE_WORKERS.iter().any(|family| {
            let key = format!("PORTAL_RUST_{}_WORKER", family.to_ascii_uppercase());
            flag_enabled(&config, &key)
        });
        let finance_dir = tree.join("deploy/hostinger/finance");
        if !edge_free
            && flag_enabled(&config, "PORTAL_RUST_RUNTIME")
            && (flag_enabled(&config, "PORTAL_RUST_EDGE_USERS") || any_edge_worker)
        {
            compose_args.push("-f".to_owned());
            compose_args.push(
                finance_dir
                    .join("native-compose.yml")
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        if profile.removal_accounts || flag_enabled(&config, "PORTAL_RUST_REMOVAL_ACCOUNT") {
            compose_args.push("-f".to_owned());
            compose_args.push(
                finance_dir
                    .join("native-removal-auth.yml")
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        if native_mail_relay_enabled(&config)? {
            compose_args.push("-f".to_owned());
            compose_args.push(
                finance_dir
                    .join("native-mail.yml")
                    .to_string_lossy()
                    .into_owned(),
            );
            if flag_enabled(&config, "PORTAL_RUST_MAIL_ADMIN_INGRESS") {
                compose_args.push("-f".to_owned());
                compose_args.push(
                    finance_dir
                        .join("native-mail-admin.yml")
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
        if profile.no_edge {
            compose_args.push("-f".to_owned());
            compose_args.push(
                directory
                    .join("compose.native.yml")
                    .to_string_lossy()
                    .into_owned(),
            );
            if !edge_free && arguments.first().copied() == Some("config") {
                compose_args.push("--profile".to_owned());
                compose_args.push("deno".to_owned());
            }
        }
        if native_database_socket_enabled(&config)? && !base_database {
            compose_args.push("-f".to_owned());
            compose_args.push(
                finance_dir
                    .join("native-database.yml")
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }

    for arg in arguments {
        compose_args.push((*arg).to_owned());
    }
    Ok((directory, env_file, compose_args))
}

async fn read_bounded<R: tokio::io::AsyncRead + Unpin>(
    mut reader: R,
    limit: usize,
    error_code: &'static str,
) -> Result<Vec<u8>, ComposeError> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = reader
            .read(&mut buf)
            .await
            .map_err(|_| ComposeError::new(error_code))?;
        if n == 0 {
            return Ok(out);
        }
        if out.len().saturating_add(n) > limit {
            return Err(ComposeError::new(error_code));
        }
        out.extend_from_slice(&buf[..n]);
    }
}

pub(super) async fn run_command(
    program: &str,
    args: &[&str],
    stdin_data: Option<&[u8]>,
    timeout_secs: u64,
    error_code: &'static str,
) -> Result<Vec<u8>, ComposeError> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .env_clear()
        .envs([
            ("PATH", "/usr/sbin:/usr/bin:/sbin:/bin"),
            ("HOME", "/root"),
            ("LC_ALL", "C"),
        ])
        .kill_on_drop(true)
        .stdin(if stdin_data.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let mut child = cmd.spawn().map_err(|_| ComposeError::new(error_code))?;
    let writer = child.stdin.take();
    let reader = child
        .stdout
        .take()
        .ok_or_else(|| ComposeError::new(error_code))?;

    let send = async move {
        if let Some(mut stdin) = writer {
            if let Some(bytes) = stdin_data {
                stdin
                    .write_all(bytes)
                    .await
                    .map_err(|_| ComposeError::new(error_code))?;
            }
            drop(stdin);
        }
        Ok::<(), ComposeError>(())
    };

    let result = timeout(Duration::from_secs(timeout_secs), async {
        let (_, output) =
            tokio::try_join!(send, read_bounded(reader, MAX_COMMAND_OUTPUT, error_code))?;
        let status = child
            .wait()
            .await
            .map_err(|_| ComposeError::new(error_code))?;
        if !status.success() {
            return Err(ComposeError::new(error_code));
        }
        Ok(output)
    })
    .await
    .unwrap_or_else(|_| Err(ComposeError::new(error_code)));

    if result.is_err() {
        let _ = child.kill().await;
    }
    result
}

pub(super) async fn run_compose(
    private_dir: &Path,
    tree: &Path,
    kind: ComposeKind,
    profile: &ComposeProfile,
    base_database: bool,
    arguments: &[&str],
) -> Result<Vec<u8>, ComposeError> {
    let (_dir, _env, full_args) =
        compose_command_args(private_dir, tree, kind, profile, base_database, arguments)?;
    let arg_refs: Vec<&str> = full_args.iter().map(String::as_str).collect();
    run_command(
        "/usr/bin/docker",
        &arg_refs,
        None,
        COMPOSE_TIMEOUT_SECS,
        "subprocess_docker_failed",
    )
    .await
}

pub(super) async fn detach_removal_auth(
    private_dir: &Path,
    source_tree: &Path,
    profile: &ComposeProfile,
) -> Result<(), ComposeError> {
    if profile.removal_accounts {
        run_compose(
            private_dir,
            source_tree,
            ComposeKind::Backend,
            profile,
            false,
            &["rm", "--force", "--stop", REMOVAL_AUTH_SERVICE],
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn stop_writers(
    private_dir: &Path,
    source_tree: &Path,
    profile: &ComposeProfile,
    previous_relay: &[&str],
) -> Result<(), ComposeError> {
    let active_writers = writers(profile.no_edge);
    let mut args = Vec::with_capacity(1 + active_writers.len() + previous_relay.len());
    args.push("stop");
    args.extend(active_writers);
    args.extend_from_slice(previous_relay);
    run_compose(
        private_dir,
        source_tree,
        ComposeKind::Backend,
        profile,
        false,
        &args,
    )
    .await?;
    Ok(())
}

pub(super) async fn reconcile_base_services(
    private_dir: &Path,
    source_tree: &Path,
    profile: &ComposeProfile,
    force_recreate: bool,
) -> Result<(), ComposeError> {
    let mut args = vec!["up", "-d", "--wait"];
    if force_recreate {
        args.push("--force-recreate");
    }
    args.extend(["db", "mailpit"]);
    run_compose(
        private_dir,
        source_tree,
        ComposeKind::Backend,
        profile,
        false,
        &args,
    )
    .await?;
    Ok(())
}

pub(super) async fn start_writers(
    private_dir: &Path,
    source_tree: &Path,
    profile: &ComposeProfile,
) -> Result<(), ComposeError> {
    let relay = mail_relay_services(source_tree)?;
    let active_writers = writers(profile.no_edge);
    let mut args = Vec::with_capacity(5 + relay.len() + active_writers.len());
    args.extend(["up", "-d", "--wait", "--force-recreate", "--no-deps"]);
    args.extend(relay);
    args.extend(active_writers);
    run_compose(
        private_dir,
        source_tree,
        ComposeKind::Backend,
        profile,
        false,
        &args,
    )
    .await?;

    if profile.removal_accounts {
        run_compose(
            private_dir,
            source_tree,
            ComposeKind::Backend,
            profile,
            false,
            &[
                "up",
                "-d",
                "--wait",
                "--force-recreate",
                "--no-deps",
                REMOVAL_AUTH_SERVICE,
            ],
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn activate_web(
    private_dir: &Path,
    source_tree: &Path,
    profile: &ComposeProfile,
    recreate: bool,
) -> Result<(), ComposeError> {
    let mut args = vec!["up", "-d", "--remove-orphans", "--wait"];
    if recreate {
        args.extend(["--force-recreate", "--no-deps"]);
    }
    args.push("web");
    run_compose(
        private_dir,
        source_tree,
        ComposeKind::Web,
        profile,
        false,
        &args,
    )
    .await?;
    Ok(())
}

pub(super) async fn remove_mail_relay(
    private_dir: &Path,
    source_tree: &Path,
    profile: &ComposeProfile,
) -> Result<(), ComposeError> {
    run_compose(
        private_dir,
        source_tree,
        ComposeKind::Backend,
        profile,
        false,
        &["rm", "--force", "--stop", MAIL_RELAY_SERVICE],
    )
    .await?;
    Ok(())
}

pub(super) async fn pull_runtime_images(
    private_dir: &Path,
    tree: &Path,
    profile: &ComposeProfile,
) -> Result<(), ComposeError> {
    for kind in [ComposeKind::Backend, ComposeKind::Web] {
        run_compose(
            private_dir,
            tree,
            kind,
            profile,
            false,
            &["pull", "--quiet"],
        )
        .await
        .map_err(|_| ComposeError::runtime_image_pull_failed())?;
    }
    Ok(())
}

pub(super) fn extract_rendered_images(
    compose_config_json: &[u8],
) -> Result<BTreeMap<String, String>, ComposeError> {
    let config: Value = serde_json::from_slice(compose_config_json)
        .map_err(|_| ComposeError::new("runtime_images_must_be_immutable"))?;
    let Some(services) = config.get("services").and_then(Value::as_object) else {
        return Err(ComposeError::new("runtime_images_must_be_immutable"));
    };
    let mut images = BTreeMap::new();
    for (service, settings) in services {
        let image = settings
            .get("image")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !is_immutable_image_ref(image) || images.contains_key(service) {
            return Err(ComposeError::new("runtime_images_must_be_immutable"));
        }
        images.insert(service.clone(), image.to_owned());
    }
    Ok(images)
}

pub(super) fn validate_rendered_images(
    declared: &BTreeMap<String, String>,
    candidate: &BTreeMap<String, String>,
    installed: &BTreeMap<String, String>,
    reviewed: bool,
    removal_accounts: bool,
) -> Result<(bool, bool, Vec<String>), ComposeError> {
    let mut expected = declared.clone();
    if removal_accounts {
        if declared.contains_key(REMOVAL_AUTH_SERVICE) {
            return Err(ComposeError::new("native_only_configuration_mismatch"));
        }
        let gw_image = declared
            .get("api-gw")
            .ok_or_else(|| ComposeError::new("native_only_configuration_mismatch"))?;
        expected.insert(REMOVAL_AUTH_SERVICE.to_owned(), gw_image.clone());
    }
    if candidate != &expected {
        return Err(ComposeError::new("runtime_image_manifest_mismatch"));
    }
    let db_image = candidate.get("db").map(String::as_str).unwrap_or_default();
    if !is_postgres17_image(db_image) {
        return Err(ComposeError::new(
            "postgres_major_requires_manual_migration",
        ));
    }
    if candidate != installed && !reviewed {
        return Err(ComposeError::new("runtime_change_requires_reviewed_bundle"));
    }
    let mut keys: BTreeSet<&str> = installed.keys().map(String::as_str).collect();
    keys.extend(candidate.keys().map(String::as_str));
    let delta: Vec<String> = keys
        .into_iter()
        .filter(|name| installed.get(*name) != candidate.get(*name))
        .map(str::to_owned)
        .collect();
    let changed = !delta.is_empty();
    let db_changed = delta.iter().any(|name| name == "db");
    Ok((changed, db_changed, delta))
}

pub(super) fn expected_container_names(no_edge: bool, has_mail_relay: bool) -> Vec<String> {
    let mut names: Vec<String> = writers(no_edge)
        .into_iter()
        .chain(has_mail_relay.then_some(MAIL_RELAY_SERVICE))
        .chain(["db", "mailpit"])
        .map(|service| format!("{BACKEND_PROJECT}-{service}-1"))
        .collect();
    names.push(WEB_CONTAINER.to_owned());
    names
}

pub(super) fn parse_container_facts_lines(
    output: &[u8],
    no_edge: bool,
    has_mail_relay: bool,
) -> Result<Vec<ContainerHealthState>, ComposeError> {
    if output.len() > MAX_CONTAINER_INSPECT {
        return Err(ComposeError::new("runtime_container_health_failed"));
    }
    let expected_count = expected_container_names(no_edge, has_mail_relay).len();
    let text = std::str::from_utf8(output)
        .map_err(|_| ComposeError::new("runtime_container_health_failed"))?;
    let mut states = Vec::with_capacity(expected_count);
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let state: ContainerHealthState = serde_json::from_str(line)
            .map_err(|_| ComposeError::new("runtime_container_health_failed"))?;
        states.push(state);
    }
    Ok(states)
}

pub(super) fn validate_container_states(
    states: &[ContainerHealthState],
    no_edge: bool,
    has_mail_relay: bool,
) -> Result<(), ComposeError> {
    let mut expected: BTreeSet<String> = expected_container_names(no_edge, has_mail_relay)
        .into_iter()
        .map(|name| format!("/{name}"))
        .collect();
    for state in states {
        let normalized = if state.name.starts_with('/') {
            state.name.as_str()
        } else {
            return Err(ComposeError::new("runtime_container_health_failed"));
        };
        let is_web = normalized == format!("/{WEB_CONTAINER}");
        if !expected.remove(normalized)
            || !state.running
            || state.paused
            || state.oom
            || state.restarting
            || !(state.health == "healthy" || (is_web && state.health.is_empty()))
        {
            return Err(ComposeError::new("runtime_container_health_failed"));
        }
    }
    if !expected.is_empty() {
        return Err(ComposeError::new("runtime_container_health_failed"));
    }
    Ok(())
}

pub(super) async fn inspect_container_facts(
    no_edge: bool,
    has_mail_relay: bool,
) -> Result<Vec<ContainerHealthState>, ComposeError> {
    let names = expected_container_names(no_edge, has_mail_relay);
    let template = r#"{"name":{{json .Name}},"running":{{.State.Running}},"paused":{{.State.Paused}},"oom":{{.State.OOMKilled}},"restarting":{{.State.Restarting}},"health":{{with .State.Health}}{{json .Status}}{{else}}""{{end}}}"#;
    let mut args = vec!["inspect", "--type", "container", "--format", template];
    args.extend(names.iter().map(String::as_str));
    let output = run_command(
        "/usr/bin/docker",
        &args,
        None,
        30,
        "runtime_container_health_failed",
    )
    .await?;
    parse_container_facts_lines(&output, no_edge, has_mail_relay)
}

pub(super) fn parse_private_gateway_ip(networks_json: &[u8]) -> Result<Ipv4Addr, ComposeError> {
    let value: Value = serde_json::from_slice(networks_json)
        .map_err(|_| ComposeError::new("unsafe_private_gateway_address"))?;
    let address = value
        .get("luminovia-portal-backend")
        .and_then(|net| net.get("IPAddress"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let parsed: Ipv4Addr = address
        .parse()
        .map_err(|_| ComposeError::new("unsafe_private_gateway_address"))?;
    if !parsed.is_private() {
        return Err(ComposeError::new("unsafe_private_gateway_address"));
    }
    Ok(parsed)
}

pub(super) async fn resolve_private_gateway_url() -> Result<String, ComposeError> {
    let output = run_command(
        "/usr/bin/docker",
        &[
            "inspect",
            "--format",
            "{{json .NetworkSettings.Networks}}",
            API_GW_CONTAINER,
        ],
        None,
        15,
        "unsafe_private_gateway_address",
    )
    .await?;
    let ip = parse_private_gateway_ip(&output)?;
    Ok(format!("http://{ip}:8000"))
}

pub(super) fn validate_jwks_payload(body: &[u8]) -> Result<(), ComposeError> {
    if body.len() > MAX_JWKS_BYTES {
        return Err(ComposeError::new("public_api_health_failed"));
    }
    let data: Value = serde_json::from_slice(body)
        .map_err(|_| ComposeError::new("private_signing_material_in_public_jwks"))?;
    let Some(keys) = data.get("keys").and_then(Value::as_array) else {
        return Err(ComposeError::new("private_signing_material_in_public_jwks"));
    };
    if keys.is_empty() {
        return Err(ComposeError::new("private_signing_material_in_public_jwks"));
    }
    for key in keys {
        let Some(obj) = key.as_object() else {
            return Err(ComposeError::new("private_signing_material_in_public_jwks"));
        };
        let kty = obj.get("kty").and_then(Value::as_str).unwrap_or_default();
        if !matches!(kty, "EC" | "RSA" | "OKP") {
            return Err(ComposeError::new("private_signing_material_in_public_jwks"));
        }
        if ["d", "k", "p", "q", "dp", "dq", "qi", "oth"]
            .iter()
            .any(|field| obj.contains_key(*field))
        {
            return Err(ComposeError::new("private_signing_material_in_public_jwks"));
        }
    }
    Ok(())
}

pub(super) fn validate_capabilities_payload(body: &[u8]) -> Result<(), ComposeError> {
    if body.len() > MAX_CAPABILITIES_BYTES {
        return Err(ComposeError::new("public_rest_health_failed"));
    }
    let data: Value =
        serde_json::from_slice(body).map_err(|_| ComposeError::new("public_rest_health_failed"))?;
    let Some(obj) = data.as_object() else {
        return Err(ComposeError::new("public_rest_health_failed"));
    };
    if obj.get("edition").and_then(Value::as_str) != Some("internal")
        || obj.get("licence_status").and_then(Value::as_str) != Some("not-required")
    {
        return Err(ComposeError::new("public_rest_health_failed"));
    }
    Ok(())
}

async fn http_get_bounded(
    client: &reqwest::Client,
    url: &str,
    apikey: Option<&str>,
    accept_json: bool,
    limit: usize,
    error_code: &'static str,
) -> Result<Vec<u8>, ComposeError> {
    let mut request = client
        .get(url)
        .header(reqwest::header::CACHE_CONTROL, "no-cache");
    if let Some(key) = apikey {
        request = request.header("apikey", key);
    }
    if accept_json {
        request = request.header(reqwest::header::ACCEPT, "application/json");
    }
    let mut response = request
        .send()
        .await
        .map_err(|_| ComposeError::new(error_code))?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(ComposeError::new(error_code));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| ComposeError::new(error_code))?
    {
        if body.len().saturating_add(chunk.len()) > limit {
            return Err(ComposeError::new(error_code));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn check_release_health(
    api_public_url: &str,
    publishable_key: &str,
    portal_app_origin: &str,
    rust_runtime: bool,
    private_api: bool,
    no_edge: bool,
    has_mail_relay: bool,
    expected_index: Option<&[u8]>,
) -> Result<(), ComposeError> {
    let states = inspect_container_facts(no_edge, has_mail_relay).await?;
    validate_container_states(&states, no_edge, has_mail_relay)?;

    let api_base = if private_api {
        resolve_private_gateway_url().await?
    } else {
        api_public_url.trim_end_matches('/').to_owned()
    };

    let client = reqwest::Client::builder()
        .use_native_tls()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| ComposeError::new("public_api_health_failed"))?;

    let auth_health_url = format!("{api_base}/auth/v1/health");
    http_get_bounded(
        &client,
        &auth_health_url,
        Some(publishable_key),
        false,
        MAX_JWKS_BYTES,
        "public_api_health_failed",
    )
    .await?;

    let jwks_url = format!("{api_base}/auth/v1/.well-known/jwks.json");
    let jwks_body = http_get_bounded(
        &client,
        &jwks_url,
        Some(publishable_key),
        false,
        MAX_JWKS_BYTES,
        "public_api_health_failed",
    )
    .await?;
    validate_jwks_payload(&jwks_body)?;

    let capabilities_base = if private_api && rust_runtime {
        "http://127.0.0.1:18765"
    } else {
        api_base.as_str()
    };
    let rest_client = reqwest::Client::builder()
        .use_native_tls()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| ComposeError::new("public_rest_health_failed"))?;
    let capabilities_url = format!("{capabilities_base}/rest/v1/rpc/installation_capabilities");
    let cap_body = http_get_bounded(
        &rest_client,
        &capabilities_url,
        Some(publishable_key),
        true,
        MAX_CAPABILITIES_BYTES,
        "public_rest_health_failed",
    )
    .await?;
    validate_capabilities_payload(&cap_body)?;

    if let Some(expected) = expected_index {
        let index_body = http_get_bounded(
            &client,
            portal_app_origin,
            None,
            false,
            MAX_FILE as usize,
            "static_release_health_failed",
        )
        .await?;
        if index_body != expected {
            return Err(ComposeError::new("static_release_health_failed"));
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Systemd worker/unit reload & status verification
// ---------------------------------------------------------------------------

pub(super) async fn os_updates_busy() -> Result<bool, ComposeError> {
    let out = show_unit_property("apt-daily-upgrade.service", "ActiveState").await?;
    Ok(matches!(
        out.as_str(),
        "activating" | "active" | "reloading" | "deactivating"
    ))
}

pub(super) async fn daemon_reload() -> Result<(), ComposeError> {
    run_command(
        "/usr/bin/systemctl",
        &["daemon-reload"],
        None,
        30,
        "subprocess_systemctl_failed",
    )
    .await?;
    Ok(())
}

pub(super) async fn show_unit_property(unit: &str, property: &str) -> Result<String, ComposeError> {
    let prop_arg = format!("--property={property}");
    let out = run_command(
        "/usr/bin/systemctl",
        &["show", unit, &prop_arg, "--value"],
        None,
        SYSTEMCTL_TIMEOUT_SECS,
        "subprocess_systemctl_failed",
    )
    .await?;
    let text =
        String::from_utf8(out).map_err(|_| ComposeError::new("subprocess_systemctl_failed"))?;
    Ok(text.trim().to_owned())
}

pub(super) async fn show_unit_properties(
    unit: &str,
    properties: &[&str],
) -> Result<Vec<u8>, ComposeError> {
    let joined = format!("--property={}", properties.join(","));
    run_command(
        "/usr/bin/systemctl",
        &["show", "--all", &joined, unit],
        None,
        SYSTEMCTL_TIMEOUT_SECS,
        "subprocess_systemctl_failed",
    )
    .await
}

pub(super) async fn is_unit_active(unit: &str) -> Result<bool, ComposeError> {
    match run_command(
        "/usr/bin/systemctl",
        &["is-active", "--quiet", unit],
        None,
        SYSTEMCTL_TIMEOUT_SECS,
        "subprocess_systemctl_failed",
    )
    .await
    {
        Ok(_) => Ok(true),
        Err(_) => Ok(false),
    }
}

pub(super) async fn require_units_active(units: &[&str]) -> Result<(), ComposeError> {
    for unit in units {
        run_command(
            "/usr/bin/systemctl",
            &["is-active", "--quiet", unit],
            None,
            SYSTEMCTL_TIMEOUT_SECS,
            "subprocess_systemctl_failed",
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn start_units(units: &[&str], timeout_secs: u64) -> Result<(), ComposeError> {
    if units.is_empty() {
        return Ok(());
    }
    let mut args = Vec::with_capacity(1 + units.len());
    args.push("start");
    args.extend_from_slice(units);
    run_command(
        "/usr/bin/systemctl",
        &args,
        None,
        timeout_secs,
        "subprocess_systemctl_failed",
    )
    .await?;
    Ok(())
}

pub(super) async fn stop_units(units: &[&str], timeout_secs: u64) -> Result<(), ComposeError> {
    if units.is_empty() {
        return Ok(());
    }
    let mut args = Vec::with_capacity(1 + units.len());
    args.push("stop");
    args.extend_from_slice(units);
    run_command(
        "/usr/bin/systemctl",
        &args,
        None,
        timeout_secs,
        "subprocess_systemctl_failed",
    )
    .await?;
    Ok(())
}

pub(super) fn validate_legacy_delivery_unit_state(
    active_state: &str,
    unit_file_state: &str,
    old_worker: &str,
) -> Result<(), ComposeError> {
    if active_state != "inactive"
        || !matches!(unit_file_state, "" | "disabled" | "masked" | "static")
    {
        return Err(ComposeError::new(match old_worker {
            "mail" => "legacy_mail_delivery_not_drained",
            "push" => "legacy_push_delivery_not_drained",
            _ => "legacy_delivery_not_drained",
        }));
    }
    Ok(())
}

pub(super) fn validate_systemd_unit_file(
    path: &Path,
    expected_sha256: Option<&str>,
    error_code: &'static str,
) -> Result<String, ComposeError> {
    let info = fs::symlink_metadata(path).map_err(|_| ComposeError::new(error_code))?;
    if info.file_type().is_symlink() || !info.is_file() {
        return Err(ComposeError::new(error_code));
    }
    #[cfg(unix)]
    if info.uid() != 0 || (info.mode() & 0o022) != 0 {
        return Err(ComposeError::new(error_code));
    }
    let actual = digest_file(path).map_err(|_| ComposeError::new(error_code))?;
    if let Some(expected) = expected_sha256
        && actual != expected
    {
        return Err(ComposeError::new(error_code));
    }
    Ok(actual)
}

pub(super) async fn verify_unit_properties(
    unit: &str,
    expected: &[(&str, &str)],
    error_code: &'static str,
) -> Result<(), ComposeError> {
    for (key, value) in expected {
        let actual = show_unit_property(unit, key)
            .await
            .map_err(|_| ComposeError::new(error_code))?;
        if actual != *value {
            return Err(ComposeError::new(error_code));
        }
    }
    Ok(())
}

pub(super) async fn verify_delivery_units(
    stage: &Path,
    deliveries: &[&str],
) -> Result<BTreeMap<PathBuf, String>, ComposeError> {
    let systemd_root = Path::new("/etc/systemd/system");
    let source_root = stage.join("deploy/hostinger/finance");
    let mut verified_files = BTreeMap::new();
    let mut sorted: Vec<&str> = deliveries.to_vec();
    sorted.sort_unstable();

    for name in sorted {
        let unit = format!("luminovia-{name}.service");
        let dropin = format!("{unit}.d/managed-runtime.conf");
        let mut files = vec![unit.clone(), dropin.clone()];
        if matches!(name, "notices" | "push") {
            files.push(format!("luminovia-{name}.timer"));
            let old_worker = if name == "notices" { "mail" } else { "push" };
            for ext in ["timer", "service"] {
                let legacy = format!("luminovia-notification-{old_worker}.{ext}");
                let state = show_unit_property(&legacy, "ActiveState").await?;
                let policy = show_unit_property(&legacy, "UnitFileState").await?;
                validate_legacy_delivery_unit_state(&state, &policy, old_worker)?;
            }
        }
        for filename in &files {
            let installed = systemd_root.join(filename);
            let staged = source_root.join(filename);
            let staged_hash = digest_file(&staged)
                .map_err(|_| ComposeError::new("native_delivery_unit_mismatch"))?;
            let actual = validate_systemd_unit_file(
                &installed,
                Some(&staged_hash),
                "native_delivery_unit_mismatch",
            )?;
            verified_files.insert(installed, actual);
        }
        for service in files
            .iter()
            .filter(|u| u.ends_with(".service") || u.ends_with(".timer"))
        {
            let fragment = systemd_root.join(service).to_string_lossy().into_owned();
            let dropin_path = if service == &unit {
                systemd_root.join(&dropin).to_string_lossy().into_owned()
            } else {
                String::new()
            };
            verify_unit_properties(
                service,
                &[
                    ("FragmentPath", &fragment),
                    ("DropInPaths", &dropin_path),
                    ("NeedDaemonReload", "no"),
                ],
                "native_delivery_unit_mismatch",
            )
            .await?;
        }
    }
    Ok(verified_files)
}

pub(super) async fn verify_proxy_units(
    stage: &Path,
    manifest_hashes: &BTreeMap<String, String>,
    units: &[&str],
    account_create_ingress: bool,
) -> Result<BTreeMap<PathBuf, String>, ComposeError> {
    let systemd_root = Path::new("/etc/systemd/system");
    let mut verified_files = BTreeMap::new();

    for &unit in units {
        let manifest_path = format!("deploy/hostinger/finance/{unit}");
        let expected_hash = manifest_hashes
            .get(&manifest_path)
            .map(String::as_str)
            .ok_or_else(|| ComposeError::new("native_proxy_unit_mismatch"))?;
        let installed = systemd_root.join(unit);
        let staged = stage.join(&manifest_path);
        validate_systemd_unit_file(
            &installed,
            Some(expected_hash),
            "native_proxy_unit_mismatch",
        )?;
        validate_systemd_unit_file(&staged, Some(expected_hash), "native_proxy_unit_mismatch")?;
        verified_files.insert(installed.clone(), expected_hash.to_owned());

        let installed_str = installed.to_string_lossy().into_owned();
        if matches!(
            unit,
            LOGIN_DROPIN
                | MAIL_ADMIN_DROPIN
                | LTI_DROPIN
                | DOCUMENTS_DROPIN
                | BRANDING_DROPIN
                | INVITE_CREATION_DROPIN
        ) {
            let target_unit = match unit {
                MAIL_ADMIN_DROPIN => NATIVE_API_UNIT,
                LTI_DROPIN => "luminovia-worker@launch.service",
                DOCUMENTS_DROPIN => "luminovia-worker@files.service",
                BRANDING_DROPIN => "luminovia-worker@platform.service",
                INVITE_CREATION_DROPIN => INVITE_HTTP_UNIT,
                _ => "luminovia-worker@entry.service",
            };
            verify_unit_properties(
                target_unit,
                &[("DropInPaths", &installed_str), ("NeedDaemonReload", "no")],
                "native_proxy_unit_mismatch",
            )
            .await?;
        } else {
            let dropin = if unit == INVITE_HTTP_UNIT && account_create_ingress {
                systemd_root
                    .join(INVITE_CREATION_DROPIN)
                    .to_string_lossy()
                    .into_owned()
            } else {
                String::new()
            };
            verify_unit_properties(
                unit,
                &[
                    ("FragmentPath", &installed_str),
                    ("DropInPaths", &dropin),
                    ("NeedDaemonReload", "no"),
                ],
                "native_proxy_unit_mismatch",
            )
            .await?;
        }
    }
    Ok(verified_files)
}

pub(super) fn expected_unit_binary(source_root: &Path, unit: &str) -> Option<PathBuf> {
    if unit == WEBHOOK_UNIT {
        return Some(source_root.join(WEBHOOK_BIN));
    }
    if unit == WEBSITE_ENQUIRY_UNIT {
        return Some(source_root.join(WEBSITE_ENQUIRY_BIN));
    }
    if unit == INVITE_HTTP_UNIT || unit == DELETIONS_HTTP_UNIT {
        return Some(source_root.join(NATIVE_PREFIX).join("luminovia-worker"));
    }
    if unit == NATIVE_API_UNIT {
        return Some(source_root.join(NATIVE_PREFIX).join("luminovia-api"));
    }
    if unit.starts_with("luminovia-worker@") && unit.ends_with(".service") {
        return Some(source_root.join(NATIVE_PREFIX).join("luminovia-worker"));
    }
    None
}

pub(super) fn parse_proc_environ(
    raw: &[u8],
    expected: &BTreeMap<String, String>,
    allowed_http_var: Option<&str>,
) -> Result<(), ComposeError> {
    if raw.len() > MAX_PROC_ENVIRON || !raw.ends_with(b"\0") {
        return Err(ComposeError::new("native_only_configuration_mismatch"));
    }
    let mut actual = BTreeMap::new();
    for entry in raw.split(|&b| b == 0) {
        if entry.is_empty() {
            continue;
        }
        let Some(pos) = entry.iter().position(|&b| b == b'=') else {
            continue;
        };
        let name = std::str::from_utf8(&entry[..pos])
            .map_err(|_| ComposeError::new("native_only_configuration_mismatch"))?;
        let value = std::str::from_utf8(&entry[pos + 1..])
            .map_err(|_| ComposeError::new("native_only_configuration_mismatch"))?;

        if REMOTE_ENV_KEYS.contains(&name)
            || (name.starts_with("LUMINOVIA_REMOVAL_") && !expected.contains_key(name))
            || matches!(name, "LTI_PLATFORM_ISSUER" | "LTI_PLATFORM_RSA_PRIVATE_JWK")
            || (allowed_http_var.is_some_and(|key| name == key) && !expected.contains_key(name))
            || (name.starts_with("LUMINOVIA_LOGIN_") && !expected.contains_key(name))
            || (FORBIDDEN_SYSTEMD_PREFIXES
                .iter()
                .any(|prefix| name.starts_with(prefix))
                && !expected.contains_key(name))
        {
            return Err(ComposeError::new("native_only_configuration_mismatch"));
        }

        if expected.contains_key(name) && actual.insert(name.to_owned(), value.to_owned()).is_some()
        {
            return Err(ComposeError::new("native_only_configuration_mismatch"));
        }
    }
    if &actual != expected {
        return Err(ComposeError::new("native_only_configuration_mismatch"));
    }
    Ok(())
}

#[cfg(unix)]
fn same_file_identity(a: &Path, b: &Path) -> Result<bool, ComposeError> {
    let ma = fs::metadata(a).map_err(|_| ComposeError::new("native_service_binary_mismatch"))?;
    let mb = fs::metadata(b).map_err(|_| ComposeError::new("native_service_binary_mismatch"))?;
    Ok(ma.dev() == mb.dev() && ma.ino() == mb.ino())
}

#[cfg(unix)]
pub(super) async fn verify_process_binary_and_env(
    unit: &str,
    expected_binary: &Path,
    expected_env: Option<&BTreeMap<String, String>>,
    allowed_http_var: Option<&str>,
) -> Result<u32, ComposeError> {
    let pid_text = show_unit_property(unit, "MainPID").await?;
    if !is_positive_pid(&pid_text) {
        return Err(ComposeError::new("native_service_binary_mismatch"));
    }
    let pid: u32 = pid_text
        .parse()
        .map_err(|_| ComposeError::new("native_service_binary_mismatch"))?;
    let proc_exe = PathBuf::from(format!("/proc/{pid}/exe"));
    if !same_file_identity(expected_binary, &proc_exe)? {
        return Err(ComposeError::new("native_service_binary_mismatch"));
    }
    if let Some(expected) = expected_env {
        let proc_env = PathBuf::from(format!("/proc/{pid}/environ"));
        let mut file = File::open(&proc_env)
            .map_err(|_| ComposeError::new("native_only_service_unavailable"))?;
        let mut raw = Vec::new();
        file.take((MAX_PROC_ENVIRON + 1) as u64)
            .read_to_end(&mut raw)
            .map_err(|_| ComposeError::new("native_only_service_unavailable"))?;
        parse_proc_environ(&raw, expected, allowed_http_var)?;
    }
    Ok(pid)
}

#[cfg(not(unix))]
pub(super) async fn verify_process_binary_and_env(
    _unit: &str,
    _expected_binary: &Path,
    _expected_env: Option<&BTreeMap<String, String>>,
    _allowed_http_var: Option<&str>,
) -> Result<u32, ComposeError> {
    Err(ComposeError::new("unsupported_native_host"))
}

#[cfg(unix)]
pub(super) fn verify_socket_metadata(
    path: &Path,
    expected_uid: u32,
    expected_gid: u32,
    expected_mode: u32,
    error_code: &'static str,
) -> Result<(), ComposeError> {
    let info = fs::symlink_metadata(path).map_err(|_| ComposeError::new(error_code))?;
    if info.file_type().is_symlink()
        || !info.file_type().is_socket()
        || info.nlink() != 1
        || info.uid() != expected_uid
        || info.gid() != expected_gid
        || (info.mode() & 0o777) != expected_mode
    {
        return Err(ComposeError::new(error_code));
    }
    Ok(())
}

#[cfg(not(unix))]
pub(super) fn verify_socket_metadata(
    _path: &Path,
    _expected_uid: u32,
    _expected_gid: u32,
    _expected_mode: u32,
    error_code: &'static str,
) -> Result<(), ComposeError> {
    Err(ComposeError::new(error_code))
}

#[cfg(unix)]
pub(super) fn is_non_symlink_socket(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|info| !info.file_type().is_symlink() && info.file_type().is_socket())
}

#[cfg(not(unix))]
pub(super) fn is_non_symlink_socket(_path: &Path) -> bool {
    false
}

#[cfg(unix)]
pub(super) async fn verify_removal_peer_pid(
    socket_path: &Path,
    expected_pid: u32,
) -> Result<(), ComposeError> {
    let stream = timeout(Duration::from_secs(2), UnixStream::connect(socket_path))
        .await
        .map_err(|_| ComposeError::new("native_removal_not_ready"))?
        .map_err(|_| ComposeError::new("native_removal_not_ready"))?;
    let peer = stream
        .peer_cred()
        .map_err(|_| ComposeError::new("native_removal_not_ready"))?;
    let peer_pid = peer
        .pid()
        .and_then(|p| u32::try_from(p).ok())
        .ok_or_else(|| ComposeError::new("native_removal_not_ready"))?;
    if peer_pid != expected_pid {
        return Err(ComposeError::new("native_removal_not_ready"));
    }
    Ok(())
}

#[cfg(not(unix))]
pub(super) async fn verify_removal_peer_pid(
    _socket_path: &Path,
    _expected_pid: u32,
) -> Result<(), ComposeError> {
    Err(ComposeError::new("native_removal_not_ready"))
}

pub(super) async fn wait_native_live_health(
    socket_paths: &[PathBuf],
    timeout_secs: u64,
) -> Result<(), ComposeError> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|_| ComposeError::new("native_process_health_failed"))?;
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    while Instant::now() < deadline {
        if let Ok(bytes) = http_get_bounded(
            &client,
            "http://127.0.0.1:18765/health/live",
            None,
            false,
            64,
            "native_process_health_failed",
        )
        .await
            && bytes.as_slice() == b"ok\n"
            && socket_paths.iter().all(|p| is_non_symlink_socket(p))
        {
            return Ok(());
        }
        sleep(Duration::from_millis(500)).await;
    }
    Err(ComposeError::new("native_process_health_failed"))
}

// ---------------------------------------------------------------------------
// Retired database / edge / compose file digest-checked cleanup
// ---------------------------------------------------------------------------

pub(super) fn no_symlink_under(root: &Path, relative: &str) -> Result<PathBuf, ComposeError> {
    if relative.is_empty() || relative.contains(['\\', '\0']) || relative.starts_with('/') {
        return Err(ComposeError::new("unsafe_existing_source_path"));
    }
    let mut current = root.to_path_buf();
    for comp in Path::new(relative).components() {
        match comp {
            Component::Normal(part) => {
                current.push(part);
                if let Ok(info) = fs::symlink_metadata(&current)
                    && info.file_type().is_symlink()
                {
                    return Err(ComposeError::new("unsafe_existing_source_path"));
                }
            }
            _ => return Err(ComposeError::new("unsafe_existing_source_path")),
        }
    }
    // Check ancestors from root up to filesystem root for symlinks as well.
    for ancestor in root.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        if let Ok(info) = fs::symlink_metadata(ancestor)
            && info.file_type().is_symlink()
        {
            return Err(ComposeError::new("unsafe_existing_source_path"));
        }
    }
    Ok(current)
}

pub(super) fn retirement_target(
    source_root: &Path,
    name: &str,
) -> Result<Option<RetirementTargetInfo>, ComposeError> {
    let target = no_symlink_under(source_root, name)?;
    let info = match fs::symlink_metadata(&target) {
        Ok(info) => info,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(ComposeError::new("unsafe_existing_source_path")),
    };
    if info.file_type().is_symlink() || !info.is_file() || info.len() > MAX_FILE {
        return Err(ComposeError::new("unsafe_existing_source_path"));
    }
    #[cfg(unix)]
    if info.nlink() != 1 {
        return Err(ComposeError::new("unsafe_existing_source_path"));
    }
    Ok(Some(RetirementTargetInfo {
        name: name.to_owned(),
        path: target,
        size: info.len(),
        #[cfg(unix)]
        dev: info.dev(),
        #[cfg(unix)]
        ino: info.ino(),
        #[cfg(unix)]
        ctime: info.ctime(),
        #[cfg(unix)]
        ctime_nsec: info.ctime_nsec(),
    }))
}

fn validate_deferred_edge_map(deferred: &BTreeMap<String, String>) -> Result<(), ComposeError> {
    if deferred.len() > 4096 {
        return Err(ComposeError::new("invalid_installed_edge_inventory"));
    }
    for (name, expected) in deferred {
        if !is_hex_64(expected) {
            return Err(ComposeError::new("invalid_installed_edge_inventory"));
        }
        if let Some((_, pin)) = NATIVE_COMPOSE_RETIREMENTS
            .iter()
            .find(|(path, _)| *path == name)
            && expected != *pin
        {
            return Err(ComposeError::new("invalid_installed_edge_inventory"));
        }
    }
    Ok(())
}

pub(super) fn guard_reintroduced_file(
    source_root: &Path,
    previous_deferred: &BTreeMap<String, String>,
    name: &str,
    item_sha256: &str,
) -> Result<(), ComposeError> {
    validate_deferred_edge_map(previous_deferred)?;
    let Some(expected) = previous_deferred.get(name) else {
        return Ok(());
    };
    if let Some(info) = retirement_target(source_root, name)? {
        let actual = digest_file(&info.path)?;
        if actual != *expected && actual != item_sha256 {
            return Err(ComposeError::new(
                "reintroduced_runtime_file_locally_modified",
            ));
        }
    }
    Ok(())
}

pub(super) fn deferred_edge_files(
    source_root: &Path,
    previous_deferred: &BTreeMap<String, String>,
    omitted: &BTreeSet<String>,
    incoming: &BTreeSet<String>,
    native_compose: bool,
    storage_only: bool,
) -> Result<(BTreeMap<String, String>, Vec<(String, bool)>), ComposeError> {
    validate_deferred_edge_map(previous_deferred)?;
    let mut deferred = BTreeMap::new();
    let mut observations = Vec::new();
    if !storage_only {
        return Ok((deferred, observations));
    }

    let mut eligible: BTreeSet<&str> = RETIRED_EDGE_MODULES.iter().copied().collect();
    for name in omitted {
        eligible.insert(name.as_str());
    }
    if native_compose {
        for (name, _) in NATIVE_COMPOSE_RETIREMENTS {
            eligible.insert(name);
        }
    }

    for name in eligible {
        if incoming.contains(name) {
            continue;
        }
        let Some(expected) = previous_deferred.get(name) else {
            continue;
        };
        let Some(info) = retirement_target(source_root, name)? else {
            continue;
        };
        let actual = digest_file(&info.path)?;
        deferred.insert(name.to_owned(), expected.clone());
        observations.push((name.to_owned(), actual == *expected));
    }

    Ok((deferred, observations))
}

pub(super) fn legacy_pdf_assets(
    source_root: &Path,
    no_edge: bool,
    installed: &BTreeSet<String>,
    incoming: &BTreeSet<String>,
) -> Result<BTreeMap<String, String>, ComposeError> {
    let notice_license = format!("{PDF_NOTICES}LICENSE-DejaVu.txt");
    let notice_readme = format!("{PDF_NOTICES}README.md");
    if !no_edge
        || !LEGACY_PDF_ASSETS
            .iter()
            .all(|(name, _)| installed.contains(*name) && !incoming.contains(*name))
        || !incoming.contains(&notice_license)
        || !incoming.contains(&notice_readme)
    {
        return Ok(BTreeMap::new());
    }

    let mut assets = BTreeMap::new();
    for (name, pins) in LEGACY_PDF_ASSETS {
        let Some(info) = retirement_target(source_root, name)? else {
            return Ok(BTreeMap::new());
        };
        let fingerprint = digest_file(&info.path)?;
        if !pins.contains(&fingerprint.as_str()) {
            return Ok(BTreeMap::new());
        }
        assets.insert((*name).to_owned(), fingerprint);
    }
    Ok(assets)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn plan_and_stage_retired_cleanups(
    source_root: &Path,
    rollback_root: &Path,
    installed: &BTreeSet<String>,
    incoming: &BTreeSet<String>,
    omitted: &BTreeSet<String>,
    installed_edge_hashes: &BTreeMap<String, String>,
    installed_delivery_hashes: &BTreeMap<String, String>,
    deferred: &mut BTreeMap<String, String>,
    storage_only: bool,
    no_edge: bool,
    native_compose: bool,
    delivery_only: bool,
    monitor_unit_verified: bool,
) -> Result<PlannedCleanup, ComposeError> {
    let mut original = BTreeMap::new();
    let mut retirements = Vec::new();
    if !storage_only {
        return Ok(PlannedCleanup {
            original,
            deferred: BTreeMap::new(),
            retirements,
        });
    }

    let mut candidates: BTreeMap<String, String> = BTreeMap::new();
    let mut edge_pool: BTreeSet<&str> = RETIRED_EDGE_MODULES.iter().copied().collect();
    for name in omitted {
        edge_pool.insert(name.as_str());
    }
    for name in LEGACY_DELIVERY_FILES
        .iter()
        .chain(LEGACY_RELAY_INPUTS.iter())
    {
        edge_pool.remove(name);
    }
    for name in edge_pool {
        if installed.contains(name)
            && let Some(hash) = installed_edge_hashes.get(name)
        {
            if !is_hex_64(hash) {
                return Err(ComposeError::new("invalid_installed_edge_inventory"));
            }
            candidates.insert(name.to_owned(), hash.clone());
        }
    }

    for (name, hash) in legacy_pdf_assets(source_root, no_edge, installed, incoming)? {
        candidates.insert(name, hash);
    }

    if incoming.contains(CAPTURE_PLAN) && installed.contains(OLD_SUMMARY) {
        candidates.insert(OLD_SUMMARY.to_owned(), OLD_SUMMARY_HASH.to_owned());
    }
    for (path, pin) in RETIRED_DATABASE_HELPERS {
        if installed.contains(path) && !incoming.contains(path) && incoming.contains(CAPTURE_PLAN) {
            candidates.insert(path.to_owned(), pin.to_owned());
        }
    }
    if installed.contains(MONITOR_SCRIPT)
        && !incoming.contains(MONITOR_SCRIPT)
        && incoming.contains(MONITOR_SERVICE)
    {
        if !monitor_unit_verified {
            return Err(ComposeError::new("native_monitor_unit_review_required"));
        }
        candidates.insert(MONITOR_SCRIPT.to_owned(), MONITOR_LAUNCHER_HASH.to_owned());
    }

    for (name, expected) in deferred.iter() {
        if let Some((_, pin)) = NATIVE_COMPOSE_RETIREMENTS
            .iter()
            .find(|(path, _)| *path == name)
            && (!native_compose || expected != *pin)
        {
            return Err(ComposeError::new("invalid_installed_edge_inventory"));
        }
        candidates
            .entry(name.clone())
            .or_insert_with(|| expected.clone());
    }
    deferred.clear();

    if native_compose {
        for (path, pin) in NATIVE_COMPOSE_RETIREMENTS {
            if installed.contains(path) {
                candidates.insert(path.to_owned(), pin.to_owned());
            }
        }
    }

    if delivery_only {
        for name in LEGACY_DELIVERY_FILES
            .iter()
            .chain(LEGACY_RELAY_INPUTS.iter())
        {
            if omitted.contains(*name)
                && installed.contains(*name)
                && let Some(hash) = installed_delivery_hashes.get(*name)
            {
                if !is_hex_64(hash) {
                    return Err(ComposeError::new("invalid_installed_delivery_inventory"));
                }
                candidates.insert((*name).to_owned(), hash.clone());
            }
        }
    }

    for (name, expected_hash) in candidates {
        if incoming.contains(&name) {
            continue;
        }
        let is_pdf_asset = LEGACY_PDF_ASSETS.iter().any(|(asset, _)| *asset == name);
        let Some(info) = retirement_target(source_root, &name)? else {
            if is_pdf_asset {
                return Err(ComposeError::new("retired_pdf_asset_changed"));
            }
            continue;
        };
        let actual_hash = digest_file(&info.path)?;
        if actual_hash != expected_hash {
            if is_pdf_asset {
                return Err(ComposeError::new("retired_pdf_asset_changed"));
            }
            let is_deferrable = RETIRED_EDGE_MODULES.contains(&name.as_str())
                || omitted.contains(&name)
                || NATIVE_COMPOSE_RETIREMENTS
                    .iter()
                    .any(|(path, _)| *path == name);
            if is_deferrable {
                if !is_hex_64(&expected_hash) {
                    return Err(ComposeError::new("invalid_installed_edge_inventory"));
                }
                deferred.insert(name, expected_hash);
            }
            continue;
        }

        let saved = rollback_root.join(&name);
        if let Some(parent) = saved.parent() {
            fs::create_dir_all(parent)
                .map_err(|_| ComposeError::new("retired_edge_module_changed"))?;
        }
        fs::copy(&info.path, &saved)
            .map_err(|_| ComposeError::new("retired_edge_module_changed"))?;
        if digest_file(&saved)? != expected_hash {
            return Err(ComposeError::new("retired_edge_module_changed"));
        }
        original.insert(name, true);
        retirements.push(info);
    }

    Ok(PlannedCleanup {
        original,
        deferred: deferred.clone(),
        retirements,
    })
}

pub(super) fn commit_retired_unlinks(
    retirements: &[RetirementTargetInfo],
) -> Result<(), ComposeError> {
    for info in retirements {
        let current = fs::symlink_metadata(&info.path)
            .map_err(|_| ComposeError::new("retired_edge_module_changed"))?;
        if current.file_type().is_symlink() || !current.is_file() || current.len() != info.size {
            return Err(ComposeError::new("retired_edge_module_changed"));
        }
        #[cfg(unix)]
        if current.dev() != info.dev
            || current.ino() != info.ino
            || current.ctime() != info.ctime
            || current.ctime_nsec() != info.ctime_nsec
        {
            return Err(ComposeError::new("retired_edge_module_changed"));
        }
        fs::remove_file(&info.path)
            .map_err(|_| ComposeError::new("retired_edge_module_changed"))?;
    }
    Ok(())
}

pub(super) fn rollback_runtime_files(
    source_root: &Path,
    rollback_root: &Path,
    original: &BTreeMap<String, bool>,
) -> Result<(), ComposeError> {
    for (name, existed) in original {
        let target = no_symlink_under(source_root, name)?;
        if *existed {
            let saved = rollback_root.join(name);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|_| ComposeError::new("unsafe_existing_source_path"))?;
            }
            fs::copy(&saved, &target)
                .map_err(|_| ComposeError::new("unsafe_existing_source_path"))?;
        } else if let Ok(info) = fs::symlink_metadata(&target)
            && info.is_file()
            && !info.file_type().is_symlink()
        {
            fs::remove_file(&target)
                .map_err(|_| ComposeError::new("unsafe_existing_source_path"))?;
        }
    }
    Ok(())
}

/// Parse a `docker compose config --format json` payload for `api-gw` / `mail-relay`
/// or general service map inspection.
pub(super) fn compose_services_object(
    compose_config_json: &[u8],
) -> Result<Map<String, Value>, ComposeError> {
    let config: Value = serde_json::from_slice(compose_config_json)
        .map_err(|_| ComposeError::new("native_only_configuration_mismatch"))?;
    config
        .get("services")
        .and_then(Value::as_object)
        .cloned()
        .ok_or_else(|| ComposeError::new("native_only_configuration_mismatch"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write_file(path: &Path, content: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    #[test]
    fn writers_excludes_functions_only_when_no_edge() {
        assert_eq!(
            writers(false),
            vec!["auth", "rest", "realtime", "storage", "api-gw", "functions"]
        );
        assert_eq!(
            writers(true),
            vec!["auth", "rest", "realtime", "storage", "api-gw"]
        );
    }

    #[test]
    fn immutable_image_and_postgres17_validators_match_policy() {
        let digest = "a".repeat(64);
        let pg = format!("supabase/postgres:17.6.1@sha256:{digest}");
        assert!(is_immutable_image_ref(&pg));
        assert!(is_postgres17_image(&pg));
        assert!(!is_postgres17_image(&format!(
            "supabase/postgres:18.0.0@sha256:{digest}"
        )));
        assert!(!is_immutable_image_ref("supabase/postgres:17.6.1"));
        assert!(!is_immutable_image_ref(&format!(
            "ghcr.io/org/img:v1@sha256:{}",
            "A".repeat(64)
        )));
    }

    #[test]
    fn read_environment_parses_quotes_and_rejects_control_chars_or_duplicates() {
        let tmp = TempDir::new().unwrap();
        let env_path = tmp.path().join("selfhost.env");
        write_file(
            &env_path,
            b"# comment\nPORTAL_RUST_RUNTIME=\"1\"\nPORTAL_NAME='luminovia'\n",
        );
        let parsed = read_environment(&env_path, &["PORTAL_RUST_"]).unwrap();
        assert_eq!(
            parsed.get("PORTAL_RUST_RUNTIME").map(String::as_str),
            Some("1")
        );
        assert_eq!(
            parsed.get("PORTAL_NAME").map(String::as_str),
            Some("luminovia")
        );

        let dup_path = tmp.path().join("dup.env");
        write_file(&dup_path, b"PORTAL_RUST_RUNTIME=1\nPORTAL_RUST_RUNTIME=0\n");
        assert_eq!(
            read_environment(&dup_path, &["PORTAL_RUST_"]),
            Err(ComposeError::new("duplicate_native_setting"))
        );

        let ctrl_path = tmp.path().join("ctrl.env");
        write_file(&ctrl_path, b"PORTAL_NAME=bad\x07value\n");
        assert_eq!(
            read_environment(&ctrl_path, &[]),
            Err(ComposeError::new("invalid_private_environment"))
        );
    }

    #[test]
    fn native_compose_tree_distinguishes_schema_versions() {
        let tmp = TempDir::new().unwrap();
        assert!(!native_compose_tree(tmp.path()).unwrap());

        let build_path = tmp.path().join(NATIVE_PREFIX).join("build.json");
        write_file(&build_path, br#"{"schemaVersion":4}"#);
        assert!(!native_compose_tree(tmp.path()).unwrap());

        write_file(
            &build_path,
            br#"{"schemaVersion":5,"composeOwner":"native-compose-v1"}"#,
        );
        assert!(native_compose_tree(tmp.path()).unwrap());

        write_file(&build_path, br#"{"schemaVersion":5}"#);
        assert_eq!(
            native_compose_tree(tmp.path()),
            Err(ComposeError::new("invalid_native_compose_identity"))
        );

        write_file(&build_path, br#"{"schemaVersion":true}"#);
        assert_eq!(
            native_compose_tree(tmp.path()),
            Err(ComposeError::new("invalid_native_compose_identity"))
        );
    }

    #[test]
    fn compose_command_args_builds_expected_overlays_and_enforces_handoff() {
        let tmp = TempDir::new().unwrap();
        let private = tmp.path().join("private");
        let tree = tmp.path().join("tree");
        write_file(
            &private.join("selfhost.env"),
            b"PORTAL_RUST_RUNTIME=1\nPORTAL_RUST_ENTRY_WORKER=1\nPORTAL_RUST_MAIL_WORKER=1\nPORTAL_RUST_MAIL_ADMIN_INGRESS=1\nPORTAL_RUST_DB_SOCKET=1\nPORTAL_RUST_REMOVAL_ACCOUNT=1\n",
        );
        write_file(
            &tree.join(NATIVE_PREFIX).join("build.json"),
            br#"{"schemaVersion":4}"#,
        );

        let profile = ComposeProfile {
            no_edge: true,
            all_edge_handlers_native: true,
            removal_accounts: true,
        };
        let (_dir, _env, args) = compose_command_args(
            &private,
            &tree,
            ComposeKind::Backend,
            &profile,
            false,
            &["config"],
        )
        .unwrap();

        assert!(args.iter().any(|a| a.ends_with("native-compose.yml")));
        assert!(args.iter().any(|a| a.ends_with("native-removal-auth.yml")));
        assert!(args.iter().any(|a| a.ends_with("native-mail.yml")));
        assert!(args.iter().any(|a| a.ends_with("native-mail-admin.yml")));
        assert!(args.iter().any(|a| a.ends_with("compose.native.yml")));
        assert!(args.iter().any(|a| a.ends_with("native-database.yml")));
        assert!(args.windows(2).any(|w| w == ["--profile", "deno"]));

        // Schema 5 omits native-compose.yml and --profile deno, and requires full edge handoff.
        write_file(
            &tree.join(NATIVE_PREFIX).join("build.json"),
            br#"{"schemaVersion":5,"composeOwner":"native-compose-v1"}"#,
        );
        let (_dir, _env, args_v5) = compose_command_args(
            &private,
            &tree,
            ComposeKind::Backend,
            &profile,
            true,
            &["config"],
        )
        .unwrap();
        assert!(!args_v5.iter().any(|a| a.ends_with("native-compose.yml")));
        assert!(!args_v5.iter().any(|a| a.ends_with("native-database.yml")));
        assert!(!args_v5.iter().any(|a| a == "--profile"));

        let incomplete = ComposeProfile {
            no_edge: true,
            all_edge_handlers_native: false,
            removal_accounts: true,
        };
        assert_eq!(
            compose_command_args(
                &private,
                &tree,
                ComposeKind::Backend,
                &incomplete,
                false,
                &["config"],
            ),
            Err(ComposeError::new("native_compose_handoff_required"))
        );
    }

    #[test]
    fn mail_relay_services_detects_exact_service_declaration() {
        let tmp = TempDir::new().unwrap();
        assert!(mail_relay_services(tmp.path()).unwrap().is_empty());
        let compose = tmp.path().join("deploy/hostinger/selfhost/compose.yml");
        write_file(
            &compose,
            b"services:\n  db:\n    image: x\n  mail-relay:\n    image: y\n",
        );
        assert_eq!(mail_relay_services(tmp.path()).unwrap(), vec!["mail-relay"]);
        write_file(&compose, b"services:\n  # mail-relay:\n  db:\n");
        assert!(mail_relay_services(tmp.path()).unwrap().is_empty());
    }

    #[test]
    fn validate_rendered_images_checks_manifest_pg17_and_reviewed_flag() {
        let h1 = "a".repeat(64);
        let h2 = "b".repeat(64);
        let db1 = format!("supabase/postgres:17.4.0@sha256:{h1}");
        let gw1 = format!("envoyproxy/envoy:v1.31.0@sha256:{h1}");
        let gw2 = format!("envoyproxy/envoy:v1.32.0@sha256:{h2}");

        let declared = BTreeMap::from([
            ("db".to_owned(), db1.clone()),
            ("api-gw".to_owned(), gw1.clone()),
        ]);
        let mut candidate = declared.clone();
        candidate.insert("removal-auth".to_owned(), gw1.clone());
        let installed = candidate.clone();

        assert_eq!(
            validate_rendered_images(&declared, &candidate, &installed, false, true).unwrap(),
            (false, false, vec![])
        );

        let mut updated_declared = declared.clone();
        updated_declared.insert("api-gw".to_owned(), gw2.clone());
        let mut updated_candidate = updated_declared.clone();
        updated_candidate.insert("removal-auth".to_owned(), gw2);

        assert_eq!(
            validate_rendered_images(
                &updated_declared,
                &updated_candidate,
                &installed,
                false,
                true
            ),
            Err(ComposeError::new("runtime_change_requires_reviewed_bundle"))
        );
        assert_eq!(
            validate_rendered_images(
                &updated_declared,
                &updated_candidate,
                &installed,
                true,
                true
            )
            .unwrap(),
            (
                true,
                false,
                vec!["api-gw".to_owned(), "removal-auth".to_owned()]
            )
        );
    }

    #[test]
    fn container_health_and_gateway_ip_and_jwks_and_capabilities_checks() {
        let names = expected_container_names(true, true);
        let lines: String = names
            .iter()
            .map(|name| {
                let health = if name == WEB_CONTAINER { "" } else { "healthy" };
                format!(
                    r#"{{"name":"/{name}","running":true,"paused":false,"oom":false,"restarting":false,"health":"{health}"}}"#
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let parsed = parse_container_facts_lines(lines.as_bytes(), true, true).unwrap();
        assert!(validate_container_states(&parsed, true, true).is_ok());

        let mut bad = parsed.clone();
        bad[0].paused = true;
        assert_eq!(
            validate_container_states(&bad, true, true),
            Err(ComposeError::new("runtime_container_health_failed"))
        );

        assert_eq!(
            parse_private_gateway_ip(
                br#"{"luminovia-portal-backend":{"IPAddress":"172.20.0.10"}}"#
            )
            .unwrap(),
            Ipv4Addr::new(172, 20, 0, 10)
        );
        assert_eq!(
            parse_private_gateway_ip(br#"{"luminovia-portal-backend":{"IPAddress":"8.8.8.8"}}"#),
            Err(ComposeError::new("unsafe_private_gateway_address"))
        );

        assert!(validate_jwks_payload(br#"{"keys":[{"kty":"EC"}]}"#).is_ok());
        assert_eq!(
            validate_jwks_payload(br#"{"keys":[{"kty":"EC","d":"secret"}]}"#),
            Err(ComposeError::new("private_signing_material_in_public_jwks"))
        );

        assert!(
            validate_capabilities_payload(
                br#"{"edition":"internal","licence_status":"not-required"}"#
            )
            .is_ok()
        );
        assert_eq!(
            validate_capabilities_payload(br#"{"edition":"cloud","licence_status":"ok"}"#),
            Err(ComposeError::new("public_rest_health_failed"))
        );
    }

    #[test]
    fn systemd_legacy_delivery_and_proc_environ_checks() {
        assert!(validate_legacy_delivery_unit_state("inactive", "disabled", "mail").is_ok());
        assert_eq!(
            validate_legacy_delivery_unit_state("active", "enabled", "mail"),
            Err(ComposeError::new("legacy_mail_delivery_not_drained"))
        );
        assert_eq!(
            validate_legacy_delivery_unit_state("inactive", "enabled", "push"),
            Err(ComposeError::new("legacy_push_delivery_not_drained"))
        );

        let expected = BTreeMap::from([
            ("LUMINOVIA_WORKER".to_owned(), "entry".to_owned()),
            ("LUMINOVIA_LOGIN_ENABLED".to_owned(), "1".to_owned()),
        ]);
        assert!(
            parse_proc_environ(
                b"PATH=/usr/bin\0LUMINOVIA_WORKER=entry\0LUMINOVIA_LOGIN_ENABLED=1\0",
                &expected,
                Some("LUMINOVIA_INTEGRATION_HTTP"),
            )
            .is_ok()
        );
        assert_eq!(
            parse_proc_environ(
                b"LUMINOVIA_WORKER=entry\0LUMINOVIA_LOGIN_ENABLED=1\0SUPABASE_SERVICE_ROLE_KEY=nope\0",
                &expected,
                None,
            ),
            Err(ComposeError::new("native_only_configuration_mismatch"))
        );
        assert_eq!(
            parse_proc_environ(
                b"LUMINOVIA_WORKER=entry\0LUMINOVIA_LOGIN_ENABLED=1\0LUMINOVIA_PORTAL_EXTRA=1\0",
                &expected,
                None,
            ),
            Err(ComposeError::new("native_only_configuration_mismatch"))
        );
    }

    #[test]
    fn retired_cleanup_verifies_digests_defers_local_edits_and_supports_rollback() {
        let tmp = TempDir::new().unwrap();
        let source = tmp.path().join("source");
        let rollback = tmp.path().join("rollback");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&rollback).unwrap();

        let edge_mod = "supabase/functions/portal-api/legacy-route.ts";
        let edited_mod = "supabase/functions/human-login/legacy.ts";
        let edge_bytes = b"// unmodified legacy edge module\n";
        let edge_hash = sha256_hex(edge_bytes);
        let edited_expected_hash = sha256_hex(b"// original\n");
        write_file(&source.join(edge_mod), edge_bytes);
        write_file(&source.join(edited_mod), b"// operator hotfix\n");

        let db_helper = RETIRED_DATABASE_HELPERS[0].0;
        // Write a file whose digest does not match pin -> stays untouched.
        write_file(&source.join(db_helper), b"# modified\n");

        let compose_retired = NATIVE_COMPOSE_RETIREMENTS[0].0;
        let compose_pin = NATIVE_COMPOSE_RETIREMENTS[0].1;
        // Also test deferral when native-compose.yml was locally edited.
        write_file(&source.join(compose_retired), b"services:\n  edited: {}\n");

        let installed = BTreeSet::from([
            edge_mod.to_owned(),
            edited_mod.to_owned(),
            db_helper.to_owned(),
            compose_retired.to_owned(),
        ]);
        let incoming = BTreeSet::from([CAPTURE_PLAN.to_owned()]);
        let omitted = BTreeSet::new();
        let installed_edge_hashes = BTreeMap::from([
            (edge_mod.to_owned(), edge_hash.clone()),
            (edited_mod.to_owned(), edited_expected_hash.clone()),
        ]);
        let installed_delivery_hashes = BTreeMap::new();
        let mut deferred = BTreeMap::new();

        let plan = plan_and_stage_retired_cleanups(
            &source,
            &rollback,
            &installed,
            &incoming,
            &omitted,
            &installed_edge_hashes,
            &installed_delivery_hashes,
            &mut deferred,
            true,
            true,
            true,
            false,
            false,
        )
        .unwrap();

        assert_eq!(plan.original.get(edge_mod), Some(&true));
        assert!(!plan.original.contains_key(edited_mod));
        assert_eq!(plan.deferred.get(edited_mod), Some(&edited_expected_hash));
        assert_eq!(
            plan.deferred.get(compose_retired),
            Some(&compose_pin.to_owned())
        );
        assert!(rollback.join(edge_mod).is_file());

        commit_retired_unlinks(&plan.retirements).unwrap();
        assert!(!source.join(edge_mod).exists());
        assert!(source.join(edited_mod).exists());
        assert!(source.join(db_helper).exists());
        assert!(source.join(compose_retired).exists());

        // Reintroducing an edited deferred file must fail the guard.
        assert_eq!(
            guard_reintroduced_file(&source, &plan.deferred, edited_mod, &sha256_hex(b"new")),
            Err(ComposeError::new(
                "reintroduced_runtime_file_locally_modified"
            ))
        );

        // Rollback restores the unlinked file byte-for-byte.
        rollback_runtime_files(&source, &rollback, &plan.original).unwrap();
        assert_eq!(fs::read(source.join(edge_mod)).unwrap(), edge_bytes);
    }

    #[test]
    fn legacy_pdf_assets_require_complete_unmodified_set_and_notices() {
        let tmp = TempDir::new().unwrap();
        let source = tmp.path().join("source");
        fs::create_dir_all(&source).unwrap();

        // Only partial assets -> empty map (does not retire).
        let installed: BTreeSet<String> = LEGACY_PDF_ASSETS
            .iter()
            .map(|(p, _)| (*p).to_owned())
            .collect();
        let incoming = BTreeSet::from([
            format!("{PDF_NOTICES}LICENSE-DejaVu.txt"),
            format!("{PDF_NOTICES}README.md"),
        ]);
        assert!(
            legacy_pdf_assets(&source, true, &installed, &incoming)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn deferred_edge_files_validates_native_compose_pin_and_reports_match_status() {
        let tmp = TempDir::new().unwrap();
        let source = tmp.path().join("source");
        let mod_path = "supabase/functions/portal-api/legacy-route.ts";
        let bytes = b"legacy\n";
        let hash = sha256_hex(bytes);
        write_file(&source.join(mod_path), bytes);

        let previous = BTreeMap::from([(mod_path.to_owned(), hash.clone())]);
        let (deferred, obs) = deferred_edge_files(
            &source,
            &previous,
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
            true,
        )
        .unwrap();
        assert_eq!(deferred.get(mod_path), Some(&hash));
        assert_eq!(obs, vec![(mod_path.to_owned(), true)]);

        let bad_pin =
            BTreeMap::from([(NATIVE_COMPOSE_RETIREMENTS[0].0.to_owned(), "0".repeat(64))]);
        assert_eq!(
            deferred_edge_files(
                &source,
                &bad_pin,
                &BTreeSet::new(),
                &BTreeSet::new(),
                true,
                true,
            ),
            Err(ComposeError::new("invalid_installed_edge_inventory"))
        );
    }

    #[test]
    fn allowed_path_pid_unit_binary_and_traversal_guards() {
        assert!(allowed_path("deploy/hostinger/selfhost/compose.yml"));
        assert!(allowed_path("scripts/mail-relay.py"));
        assert!(!allowed_path("site/.env.example"));
        assert!(allowed_path("deploy/hostinger/.env.example"));
        assert!(!allowed_path("site/.env"));
        assert!(!allowed_path("deploy/hostinger/../private/secret"));
        assert!(!allowed_path("deploy\\hostinger\\compose.yml"));

        assert!(is_positive_pid("12345"));
        assert!(!is_positive_pid("0"));
        assert!(!is_positive_pid("012"));
        assert!(!is_positive_pid(""));

        let src = Path::new("/opt/luminovia-portal/source");
        assert_eq!(
            expected_unit_binary(src, WEBHOOK_UNIT),
            Some(src.join(WEBHOOK_BIN))
        );
        assert_eq!(
            expected_unit_binary(src, "luminovia-worker@entry.service"),
            Some(src.join(NATIVE_PREFIX).join("luminovia-worker"))
        );
        assert_eq!(expected_unit_binary(src, "unknown.service"), None);

        let tmp = TempDir::new().unwrap();
        assert_eq!(
            no_symlink_under(tmp.path(), "../escape"),
            Err(ComposeError::new("unsafe_existing_source_path"))
        );
    }
}
