//! Outer CMS update controller loop, recovery/rollback state transitions,
//! lock and reboot guards, CLI dispatch (including `--package-release`), and
//! offline regression tests ported from `deploy/hostinger/updates/test_updater.py`.

#[cfg(test)]
use super::migration::BatchClock;
use super::{
    compose::{self, ComposeKind, ComposeProfile},
    config::{
        self, BRANCH, CMS_RELEASE_PREFIX, COMMAND_TIMEOUT_SECS, DB_CONTAINER, DEFAULT_ROOT,
        EDGE_RUNTIME, KVM_PREFIX_COUNT, KVM_PREFIX_SHA256, KVM_PREFIX_THROUGH,
        MAINTENANCE_LOCK_PATH, MAX_ARCHIVE, MAX_FILE, MAX_MANIFEST_FILES, MAX_UNPACKED, MIN_FREE,
        REBOOT_PENDING_PATH, RELEASE_ASSET_ARCHIVE, RELEASE_ASSET_MANIFEST, REPOSITORY,
        REQUIRED_RELEASE_CONFIGS, REVIEWED_ROOT_UID, UpdaterConfig, is_pinned_image, is_sha40,
        is_sha256_hex, is_valid_migration_name, is_valid_migration_version, is_valid_service_name,
    },
    gateway::{self, FenceReason, NativeHandoffContext},
    migration::{self, PendingMigration, ReviewedHostLock, ReviewedMigrationPlan, UpdaterQueries},
    packer,
    tarball::{self, ExpectedEntry, ExpectedFiles},
};
use crate::updater_bin::github::{GitHubClient, ReleaseCandidate};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fmt,
    fs::{self, File, OpenOptions},
    future::Future,
    io::{self, Read},
    path::{Component, Path, PathBuf},
    pin::Pin,
    process::ExitCode,
    sync::Arc,
    time::Duration,
};
use tokio::sync::watch;

#[cfg(unix)]
use rustix::fs::{FlockOperation, flock};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};

const MAX_STATE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ACTIVATION_PLAN_BYTES: usize = 10 * 1024 * 1024;
const MAX_BUILD_JSON_BYTES: u64 = 16_384;
const MAX_RUNTIME_PLAN_BYTES: usize = 1024 * 1024;
const MAX_STORAGE_HISTORY_BYTES: usize = 64 * 1024 * 1024;
const VERIFIER_REL_PATH: &str = "deploy/hostinger/rust/luminovia-maintenance";
const RETRY_BASE_SECONDS: i64 = 300;
const RETRY_MAX_SECONDS: i64 = 3600;
const RETRY_MAX_ATTEMPTS: u32 = 10;
const NATIVE_DATABASE_GUARD_PATH: &str = "/usr/local/libexec/luminovia-native-database";
const UPDATE_BACKUP_FORMAT: &str = "luminovia-automatic-update-backup-v1";
const UPDATE_BACKUP_ARTIFACTS: [&str; 3] = ["database.dump", "roles.sql", "storage.tar"];

const NATIVE_TIMERS: [&str; 5] = [
    "luminovia-maintenance.timer",
    "luminovia-alerts.timer",
    "luminovia-publication.timer",
    "luminovia-auth-events.timer",
    "luminovia-health-canary.timer",
];

const NATIVE_ONESHOT_SERVICES: [&str; 5] = [
    "luminovia-maintenance.service",
    "luminovia-alerts.service",
    "luminovia-publication.service",
    "luminovia-auth-events.service",
    "luminovia-health-canary.service",
];

const NATIVE_PROXY_SOCKETS: [&str; 9] = [
    "luminovia-branding-proxy.socket",
    "luminovia-deletions-proxy.socket",
    "luminovia-documents-proxy.socket",
    "luminovia-finance-proxy.socket",
    "luminovia-integration-proxy.socket",
    "luminovia-invite-proxy.socket",
    "luminovia-login-proxy.socket",
    "luminovia-lti-proxy.socket",
    "luminovia-website-proxy.socket",
];

const NATIVE_DEPENDENT_SERVICES: [&str; 6] = [
    "luminovia-notices.service",
    "luminovia-push.service",
    "luminovia-webhook.service",
    "luminovia-website-enquiry.service",
    "luminovia-invite-http.service",
    "luminovia-deletions-http.service",
];

const NATIVE_CORE_SERVICES: [&str; 10] = [
    "luminovia-finance.service",
    "luminovia-worker@entry.service",
    "luminovia-worker@files.service",
    "luminovia-worker@identity.service",
    "luminovia-worker@integration.service",
    "luminovia-worker@launch.service",
    "luminovia-worker@mail.service",
    "luminovia-worker@platform.service",
    "luminovia-worker@removal.service",
    "luminovia-worker@webhook.service",
];

/// Cooperative cancellation signal driven by SIGTERM/SIGINT during updates.
#[derive(Clone)]
pub(crate) struct CancelSignal {
    tx: Arc<watch::Sender<bool>>,
    rx: watch::Receiver<bool>,
}

impl Default for CancelSignal {
    fn default() -> Self {
        Self::new()
    }
}

impl CancelSignal {
    pub(crate) fn new() -> Self {
        let (tx, rx) = watch::channel(false);
        Self {
            tx: Arc::new(tx),
            rx,
        }
    }

    pub(crate) fn trigger(&self) {
        let _ = self.tx.send(true);
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        *self.rx.borrow()
    }

    pub(crate) async fn cancelled(&self) {
        let mut rx = self.rx.clone();
        while !*rx.borrow() {
            if rx.changed().await.is_err() {
                return;
            }
        }
    }
}

fn native_quiesce_sequence() -> Vec<(&'static str, bool)> {
    let mut seq = Vec::with_capacity(
        NATIVE_TIMERS.len()
            + NATIVE_ONESHOT_SERVICES.len()
            + NATIVE_PROXY_SOCKETS.len()
            + NATIVE_DEPENDENT_SERVICES.len()
            + NATIVE_CORE_SERVICES.len(),
    );
    for unit in NATIVE_TIMERS {
        seq.push((unit, true));
    }
    for unit in NATIVE_ONESHOT_SERVICES {
        seq.push((unit, false));
    }
    for unit in NATIVE_PROXY_SOCKETS {
        seq.push((unit, true));
    }
    for unit in NATIVE_DEPENDENT_SERVICES {
        seq.push((unit, true));
    }
    for unit in NATIVE_CORE_SERVICES {
        seq.push((unit, true));
    }
    seq
}

fn is_active_systemd_state(state: &str) -> bool {
    matches!(
        state.trim(),
        "active" | "activating" | "reloading" | "deactivating"
    )
}

fn native_unit_stop_timeout_secs(unit: &str) -> u64 {
    match unit {
        "luminovia-notices.service" | "luminovia-push.service" => 300,
        "luminovia-worker@files.service" => 255,
        "luminovia-webhook.service"
        | "luminovia-invite-http.service"
        | "luminovia-deletions-http.service"
        | "luminovia-maintenance.service"
        | "luminovia-alerts.service"
        | "luminovia-publication.service"
        | "luminovia-auth-events.service"
        | "luminovia-worker@platform.service"
        | "luminovia-finance.service" => 90,
        "luminovia-website-enquiry.service" => 60,
        "luminovia-worker@launch.service" | "luminovia-health-canary.service" => 45,
        _ => 30,
    }
}

const FINANCE_SERVICE_DROPIN_CONTENT: &str =
    "[Service]\nEnvironment=PORTAL_RATE_LIMIT_TRUST_PROXY=1\nMemoryMax=512M\n";

fn write_finance_dropin_file(systemd_base: &Path) -> io::Result<PathBuf> {
    let dir = systemd_base.join("luminovia-finance.service.d");
    match fs::symlink_metadata(&dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "finance drop-in directory is not a plain directory",
                ));
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(&dir)?;
            #[cfg(unix)]
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))?;
        }
        Err(err) => return Err(err),
    }
    let path = dir.join("luminovia-runtime.conf");
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "finance drop-in file is not a regular file",
            ));
        }
        if fs::read_to_string(&path).ok().as_deref() == Some(FINANCE_SERVICE_DROPIN_CONTENT) {
            return Ok(path);
        }
    }
    let tmp = dir.join(".luminovia-runtime.conf.tmp");
    fs::write(&tmp, FINANCE_SERVICE_DROPIN_CONTENT)?;
    #[cfg(unix)]
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o644))?;
    if let Err(err) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(path)
}

fn sync_finance_service_dropin_at(
    persistent_systemd_dir: &Path,
    runtime_systemd_dir: &Path,
) -> OrchestratorResult<PathBuf> {
    match write_finance_dropin_file(persistent_systemd_dir) {
        Ok(path) => Ok(path),
        Err(err) if err.kind() == io::ErrorKind::ReadOnlyFilesystem => {
            write_finance_dropin_file(runtime_systemd_dir)
                .map_err(|_| UpdateFailure::new("finance_dropin_sync_failed"))
        }
        Err(_) => Err(UpdateFailure::new("finance_dropin_sync_failed")),
    }
}

fn should_quiesce_native_units(storage_only: bool, env: &BTreeMap<String, String>) -> bool {
    storage_only || env.get("PORTAL_RUST_RUNTIME").map(String::as_str) == Some("1")
}

fn unfence_if_update_in_progress(www_dir: &Path) -> OrchestratorResult<bool> {
    match gateway::gateway_fence_state(www_dir).map_err(UpdateFailure::new)? {
        gateway::FenceState::FencedUpdate => {
            gateway::unfence_gateway(www_dir).map_err(UpdateFailure::new)?;
            Ok(true)
        }
        gateway::FenceState::Unfenced => Ok(false),
        gateway::FenceState::FencedRecovery | gateway::FenceState::FencedOther => {
            Err(UpdateFailure::new("unsafe_maintenance_marker"))
        }
    }
}

fn check_cancelled(cancel: &CancelSignal) -> OrchestratorResult<()> {
    if cancel.is_cancelled() {
        Err(UpdateFailure::new("update_cancelled"))
    } else {
        Ok(())
    }
}

/// Stable non-sensitive operator error with optional pre-mutation image-pull classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpdateFailure {
    pub(crate) code: &'static str,
    pub(crate) is_runtime_image_pull: bool,
}

impl UpdateFailure {
    pub(crate) const fn new(code: &'static str) -> Self {
        Self {
            code,
            is_runtime_image_pull: false,
        }
    }

    pub(crate) const fn runtime_image_pull(code: &'static str) -> Self {
        Self {
            code,
            is_runtime_image_pull: true,
        }
    }
}

impl fmt::Display for UpdateFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code)
    }
}

impl std::error::Error for UpdateFailure {}

impl From<&'static str> for UpdateFailure {
    fn from(code: &'static str) -> Self {
        Self::new(code)
    }
}

impl From<config::UpdaterError> for UpdateFailure {
    fn from(err: config::UpdaterError) -> Self {
        Self::new(err.code())
    }
}

impl From<tarball::TarballError> for UpdateFailure {
    fn from(err: tarball::TarballError) -> Self {
        Self::new(err.code)
    }
}

impl From<compose::ComposeError> for UpdateFailure {
    fn from(err: compose::ComposeError) -> Self {
        if err.is_runtime_image_pull() {
            Self::runtime_image_pull(err.code())
        } else {
            Self::new(err.code())
        }
    }
}

pub(crate) type OrchestratorResult<T> = Result<T, UpdateFailure>;
pub(crate) type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

pub(crate) type StateMap = Map<String, Value>;

fn now_utc_iso(now: Timestamp) -> String {
    luminovia_domain::sysutil::timestamp_utc_iso(now)
}

fn load_state(path: &Path) -> OrchestratorResult<StateMap> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_STATE_BYTES {
                return Err(UpdateFailure::new("installation_state_invalid"));
            }
            let bytes =
                fs::read(path).map_err(|_| UpdateFailure::new("unexpected_update_failure"))?;
            let val: Value = serde_json::from_slice(&bytes)
                .map_err(|_| UpdateFailure::new("installation_state_invalid"))?;
            val.as_object()
                .cloned()
                .ok_or_else(|| UpdateFailure::new("installation_state_invalid"))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(StateMap::new()),
        Err(_) => Err(UpdateFailure::new("unexpected_update_failure")),
    }
}

fn atomic_json(path: &Path, value: &Value) -> OrchestratorResult<()> {
    let parent = path
        .parent()
        .ok_or_else(|| UpdateFailure::new("unsafe_private_directory"))?;
    config::ensure_private_directory(parent)?;
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|_| UpdateFailure::new("unexpected_update_failure"))?;
    bytes.push(b'\n');
    tarball::atomic_write_file(path, &bytes, 0o600)?;
    Ok(())
}

fn save_state(path: &Path, state: &StateMap) -> OrchestratorResult<()> {
    atomic_json(path, &Value::Object(state.clone()))
}

fn state_str<'a>(state: &'a StateMap, key: &str) -> Option<&'a str> {
    state.get(key).and_then(Value::as_str)
}

fn state_bool(state: &StateMap, key: &str) -> bool {
    state.get(key).and_then(Value::as_bool) == Some(true)
}

fn is_valid_db_identifier(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Validate `installedMigrationPrefix` on a release manifest against the pinned KVM baseline.
pub(crate) fn check_manifest_prefix(
    manifest: &Value,
    versions: &BTreeSet<String>,
) -> OrchestratorResult<bool> {
    let Some(prefix) = manifest.get("installedMigrationPrefix") else {
        return Ok(false);
    };
    let obj = prefix
        .as_object()
        .ok_or_else(|| UpdateFailure::new("invalid_installed_migration_prefix"))?;
    let ok = obj.len() == 3
        && obj.get("count").and_then(Value::as_u64) == Some(KVM_PREFIX_COUNT)
        && obj.get("through").and_then(Value::as_str) == Some(KVM_PREFIX_THROUGH)
        && obj.get("sha256").and_then(Value::as_str) == Some(KVM_PREFIX_SHA256);
    if !ok || versions.iter().any(|v| v.as_str() <= KVM_PREFIX_THROUGH) {
        return Err(UpdateFailure::new("invalid_installed_migration_prefix"));
    }
    Ok(true)
}

/// Validate every structural, path, size, image, public-build, and migration invariant of a manifest.
pub(crate) fn validate_manifest(value: &Value) -> OrchestratorResult<BTreeMap<String, Value>> {
    let obj = value
        .as_object()
        .ok_or_else(|| UpdateFailure::new("invalid_release_manifest"))?;
    if obj.get("schemaVersion").and_then(Value::as_u64) != Some(1) {
        return Err(UpdateFailure::new("invalid_release_manifest"));
    }
    if obj.get("repository").and_then(Value::as_str) != Some(REPOSITORY)
        || obj.get("branch").and_then(Value::as_str) != Some(BRANCH)
    {
        return Err(UpdateFailure::new("wrong_release_repository_or_branch"));
    }
    let commit = obj.get("commit").and_then(Value::as_str).unwrap_or("");
    let archive_sha = obj
        .get("archiveSha256")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !is_sha40(commit) || !is_sha256_hex(archive_sha) {
        return Err(UpdateFailure::new("invalid_release_identity"));
    }

    let files = obj
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| UpdateFailure::new("invalid_release_file_list"))?;
    if files.is_empty() || files.len() > MAX_MANIFEST_FILES {
        return Err(UpdateFailure::new("invalid_release_file_list"));
    }

    let mut by_path = BTreeMap::new();
    let mut total: u64 = 0;
    for item in files {
        let Some(item_obj) = item.as_object() else {
            return Err(UpdateFailure::new("unsafe_release_path"));
        };
        let Some(path) = item_obj.get("path").and_then(Value::as_str) else {
            return Err(UpdateFailure::new("unsafe_release_path"));
        };
        if !config::allowed_release_path(path) {
            return Err(UpdateFailure::new("unsafe_release_path"));
        }
        let Some(size) = item_obj.get("size").and_then(Value::as_u64) else {
            return Err(UpdateFailure::new("invalid_release_file_size_or_duplicate"));
        };
        if by_path.contains_key(path) || size > MAX_FILE {
            return Err(UpdateFailure::new("invalid_release_file_size_or_duplicate"));
        }
        let sha = item_obj.get("sha256").and_then(Value::as_str).unwrap_or("");
        if !is_sha256_hex(sha) {
            return Err(UpdateFailure::new("invalid_release_file_hash"));
        }
        total = total
            .checked_add(size)
            .ok_or_else(|| UpdateFailure::new("invalid_release_total_size_or_entrypoint"))?;
        by_path.insert(path.to_owned(), item.clone());
    }
    if total > MAX_UNPACKED || !by_path.contains_key("site/index.html") {
        return Err(UpdateFailure::new(
            "invalid_release_total_size_or_entrypoint",
        ));
    }
    for required in REQUIRED_RELEASE_CONFIGS {
        if !by_path.contains_key(*required) {
            return Err(UpdateFailure::new("missing_runtime_configuration"));
        }
    }

    let runtime = obj
        .get("runtime")
        .and_then(Value::as_object)
        .ok_or_else(|| UpdateFailure::new("postgres_major_requires_manual_migration"))?;
    if runtime.get("postgresMajor").and_then(Value::as_u64) != Some(17) {
        return Err(UpdateFailure::new(
            "postgres_major_requires_manual_migration",
        ));
    }
    let images = runtime
        .get("images")
        .and_then(Value::as_array)
        .ok_or_else(|| UpdateFailure::new("missing_reviewed_image_inventory"))?;
    if images.is_empty() {
        return Err(UpdateFailure::new("missing_reviewed_image_inventory"));
    }
    let mut seen_services = BTreeSet::new();
    for item in images {
        let Some(img_obj) = item.as_object() else {
            return Err(UpdateFailure::new("invalid_image_inventory"));
        };
        let service = img_obj.get("service").and_then(Value::as_str).unwrap_or("");
        if !is_valid_service_name(service) {
            return Err(UpdateFailure::new("invalid_image_inventory"));
        }
        if service == "clamav" {
            return Err(UpdateFailure::new("retired_runtime_service"));
        }
        let image = img_obj.get("image").and_then(Value::as_str).unwrap_or("");
        if seen_services.contains(service) || !is_pinned_image(image) {
            return Err(UpdateFailure::new("unpinned_or_duplicate_runtime_image"));
        }
        seen_services.insert(service.to_owned());
    }

    let build = obj
        .get("publicBuild")
        .and_then(Value::as_object)
        .ok_or_else(|| UpdateFailure::new("missing_public_build_identity"))?;
    let key_sha = build
        .get("publishableKeySha256")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !is_sha256_hex(key_sha) {
        return Err(UpdateFailure::new("missing_public_build_identity"));
    }

    let migrations = obj
        .get("migrations")
        .and_then(Value::as_array)
        .ok_or_else(|| UpdateFailure::new("missing_migration_inventory"))?;
    let mut versions = BTreeSet::new();
    let mut migration_paths = BTreeSet::new();
    for m in migrations {
        let Some(m_obj) = m.as_object() else {
            return Err(UpdateFailure::new("invalid_migration_inventory"));
        };
        let version = m_obj.get("version").and_then(Value::as_str).unwrap_or("");
        if !is_valid_migration_version(version) {
            return Err(UpdateFailure::new("invalid_migration_inventory"));
        }
        let Some(path) = m_obj.get("path").and_then(Value::as_str) else {
            return Err(UpdateFailure::new("invalid_migration_inventory"));
        };
        let Some(file_entry) = by_path.get(path) else {
            return Err(UpdateFailure::new("invalid_migration_inventory"));
        };
        let Some(rest) = path.strip_prefix("supabase/migrations/") else {
            return Err(UpdateFailure::new("invalid_migration_inventory"));
        };
        let Some(stem) = rest.strip_suffix(".sql") else {
            return Err(UpdateFailure::new("invalid_migration_inventory"));
        };
        if stem.len() < 16 || stem.as_bytes()[14] != b'_' {
            return Err(UpdateFailure::new("invalid_migration_inventory"));
        }
        let (path_ver, path_name) = (&stem[..14], &stem[15..]);
        if !is_valid_migration_version(path_ver) || !is_valid_migration_name(path_name) {
            return Err(UpdateFailure::new("invalid_migration_inventory"));
        }
        if path_ver != version || !versions.insert(version.to_owned()) {
            return Err(UpdateFailure::new("duplicate_or_mismatched_migration"));
        }
        if m_obj.get("sha256").and_then(Value::as_str)
            != file_entry.get("sha256").and_then(Value::as_str)
        {
            return Err(UpdateFailure::new("mismatched_migration_hash"));
        }
        migration_paths.insert(path.to_owned());
    }

    check_manifest_prefix(value, &versions)?;

    let expected_migration_paths: BTreeSet<String> = by_path
        .keys()
        .filter(|p| p.starts_with("supabase/migrations/"))
        .cloned()
        .collect();
    if expected_migration_paths != migration_paths {
        return Err(UpdateFailure::new("incomplete_migration_inventory"));
    }

    Ok(by_path)
}

fn expected_files_from_manifest(manifest: &Value) -> OrchestratorResult<ExpectedFiles> {
    let by_path = validate_manifest(manifest)?;
    let mut expected = ExpectedFiles::new();
    for (path, item) in by_path {
        let size = item
            .get("size")
            .and_then(Value::as_u64)
            .ok_or_else(|| UpdateFailure::new("invalid_release_file_size_or_duplicate"))?;
        let sha256 = item
            .get("sha256")
            .and_then(Value::as_str)
            .ok_or_else(|| UpdateFailure::new("invalid_release_file_hash"))?
            .to_owned();
        expected.insert(path, ExpectedEntry { size, sha256 });
    }
    Ok(expected)
}

fn selfhost_unique_keys() -> Vec<&'static str> {
    let mut unique = vec![
        "PORTAL_RUST_RUNTIME",
        "PORTAL_RUST_STORAGE_ONLY",
        "PORTAL_RUST_NATIVE_ONLY",
        "PORTAL_RUST_CHECKPOINT_SHA256",
        "PORTAL_RUST_DB_GUARD_SHA256",
        "PORTAL_RUST_REMOVAL_",
        "PORTAL_RUST_NOTICE_DELIVERY",
        "PORTAL_RUST_WEBHOOK_DELIVERY",
        "PORTAL_RUST_PUSH_DELIVERY",
        "PORTAL_RUST_MAIL_WORKER",
        "PORTAL_RUST_WEBHOOK_WORKER",
    ];
    unique.extend_from_slice(&gateway::NATIVE_ONLY_INGRESS_FLAGS);
    unique
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct HostSwitches {
    pub(crate) storage_only: bool,
    pub(crate) no_edge: bool,
    pub(crate) all_edge_handlers_native: bool,
    pub(crate) removal_accounts: bool,
    pub(crate) deliveries: BTreeSet<String>,
    pub(crate) workers: BTreeSet<String>,
    pub(crate) edge_groups: BTreeSet<String>,
}

impl HostSwitches {
    pub(crate) fn compose_profile(&self) -> ComposeProfile {
        ComposeProfile {
            no_edge: self.no_edge,
            all_edge_handlers_native: self.all_edge_handlers_native,
            removal_accounts: self.removal_accounts,
        }
    }

    pub(crate) fn from_config(config: &UpdaterConfig) -> OrchestratorResult<Self> {
        let unique = selfhost_unique_keys();
        let env = config.read_selfhost_env(&unique)?;
        let web_path = config.private_dir.join("web.env");
        let web = match fs::symlink_metadata(&web_path) {
            Ok(_) => Some(config::read_environment_file(&web_path, &unique)?),
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(_) => return Err(UpdateFailure::new("invalid_private_environment")),
        };
        Self::from_env_maps(&env, web.as_ref())
    }

    pub(crate) fn from_env_maps(
        env: &BTreeMap<String, String>,
        web: Option<&BTreeMap<String, String>>,
    ) -> OrchestratorResult<Self> {
        let parse_opt_flag =
            |map: &BTreeMap<String, String>, key: &str| match map.get(key).map(String::as_str) {
                None => Ok(None),
                Some("0") => Ok(Some(false)),
                Some("1") => Ok(Some(true)),
                Some(_) => Err(UpdateFailure::new("native_only_configuration_mismatch")),
            };

        let storage_only = parse_opt_flag(env, "PORTAL_RUST_STORAGE_ONLY")?.unwrap_or(false);
        let no_edge = parse_opt_flag(env, "PORTAL_RUST_NO_EDGE")?.unwrap_or(false);
        if no_edge && !storage_only {
            return Err(UpdateFailure::new("native_only_configuration_mismatch"));
        }

        let native_only = parse_opt_flag(env, "PORTAL_RUST_NATIVE_ONLY")?;
        if storage_only && native_only == Some(false) {
            return Err(UpdateFailure::new("native_only_configuration_mismatch"));
        }

        let removal_accounts = parse_opt_flag(env, "PORTAL_RUST_REMOVAL_ACCOUNT")?.unwrap_or(false);
        let _ = parse_opt_flag(env, "PORTAL_RUST_REMOVAL_WORKER")?;

        let mut ingress_vals = BTreeMap::new();
        for &flag in &gateway::NATIVE_ONLY_INGRESS_FLAGS {
            let val = parse_opt_flag(env, flag)?;
            if val == Some(true) && !storage_only {
                return Err(UpdateFailure::new("native_only_configuration_mismatch"));
            }
            ingress_vals.insert(flag, val);
        }

        let mut delivery_vals = BTreeMap::new();
        for &(key, label) in &[
            ("PORTAL_RUST_NOTICE_DELIVERY", "notices"),
            ("PORTAL_RUST_WEBHOOK_DELIVERY", "webhook"),
            ("PORTAL_RUST_PUSH_DELIVERY", "push"),
        ] {
            let val = parse_opt_flag(env, key)?;
            if val == Some(true) && !storage_only {
                return Err(UpdateFailure::new("native_only_configuration_mismatch"));
            }
            delivery_vals.insert(label, val);
        }

        let mut worker_vals = BTreeMap::new();
        for &(key, label) in &[
            ("PORTAL_RUST_MAIL_WORKER", "mail"),
            ("PORTAL_RUST_WEBHOOK_WORKER", "webhook"),
        ] {
            worker_vals.insert(label, parse_opt_flag(env, key)?);
        }

        if let Some(web_map) = web {
            let web_has_rust_flags = web_map.keys().any(|k| k.starts_with("PORTAL_RUST_"));
            let web_storage = parse_opt_flag(web_map, "PORTAL_RUST_STORAGE_ONLY")?;
            let web_native = parse_opt_flag(web_map, "PORTAL_RUST_NATIVE_ONLY")?;
            if storage_only || web_has_rust_flags {
                if web_storage.unwrap_or(false) != storage_only {
                    return Err(UpdateFailure::new("native_only_configuration_mismatch"));
                }
                if (native_only.is_some() || web_native.is_some())
                    && web_native.unwrap_or(false) != native_only.unwrap_or(false)
                {
                    return Err(UpdateFailure::new("native_only_configuration_mismatch"));
                }
                for &flag in &gateway::NATIVE_ONLY_INGRESS_FLAGS {
                    let web_val = parse_opt_flag(web_map, flag)?;
                    if web_val.unwrap_or(false) != ingress_vals[flag].unwrap_or(false) {
                        return Err(UpdateFailure::new("native_only_configuration_mismatch"));
                    }
                }
            }
        }

        let any_explicit_ingress_zero = ingress_vals.values().any(|v| *v == Some(false));
        let all_explicit_ingress_one = gateway::NATIVE_ONLY_INGRESS_FLAGS[1..]
            .iter()
            .all(|flag| ingress_vals[flag] == Some(true));
        let all_edge_handlers_native = if storage_only && no_edge {
            !any_explicit_ingress_zero
        } else {
            storage_only && all_explicit_ingress_one && removal_accounts
        };

        let mut deliveries = BTreeSet::new();
        for (label, val) in delivery_vals {
            let enabled = if storage_only && no_edge {
                val != Some(false)
            } else {
                val == Some(true)
            };
            if enabled {
                deliveries.insert(label.to_owned());
            }
        }

        let mut workers = BTreeSet::new();
        for (label, val) in worker_vals {
            let enabled = if storage_only && no_edge {
                val != Some(false)
            } else {
                val == Some(true)
            };
            if enabled {
                workers.insert(label.to_owned());
            }
        }

        let mut edge_groups = BTreeSet::new();
        if storage_only {
            if no_edge && all_edge_handlers_native {
                for &(group, _) in config::EDGE_GROUP_DIGESTS {
                    edge_groups.insert(group.to_owned());
                }
            } else {
                let is_on = |flag: &str| ingress_vals.get(flag).copied().flatten() == Some(true);
                for &(flag, group) in &[
                    ("PORTAL_RUST_WEBSITE_INGRESS", "website"),
                    ("PORTAL_RUST_PORTAL_INGRESS", "portal"),
                    ("PORTAL_RUST_LOGIN_INGRESS", "login"),
                    ("PORTAL_RUST_INVITE_INGRESS", "invite"),
                    ("PORTAL_RUST_INTEGRATION_INGRESS", "integration"),
                    ("PORTAL_RUST_LTI_INGRESS", "lti"),
                    ("PORTAL_RUST_LTI_FULL_INGRESS", "lti_full"),
                    ("PORTAL_RUST_DOCUMENTS_INGRESS", "documents"),
                    ("PORTAL_RUST_BRANDING_INGRESS", "branding"),
                    ("PORTAL_RUST_MAIL_ADMIN_INGRESS", "mail_admin"),
                ] {
                    if is_on(flag) {
                        edge_groups.insert(group.to_owned());
                    }
                }
                if is_on("PORTAL_RUST_PORTAL_INGRESS")
                    && is_on("PORTAL_RUST_INVITE_INGRESS")
                    && is_on("PORTAL_RUST_ACCOUNT_INVITES_INGRESS")
                    && is_on("PORTAL_RUST_ACCOUNT_CREATE_INGRESS")
                    && is_on("PORTAL_RUST_DELETIONS_INGRESS")
                    && removal_accounts
                {
                    edge_groups.insert("direct_accounts".to_owned());
                }
            }
        }

        Ok(Self {
            storage_only,
            no_edge,
            all_edge_handlers_native,
            removal_accounts,
            deliveries,
            workers,
            edge_groups,
        })
    }
}

/// Match `publicBuild` URL and publishable-key SHA-256 against `private/selfhost.env`.
pub(crate) fn verify_public_build(
    config: &UpdaterConfig,
    manifest: &Value,
) -> OrchestratorResult<BTreeMap<String, String>> {
    let unique = selfhost_unique_keys();
    let env = config.read_selfhost_env(&unique)?;
    let expected = env
        .get("SUPABASE_PUBLISHABLE_KEY")
        .map(String::as_str)
        .unwrap_or("");
    let url = env
        .get("SUPABASE_PUBLIC_URL")
        .map(String::as_str)
        .unwrap_or("");
    if !expected.starts_with("sb_publishable_") || !url.starts_with("https://") {
        return Err(UpdateFailure::new("invalid_instance_public_configuration"));
    }
    let build = manifest
        .get("publicBuild")
        .and_then(Value::as_object)
        .ok_or_else(|| UpdateFailure::new("missing_public_build_identity"))?;
    let build_url = build.get("apiUrl").and_then(Value::as_str);
    let build_sha = build.get("publishableKeySha256").and_then(Value::as_str);
    let actual_sha = config::sha256_hex(expected.as_bytes());
    if build_url != Some(url) || build_sha != Some(actual_sha.as_str()) {
        return Err(UpdateFailure::new("release_public_configuration_mismatch"));
    }
    Ok(env)
}

/// Parse compatibility database collation inventory rows (matching `updater.py:compatibility_collations`).
pub(crate) fn compatibility_collations(raw: &str) -> OrchestratorResult<Vec<String>> {
    let mut changed = Vec::new();
    let mut seen = BTreeSet::new();
    for line in raw.split('\n').filter(|_| !raw.is_empty()) {
        let row: Value = serde_json::from_str(line)
            .map_err(|_| UpdateFailure::new("invalid_database_inventory"))?;
        let arr = row
            .as_array()
            .filter(|a| a.len() == 5)
            .ok_or_else(|| UpdateFailure::new("invalid_database_inventory"))?;
        let name = arr[0]
            .as_str()
            .ok_or_else(|| UpdateFailure::new("invalid_database_inventory"))?;
        if name.is_empty()
            || name.len() > 63
            || name.contains('\0')
            || seen.contains(name)
            || seen.len() >= 4096
        {
            return Err(UpdateFailure::new("invalid_database_inventory"));
        }
        let allowed = arr[1]
            .as_bool()
            .ok_or_else(|| UpdateFailure::new("invalid_database_inventory"))?;
        let _template = arr[2]
            .as_bool()
            .ok_or_else(|| UpdateFailure::new("invalid_database_inventory"))?;
        let parse_opt_str = |v: &Value| -> OrchestratorResult<Option<String>> {
            if v.is_null() {
                Ok(None)
            } else if let Some(s) = v.as_str() {
                Ok(Some(s.to_owned()))
            } else {
                Err(UpdateFailure::new("invalid_database_inventory"))
            }
        };
        let stored = parse_opt_str(&arr[3])?;
        let actual = parse_opt_str(&arr[4])?;
        seen.insert(name.to_owned());
        if stored.is_some() && stored != actual {
            if !allowed || !is_valid_db_identifier(name) {
                return Err(UpdateFailure::new(
                    "collation_rebuild_requires_operator_review",
                ));
            }
            changed.push(name.to_owned());
        }
    }
    if !seen.contains("postgres") {
        return Err(UpdateFailure::new("invalid_database_inventory"));
    }
    Ok(changed)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OwnedRuntimePaths {
    pub(crate) delivery: Vec<String>,
    pub(crate) edge: Vec<String>,
}

pub(crate) fn owned_runtime_paths(runtime_files: &[String]) -> OwnedRuntimePaths {
    let vendor = "supabase/functions/course-documents/vendor/pdf-runtime.js";
    let mut delivery = Vec::new();
    let mut edge = Vec::new();
    for name in runtime_files {
        if gateway::LEGACY_DELIVERY_FILES.contains(&name.as_str())
            || gateway::LEGACY_RELAY_INPUTS.contains(&name.as_str())
        {
            delivery.push(name.clone());
        }
        if EDGE_RUNTIME.contains(&name.as_str())
            || name == vendor
            || (name.starts_with("supabase/functions/") && name.ends_with(".ts"))
        {
            edge.push(name.clone());
        }
    }
    OwnedRuntimePaths { delivery, edge }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ActivationPlanResult {
    pub(crate) mode: String,
    pub(crate) controller_changed: bool,
    pub(crate) recreate_web: bool,
    pub(crate) runtime_files: Vec<String>,
    pub(crate) inventory: OwnedRuntimePaths,
}

/// Validate canonical `--plan-activation-v2` JSON output from the candidate sandbox.
pub(crate) fn activation_inventory(
    result: &[u8],
    runtime_files: &[String],
) -> OrchestratorResult<(String, bool, bool, OwnedRuntimePaths)> {
    if result.len() > MAX_ACTIVATION_PLAN_BYTES {
        return Err(UpdateFailure::new("invalid_native_activation_plan"));
    }
    let parsed: BTreeMap<String, Value> = serde_json::from_slice(result)
        .map_err(|_| UpdateFailure::new("invalid_native_activation_plan"))?;
    let expected_keys: BTreeSet<&str> = ["delivery", "edge", "plan"].into_iter().collect();
    let actual_keys: BTreeSet<&str> = parsed.keys().map(String::as_str).collect();
    if actual_keys != expected_keys {
        return Err(UpdateFailure::new("invalid_native_activation_plan"));
    }
    let canonical = serde_json::to_vec(&parsed)
        .map_err(|_| UpdateFailure::new("invalid_native_activation_plan"))?;
    if canonical.as_slice() != result {
        return Err(UpdateFailure::new("invalid_native_activation_plan"));
    }
    let plan_str = parsed
        .get("plan")
        .and_then(Value::as_str)
        .ok_or_else(|| UpdateFailure::new("invalid_native_activation_plan"))?;
    let parts: Vec<&str> = plan_str.split(' ').collect();
    if parts.len() != 4 || parts[0] != "activation-v1" {
        return Err(UpdateFailure::new("invalid_native_activation_plan"));
    }
    let mode = match parts[1] {
        "full" | "site_controller" => parts[1].to_owned(),
        _ => return Err(UpdateFailure::new("invalid_native_activation_plan")),
    };
    let parse_bit = |s: &str| -> OrchestratorResult<bool> {
        match s {
            "0" => Ok(false),
            "1" => Ok(true),
            _ => Err(UpdateFailure::new("invalid_native_activation_plan")),
        }
    };
    let controller = parse_bit(parts[2])?;
    let recreate = parse_bit(parts[3])?;

    let to_vec_str = |key: &str| -> OrchestratorResult<Vec<String>> {
        let arr = parsed
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| UpdateFailure::new("invalid_native_activation_plan"))?;
        arr.iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| UpdateFailure::new("invalid_native_activation_plan"))
            })
            .collect()
    };
    let inv = OwnedRuntimePaths {
        delivery: to_vec_str("delivery")?,
        edge: to_vec_str("edge")?,
    };
    if inv != owned_runtime_paths(runtime_files) {
        return Err(UpdateFailure::new("invalid_native_activation_plan"));
    }
    Ok((mode, controller, recreate, inv))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReleaseFacts {
    pub(crate) files: BTreeMap<String, bool>,
    pub(crate) previous: Vec<String>,
    pub(crate) observations: Vec<(String, bool)>,
}

/// Compare candidate runtime paths against installed files on disk without following symlinks.
pub(crate) fn compute_release_facts(
    config: &UpdaterConfig,
    state: &StateMap,
    manifest: &Value,
    omitted: &BTreeSet<String>,
    native_compose: bool,
    storage_only: bool,
) -> OrchestratorResult<(ReleaseFacts, BTreeMap<String, String>)> {
    let previous_deferred = parse_string_map(
        state.get("deferredEdgeHashes"),
        "invalid_installed_edge_inventory",
    )?;
    let file_items = manifest
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| UpdateFailure::new("invalid_release_file_list"))?;
    let mut files = BTreeMap::new();
    let mut incoming_keys = BTreeSet::new();

    for item in file_items {
        let name = item
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| UpdateFailure::new("unsafe_release_path"))?;
        if omitted.contains(name) || name.starts_with("site/") {
            continue;
        }
        incoming_keys.insert(name.to_owned());
        let item_sha = item
            .get("sha256")
            .and_then(Value::as_str)
            .ok_or_else(|| UpdateFailure::new("invalid_release_file_hash"))?;
        let item_size = item
            .get("size")
            .and_then(Value::as_u64)
            .ok_or_else(|| UpdateFailure::new("invalid_release_file_size_or_duplicate"))?;

        compose::guard_reintroduced_file(&config.source_dir, &previous_deferred, name, item_sha)?;

        let target = compose::no_symlink_under(&config.source_dir, name)?;

        let matches = match fs::symlink_metadata(&target) {
            Ok(meta)
                if !meta.file_type().is_symlink() && meta.is_file() && meta.len() == item_size =>
            {
                compose::digest_file(&target)? == item_sha
            }
            _ => false,
        };
        files.insert(name.to_owned(), matches);
    }

    let previous_raw = match state.get("installedRuntimeFiles") {
        None => Vec::new(),
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            let mut seen = BTreeSet::new();
            for v in arr {
                let s = v
                    .as_str()
                    .ok_or_else(|| UpdateFailure::new("invalid_installed_runtime_inventory"))?;
                if !config::allowed_release_path(s)
                    || s.starts_with("site/")
                    || s == config::CONTROLLER
                    || !seen.insert(s.to_owned())
                {
                    return Err(UpdateFailure::new("invalid_installed_runtime_inventory"));
                }
                out.push(s.to_owned());
            }
            out.sort();
            out
        }
        Some(_) => return Err(UpdateFailure::new("invalid_installed_runtime_inventory")),
    };

    let (deferred, observations) = compose::deferred_edge_files(
        &config.source_dir,
        &previous_deferred,
        omitted,
        &incoming_keys,
        native_compose,
        storage_only,
    )?;

    if previous_raw.iter().any(|p| deferred.contains_key(p)) {
        return Err(UpdateFailure::new("invalid_installed_edge_inventory"));
    }

    Ok((
        ReleaseFacts {
            files,
            previous: previous_raw,
            observations,
        },
        deferred,
    ))
}

fn parse_string_map(
    value: Option<&Value>,
    err_code: &'static str,
) -> OrchestratorResult<BTreeMap<String, String>> {
    match value {
        None => Ok(BTreeMap::new()),
        Some(Value::Object(obj)) => {
            let mut out = BTreeMap::new();
            for (k, v) in obj {
                let s = v.as_str().ok_or_else(|| UpdateFailure::new(err_code))?;
                out.insert(k.clone(), s.to_owned());
            }
            Ok(out)
        }
        Some(_) => Err(UpdateFailure::new(err_code)),
    }
}

fn is_valid_update_backup_dir_name(dir: &str, expected_commit: Option<&str>) -> bool {
    let bytes = dir.as_bytes();
    // Format: YYYYMMDDTHHMMSSZ-<12-hex>-<8-hex> (length 16 + 1 + 12 + 1 + 8 = 38)
    if bytes.len() != 38 || !dir.is_ascii() {
        return false;
    }
    let prefix_ok = match expected_commit {
        Some(commit) => commit.is_ascii() && commit.len() >= 12 && dir[17..29] == commit[..12],
        None => config::is_lower_hex(&dir[17..29], 12),
    };
    bytes[..8].iter().all(u8::is_ascii_digit)
        && bytes[8] == b'T'
        && bytes[9..15].iter().all(u8::is_ascii_digit)
        && bytes[15] == b'Z'
        && bytes[16] == b'-'
        && prefix_ok
        && bytes[29] == b'-'
        && config::is_lower_hex(&dir[30..38], 8)
}

/// Validate a `luminovia-automatic-update-backup-v1` manifest matching `maintenance::update_backup`.
pub(crate) fn validate_update_backup_manifest(
    manifest: &Value,
    dir_name: Option<&str>,
    expected_commit: Option<&str>,
) -> OrchestratorResult<BTreeMap<String, (String, u64)>> {
    let invalid = || UpdateFailure::new("invalid_update_backup_manifest");
    let obj = manifest.as_object().ok_or_else(invalid)?;
    if obj.get("format").and_then(Value::as_str) != Some(UPDATE_BACKUP_FORMAT)
        || obj.get("status").and_then(Value::as_str) != Some("complete")
        || obj.get("quiescence").and_then(Value::as_str) != Some("backend writer services stopped")
        || obj.get("offSite").and_then(Value::as_bool) != Some(false)
        || obj
            .get("configurationSecretsIncluded")
            .and_then(Value::as_bool)
            != Some(false)
    {
        return Err(invalid());
    }
    let commit = obj
        .get("commit")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    if !is_sha40(commit) || expected_commit.is_some_and(|exp| exp != commit) {
        return Err(invalid());
    }
    if let Some(name) = dir_name
        && !is_valid_update_backup_dir_name(name, Some(commit))
    {
        return Err(invalid());
    }
    let created_at = obj
        .get("createdAt")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    if created_at.parse::<Timestamp>().is_err() {
        return Err(invalid());
    }
    let artifacts = obj
        .get("artifacts")
        .and_then(Value::as_object)
        .ok_or_else(invalid)?;
    if artifacts.len() != UPDATE_BACKUP_ARTIFACTS.len() {
        return Err(invalid());
    }
    let mut parsed = BTreeMap::new();
    for name in UPDATE_BACKUP_ARTIFACTS {
        let entry = artifacts
            .get(name)
            .and_then(Value::as_object)
            .ok_or_else(invalid)?;
        if entry.len() != 2 {
            return Err(invalid());
        }
        let sha = entry
            .get("sha256")
            .and_then(Value::as_str)
            .filter(|s| is_sha256_hex(s))
            .ok_or_else(invalid)?;
        let size = entry
            .get("size")
            .and_then(Value::as_u64)
            .filter(|&n| n > 0)
            .ok_or_else(invalid)?;
        parsed.insert(name.to_owned(), (sha.to_owned(), size));
    }
    Ok(parsed)
}

fn verify_private_backup_artifact(
    path: &Path,
    expected_sha256: &str,
    expected_size: u64,
) -> OrchestratorResult<()> {
    let invalid = || UpdateFailure::new("invalid_update_backup_artifact");
    let before = fs::symlink_metadata(path).map_err(|_| invalid())?;
    if before.file_type().is_symlink() || !before.is_file() || before.len() != expected_size {
        return Err(invalid());
    }
    #[cfg(unix)]
    {
        let euid = rustix::process::geteuid().as_raw();
        if before.uid() != euid || (before.mode() & 0o077) != 0 || before.nlink() != 1 {
            return Err(invalid());
        }
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let mut file = opts.open(path).map_err(|_| invalid())?;
    let opened = file.metadata().map_err(|_| invalid())?;
    if !opened.is_file() || opened.len() != expected_size {
        return Err(invalid());
    }
    #[cfg(unix)]
    {
        let euid = rustix::process::geteuid().as_raw();
        if opened.uid() != euid
            || (opened.mode() & 0o077) != 0
            || opened.nlink() != 1
            || opened.dev() != before.dev()
            || opened.ino() != before.ino()
        {
            return Err(invalid());
        }
    }
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf).map_err(|_| invalid())?;
        if n == 0 {
            break;
        }
        total = total.checked_add(n as u64).ok_or_else(invalid)?;
        hasher.update(&buf[..n]);
    }
    if total != expected_size {
        return Err(invalid());
    }
    let actual_sha = luminovia_domain::hex::encode_lower(&hasher.finalize());
    if actual_sha != expected_sha256 {
        return Err(invalid());
    }
    Ok(())
}

/// Validate an on-disk `luminovia-automatic-update-backup-v1` directory, manifest, and artifacts.
pub(crate) fn validate_update_backup_dir(
    backup_dir: &Path,
    expected_commit: Option<&str>,
) -> OrchestratorResult<Value> {
    let invalid = || UpdateFailure::new("invalid_update_backup_manifest");
    let meta = fs::symlink_metadata(backup_dir).map_err(|_| invalid())?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(invalid());
    }
    #[cfg(unix)]
    {
        let euid = rustix::process::geteuid().as_raw();
        if meta.uid() != euid || (meta.mode() & 0o077) != 0 {
            return Err(invalid());
        }
    }
    let dir_name = backup_dir
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(invalid)?;
    let manifest_path = backup_dir.join("manifest.json");
    #[cfg(unix)]
    {
        let m_meta = fs::symlink_metadata(&manifest_path).map_err(|_| invalid())?;
        let euid = rustix::process::geteuid().as_raw();
        if m_meta.file_type().is_symlink()
            || !m_meta.is_file()
            || m_meta.uid() != euid
            || (m_meta.mode() & 0o077) != 0
            || m_meta.nlink() != 1
        {
            return Err(invalid());
        }
    }
    let raw = read_plain_limited(
        &manifest_path,
        MAX_STATE_BYTES,
        "invalid_update_backup_manifest",
    )?;
    let manifest: Value = serde_json::from_slice(&raw).map_err(|_| invalid())?;
    let artifacts = validate_update_backup_manifest(&manifest, Some(dir_name), expected_commit)?;
    for (name, (sha, size)) in artifacts {
        verify_private_backup_artifact(&backup_dir.join(name), &sha, size)?;
    }
    Ok(manifest)
}

fn validate_backup_receipt_json(bytes: &[u8], commit: &str) -> OrchestratorResult<String> {
    let val: Value = serde_json::from_slice(bytes)
        .map_err(|_| UpdateFailure::new("invalid_native_backup_receipt"))?;
    let obj = val
        .as_object()
        .ok_or_else(|| UpdateFailure::new("invalid_native_backup_receipt"))?;
    if obj.get("status").and_then(Value::as_str) != Some("complete")
        || obj.get("commit").and_then(Value::as_str) != Some(commit)
    {
        return Err(UpdateFailure::new("invalid_native_backup_receipt"));
    }
    let dir = obj
        .get("directory")
        .and_then(Value::as_str)
        .ok_or_else(|| UpdateFailure::new("invalid_native_backup_receipt"))?;
    if !is_valid_update_backup_dir_name(dir, Some(commit)) {
        return Err(UpdateFailure::new("invalid_native_backup_receipt"));
    }
    Ok(dir.to_owned())
}

fn validate_checkpoint_receipt_json(
    bytes: &[u8],
    expected_status: &str,
    identity: Option<&str>,
) -> OrchestratorResult<String> {
    let val: Value = serde_json::from_slice(bytes)
        .map_err(|_| UpdateFailure::new("invalid_native_checkpoint_receipt"))?;
    let obj = val
        .as_object()
        .ok_or_else(|| UpdateFailure::new("invalid_native_checkpoint_receipt"))?;
    if obj.get("status").and_then(Value::as_str) != Some(expected_status) {
        return Err(UpdateFailure::new("invalid_native_checkpoint_receipt"));
    }
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| UpdateFailure::new("invalid_native_checkpoint_receipt"))?;
    if !config::is_lower_hex(id, 32) || identity.is_some_and(|exp| exp != id) {
        return Err(UpdateFailure::new("invalid_native_checkpoint_receipt"));
    }
    Ok(id.to_owned())
}

#[cfg(unix)]
fn verify_database_guard_file(expected_sha256: &str) -> OrchestratorResult<PathBuf> {
    if !is_sha256_hex(expected_sha256) {
        return Err(UpdateFailure::new("unsafe_native_database_guard"));
    }
    let guard = PathBuf::from(NATIVE_DATABASE_GUARD_PATH);
    for dir in guard.ancestors().skip(1) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let info = fs::symlink_metadata(dir)
            .map_err(|_| UpdateFailure::new("unsafe_native_database_guard"))?;
        if info.file_type().is_symlink()
            || !info.is_dir()
            || info.uid() != REVIEWED_ROOT_UID
            || (info.mode() & 0o022) != 0
        {
            return Err(UpdateFailure::new("unsafe_native_database_guard"));
        }
    }
    let info = fs::symlink_metadata(&guard)
        .map_err(|_| UpdateFailure::new("unsafe_native_database_guard"))?;
    if info.file_type().is_symlink()
        || !info.is_file()
        || info.uid() != REVIEWED_ROOT_UID
        || info.nlink() != 1
        || (info.mode() & 0o777) != 0o700
    {
        return Err(UpdateFailure::new("unsafe_native_database_guard"));
    }
    let actual = compose::digest_file(&guard)
        .map_err(|_| UpdateFailure::new("unsafe_native_database_guard"))?;
    if actual != expected_sha256 {
        return Err(UpdateFailure::new("unsafe_native_database_guard"));
    }
    Ok(guard)
}

#[cfg(not(unix))]
fn verify_database_guard_file(_expected_sha256: &str) -> OrchestratorResult<PathBuf> {
    Err(UpdateFailure::new("unsafe_native_database_guard"))
}

fn read_plain_limited(
    path: &Path,
    max_bytes: u64,
    err_code: &'static str,
) -> OrchestratorResult<Vec<u8>> {
    let meta = fs::symlink_metadata(path).map_err(|_| UpdateFailure::new(err_code))?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > max_bytes {
        return Err(UpdateFailure::new(err_code));
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let file = opts.open(path).map_err(|_| UpdateFailure::new(err_code))?;
    let mut buf = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(|_| UpdateFailure::new(err_code))?;
    if buf.len() as u64 > max_bytes {
        return Err(UpdateFailure::new(err_code));
    }
    Ok(buf)
}

fn read_build_json(tree: &Path) -> OrchestratorResult<Option<Value>> {
    let path = match compose::no_symlink_under(tree, "deploy/hostinger/rust/build.json") {
        Ok(p) => p,
        Err(_) => return Err(UpdateFailure::new("invalid_native_build")),
    };
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            let bytes = read_plain_limited(&path, MAX_BUILD_JSON_BYTES, "invalid_native_build")?;
            let val: Value = serde_json::from_slice(&bytes)
                .map_err(|_| UpdateFailure::new("invalid_native_build"))?;
            Ok(Some(val))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(UpdateFailure::new("invalid_native_build")),
    }
}

/// Validate the staged candidate `luminovia-maintenance` binary against `build.json`.
pub(crate) fn verify_candidate_verifier(
    tree: &Path,
    expected_root_uid: u32,
) -> OrchestratorResult<PathBuf> {
    let Some(build) =
        read_build_json(tree).map_err(|_| UpdateFailure::new("invalid_storage_verifier"))?
    else {
        return Err(UpdateFailure::new("invalid_storage_verifier"));
    };
    let binaries = build
        .get("binaries")
        .and_then(Value::as_array)
        .ok_or_else(|| UpdateFailure::new("invalid_storage_verifier"))?;
    let entry = binaries
        .iter()
        .find(|item| item.get("path").and_then(Value::as_str) == Some(VERIFIER_REL_PATH))
        .ok_or_else(|| UpdateFailure::new("invalid_storage_verifier"))?;
    let expected_sha = entry
        .get("sha256")
        .and_then(Value::as_str)
        .filter(|s| is_sha256_hex(s))
        .ok_or_else(|| UpdateFailure::new("invalid_storage_verifier"))?;
    let expected_size = entry
        .get("size")
        .and_then(Value::as_u64)
        .ok_or_else(|| UpdateFailure::new("invalid_storage_verifier"))?;

    let verifier = compose::no_symlink_under(tree, VERIFIER_REL_PATH)
        .map_err(|_| UpdateFailure::new("invalid_storage_verifier"))?;
    let meta = fs::symlink_metadata(&verifier)
        .map_err(|_| UpdateFailure::new("invalid_storage_verifier"))?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() != expected_size {
        return Err(UpdateFailure::new("invalid_storage_verifier"));
    }
    #[cfg(unix)]
    {
        if meta.nlink() != 1 || meta.uid() != expected_root_uid || (meta.mode() & 0o022) != 0 {
            return Err(UpdateFailure::new("invalid_storage_verifier"));
        }
    }
    #[cfg(not(unix))]
    let _ = expected_root_uid;

    let actual = compose::digest_file(&verifier)
        .map_err(|_| UpdateFailure::new("invalid_storage_verifier"))?;
    if actual != expected_sha {
        return Err(UpdateFailure::new("invalid_storage_verifier"));
    }
    #[cfg(unix)]
    if (meta.mode() & 0o001) == 0 {
        fs::set_permissions(&verifier, fs::Permissions::from_mode(0o755))
            .map_err(|_| UpdateFailure::new("invalid_storage_verifier"))?;
    }
    Ok(verifier)
}

fn ensure_public_parent_dirs(
    base: &Path,
    relative: &str,
    err_code: &'static str,
) -> OrchestratorResult<()> {
    let Some(parent_rel) = Path::new(relative).parent() else {
        return Ok(());
    };
    let mut current = base.to_path_buf();
    for component in parent_rel.components() {
        let Component::Normal(part) = component else {
            return Err(UpdateFailure::new(err_code));
        };
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(UpdateFailure::new(err_code));
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|_| UpdateFailure::new(err_code))?;
                #[cfg(unix)]
                fs::set_permissions(&current, fs::Permissions::from_mode(0o755))
                    .map_err(|_| UpdateFailure::new(err_code))?;
            }
            Err(_) => return Err(UpdateFailure::new(err_code)),
        }
        #[cfg(unix)]
        {
            // Keep runtime/binary source directories world-readable/traversable
            // for non-root units even when luminovia-update.service uses UMask=0077.
            let mode = fs::symlink_metadata(&current)
                .map_err(|_| UpdateFailure::new(err_code))?
                .permissions()
                .mode();
            if (mode & 0o022) == 0 && (mode & 0o7000) == 0 && (mode & 0o777) != 0o755 {
                fs::set_permissions(&current, fs::Permissions::from_mode(0o755))
                    .map_err(|_| UpdateFailure::new(err_code))?;
            }
        }
    }
    Ok(())
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        fs::symlink_metadata(path)
            .is_ok_and(|meta| meta.is_file() && (meta.permissions().mode() & 0o111) != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

#[derive(Debug, Clone, Default)]
struct ReleaseHandoff {
    native_compose: bool,
    native_relay: bool,
    function_only: bool,
    delivery_only: bool,
    delivery_plan: bool,
}

/// Abstract host/runtime driver enabling both real production execution and offline fake testing.
pub(crate) trait HostDriver {
    fn preflight_uploads<'a>(&'a self, origin: &'a str) -> BoxFuture<'a, OrchestratorResult<()>>;
    fn now_utc(&self) -> Timestamp;
    fn reboot_pending(&self) -> bool;
    fn maintenance_lock_path(&self) -> &Path;
    fn expected_root_uid(&self) -> u32;
    fn disk_free_bytes(&self, path: &Path) -> OrchestratorResult<u64>;

    fn os_updates_busy(&mut self) -> BoxFuture<'_, OrchestratorResult<bool>>;
    fn fetch_main_commit(&mut self) -> BoxFuture<'_, OrchestratorResult<String>>;
    fn fetch_release_for_commit<'a>(
        &'a mut self,
        commit: &'a str,
        require_prerelease: bool,
    ) -> BoxFuture<'a, OrchestratorResult<Option<ReleaseCandidate>>>;
    fn download_manifest<'a>(
        &'a mut self,
        url: &'a str,
        dest: &'a Path,
    ) -> BoxFuture<'a, OrchestratorResult<()>>;
    fn download_archive<'a>(
        &'a mut self,
        url: &'a str,
        dest: &'a Path,
        expected_sha256: &'a str,
        max_bytes: u64,
    ) -> BoxFuture<'a, OrchestratorResult<()>>;

    fn compose<'a>(
        &'a mut self,
        kind: ComposeKind,
        arguments: &'a [&'a str],
        tree: Option<&'a Path>,
        base_database: bool,
    ) -> BoxFuture<'a, OrchestratorResult<Vec<u8>>>;

    fn pull_runtime_images<'a>(
        &'a mut self,
        tree: &'a Path,
    ) -> BoxFuture<'a, OrchestratorResult<()>>;

    fn sql<'a>(
        &'a mut self,
        source: &'a str,
        database: &'a str,
        user: &'a str,
    ) -> BoxFuture<'a, OrchestratorResult<String>>;

    fn command<'a>(
        &'a mut self,
        program: &'a str,
        args: &'a [&'a str],
        stdin_data: Option<&'a [u8]>,
        timeout_secs: u64,
        error_code: &'static str,
    ) -> BoxFuture<'a, OrchestratorResult<Vec<u8>>>;

    fn health<'a>(
        &'a mut self,
        env: &'a BTreeMap<String, String>,
        expected_index: Option<&'a [u8]>,
        private_api: bool,
    ) -> BoxFuture<'a, OrchestratorResult<()>>;

    fn verify_database_guard(&self, expected_sha256: &str) -> OrchestratorResult<PathBuf> {
        verify_database_guard_file(expected_sha256)
    }

    fn configure_compose_profile(&mut self, _profile: ComposeProfile) {}

    fn sync_finance_service_dropin(&self) -> OrchestratorResult<()> {
        Ok(())
    }

    fn unpause_web_if_paused<'a>(&'a mut self) -> BoxFuture<'a, OrchestratorResult<bool>> {
        Box::pin(async move { Ok(false) })
    }

    fn run_candidate_verifier<'a>(
        &'a mut self,
        tree: &'a Path,
        args: &'a [&'a str],
        stdin_data: Option<&'a [u8]>,
        error_code: &'static str,
    ) -> BoxFuture<'a, OrchestratorResult<Vec<u8>>>;

    fn promote_symlink(&mut self, www_dir: &Path, target: &str) -> OrchestratorResult<()> {
        tarball::validate_release_symlink_target(target)?;
        let link = www_dir.join("current");
        if let Ok(meta) = fs::symlink_metadata(&link)
            && !meta.file_type().is_symlink()
        {
            return Err(UpdateFailure::new("static_current_must_be_release_symlink"));
        }
        tarball::atomic_swap_symlink(&link, target)?;
        Ok(())
    }

    fn read_current_symlink(&self, www_dir: &Path) -> OrchestratorResult<Option<String>> {
        let link = www_dir.join("current");
        match fs::symlink_metadata(&link) {
            Ok(meta) => {
                if !meta.file_type().is_symlink() {
                    return Err(UpdateFailure::new("static_current_must_be_release_symlink"));
                }
                let target = fs::read_link(&link)
                    .map_err(|_| UpdateFailure::new("unsafe_previous_release_target"))?;
                let target_str = target
                    .to_str()
                    .ok_or_else(|| UpdateFailure::new("unsafe_previous_release_target"))?;
                tarball::validate_release_symlink_target(target_str)
                    .map_err(|_| UpdateFailure::new("unsafe_previous_release_target"))?;
                Ok(Some(target_str.to_owned()))
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(UpdateFailure::new("unsafe_previous_release_target")),
        }
    }
}

/// Production host driver wired directly to `github`, `compose`, `migration`, and `config`.
pub(crate) struct SystemHostDriver {
    config: UpdaterConfig,
    github: Option<GitHubClient>,
    compose_profile: ComposeProfile,
    lock_path: PathBuf,
}

impl SystemHostDriver {
    pub(crate) fn new(config: UpdaterConfig) -> Self {
        Self {
            config,
            github: None,
            compose_profile: ComposeProfile::default(),
            lock_path: PathBuf::from(MAINTENANCE_LOCK_PATH),
        }
    }

    fn ensure_github(&mut self) -> OrchestratorResult<&GitHubClient> {
        if self.github.is_none() {
            self.github = Some(GitHubClient::new(&self.config)?);
        }
        self.github
            .as_ref()
            .ok_or_else(|| UpdateFailure::new("github_client_unavailable"))
    }
}

impl HostDriver for SystemHostDriver {
    fn preflight_uploads<'a>(&'a self, origin: &'a str) -> BoxFuture<'a, OrchestratorResult<()>> {
        Box::pin(async move {
            super::uploads::check(origin)
                .await
                .map_err(UpdateFailure::new)
        })
    }

    fn now_utc(&self) -> Timestamp {
        Timestamp::now()
    }

    fn reboot_pending(&self) -> bool {
        fs::symlink_metadata(REBOOT_PENDING_PATH).is_ok()
    }

    fn maintenance_lock_path(&self) -> &Path {
        &self.lock_path
    }

    fn expected_root_uid(&self) -> u32 {
        REVIEWED_ROOT_UID
    }

    fn disk_free_bytes(&self, path: &Path) -> OrchestratorResult<u64> {
        Ok(config::disk_free_bytes(path)?)
    }

    fn os_updates_busy(&mut self) -> BoxFuture<'_, OrchestratorResult<bool>> {
        Box::pin(async move { Ok(compose::os_updates_busy().await?) })
    }

    fn fetch_main_commit(&mut self) -> BoxFuture<'_, OrchestratorResult<String>> {
        Box::pin(async move {
            let gh = self.ensure_github()?;
            Ok(gh.fetch_main_commit().await?)
        })
    }

    fn fetch_release_for_commit<'a>(
        &'a mut self,
        commit: &'a str,
        require_prerelease: bool,
    ) -> BoxFuture<'a, OrchestratorResult<Option<ReleaseCandidate>>> {
        Box::pin(async move {
            let gh = self.ensure_github()?;
            Ok(gh
                .fetch_release_for_commit(commit, require_prerelease)
                .await?)
        })
    }

    fn download_manifest<'a>(
        &'a mut self,
        url: &'a str,
        dest: &'a Path,
    ) -> BoxFuture<'a, OrchestratorResult<()>> {
        Box::pin(async move {
            let gh = self.ensure_github()?;
            gh.download_release_manifest(url, dest).await?;
            Ok(())
        })
    }

    fn download_archive<'a>(
        &'a mut self,
        url: &'a str,
        dest: &'a Path,
        expected_sha256: &'a str,
        max_bytes: u64,
    ) -> BoxFuture<'a, OrchestratorResult<()>> {
        Box::pin(async move {
            let gh = self.ensure_github()?;
            gh.download_release_archive(url, dest, expected_sha256, max_bytes)
                .await?;
            Ok(())
        })
    }

    fn compose<'a>(
        &'a mut self,
        kind: ComposeKind,
        arguments: &'a [&'a str],
        tree: Option<&'a Path>,
        base_database: bool,
    ) -> BoxFuture<'a, OrchestratorResult<Vec<u8>>> {
        Box::pin(async move {
            let target_tree = tree.unwrap_or(&self.config.source_dir);
            Ok(compose::run_compose(
                &self.config.private_dir,
                target_tree,
                kind,
                &self.compose_profile,
                base_database,
                arguments,
            )
            .await?)
        })
    }

    fn pull_runtime_images<'a>(
        &'a mut self,
        tree: &'a Path,
    ) -> BoxFuture<'a, OrchestratorResult<()>> {
        Box::pin(async move {
            compose::pull_runtime_images(&self.config.private_dir, tree, &self.compose_profile)
                .await?;
            Ok(())
        })
    }

    fn sql<'a>(
        &'a mut self,
        source: &'a str,
        database: &'a str,
        user: &'a str,
    ) -> BoxFuture<'a, OrchestratorResult<String>> {
        Box::pin(async move {
            let out = compose::run_command(
                "/usr/bin/docker",
                &[
                    "exec",
                    "-i",
                    DB_CONTAINER,
                    "psql",
                    "-U",
                    user,
                    "-d",
                    database,
                    "-X",
                    "-qAt",
                    "-v",
                    "ON_ERROR_STOP=1",
                ],
                Some(source.as_bytes()),
                COMMAND_TIMEOUT_SECS,
                "subprocess_psql_failed",
            )
            .await?;
            let text =
                String::from_utf8(out).map_err(|_| UpdateFailure::new("subprocess_psql_failed"))?;
            Ok(text.trim().to_owned())
        })
    }

    fn command<'a>(
        &'a mut self,
        program: &'a str,
        args: &'a [&'a str],
        stdin_data: Option<&'a [u8]>,
        timeout_secs: u64,
        error_code: &'static str,
    ) -> BoxFuture<'a, OrchestratorResult<Vec<u8>>> {
        Box::pin(async move {
            Ok(compose::run_command(program, args, stdin_data, timeout_secs, error_code).await?)
        })
    }

    fn health<'a>(
        &'a mut self,
        env: &'a BTreeMap<String, String>,
        expected_index: Option<&'a [u8]>,
        private_api: bool,
    ) -> BoxFuture<'a, OrchestratorResult<()>> {
        Box::pin(async move {
            let api_public_url = env
                .get("SUPABASE_PUBLIC_URL")
                .map(String::as_str)
                .unwrap_or("");
            let publishable_key = env
                .get("SUPABASE_PUBLISHABLE_KEY")
                .map(String::as_str)
                .unwrap_or("");
            let portal_app_origin = env
                .get("PORTAL_APP_ORIGIN")
                .map(String::as_str)
                .unwrap_or("");
            let rust_runtime = match env
                .get("PORTAL_RUST_RUNTIME")
                .map(String::as_str)
                .unwrap_or("0")
            {
                "1" => true,
                "0" => false,
                _ => return Err(UpdateFailure::new("invalid_native_runtime_flag")),
            };
            let has_mail_relay = !gateway::mail_relay_services(&self.config.source_dir)
                .unwrap_or_default()
                .is_empty();
            compose::check_release_health(compose::ReleaseHealthParams {
                api_public_url,
                publishable_key,
                portal_app_origin,
                rust_runtime,
                private_api,
                no_edge: self.compose_profile.no_edge,
                has_mail_relay,
                expected_index,
            })
            .await?;
            Ok(())
        })
    }

    fn configure_compose_profile(&mut self, profile: ComposeProfile) {
        self.compose_profile = profile;
    }

    fn unpause_web_if_paused<'a>(&'a mut self) -> BoxFuture<'a, OrchestratorResult<bool>> {
        Box::pin(async move {
            let out = compose::run_command(
                "/usr/bin/docker",
                &[
                    "inspect",
                    "--type=container",
                    "--format",
                    "{{.State.Paused}}",
                    compose::WEB_CONTAINER,
                ],
                None,
                10,
                "web_pause_inspect_failed",
            )
            .await?;
            let text = std::str::from_utf8(&out)
                .map_err(|_| UpdateFailure::new("web_pause_inspect_failed"))?;
            if text.trim() != "true" {
                return Ok(false);
            }
            compose::run_command(
                "/usr/bin/docker",
                &["unpause", compose::WEB_CONTAINER],
                None,
                15,
                "web_unpause_failed",
            )
            .await?;
            Ok(true)
        })
    }

    fn sync_finance_service_dropin(&self) -> OrchestratorResult<()> {
        sync_finance_service_dropin_at(
            Path::new("/etc/systemd/system"),
            Path::new("/run/systemd/system"),
        )
        .map(|_| ())
    }

    fn run_candidate_verifier<'a>(
        &'a mut self,
        tree: &'a Path,
        args: &'a [&'a str],
        stdin_data: Option<&'a [u8]>,
        error_code: &'static str,
    ) -> BoxFuture<'a, OrchestratorResult<Vec<u8>>> {
        Box::pin(async move {
            let verifier = verify_candidate_verifier(tree, self.expected_root_uid())?;
            let preflight = args == ["--fingerprint-preflight"];
            let runtime_max = if preflight {
                "RuntimeMaxSec=180"
            } else {
                "RuntimeMaxSec=15"
            };
            let timeout_secs = if preflight { 180 } else { 25 };
            let inaccessible = format!("InaccessiblePaths={}", self.config.private_dir.display());
            let bind = format!(
                "BindReadOnlyPaths={}:/run/luminovia-storage-verifier",
                verifier.display()
            );
            let mut full_args = vec![
                "--wait",
                "--pipe",
                "--quiet",
                "--collect",
                "-p",
                "DynamicUser=yes",
                "-p",
                "PrivateNetwork=yes",
                "-p",
                "NoNewPrivileges=yes",
                "-p",
                "ProtectSystem=strict",
                "-p",
                "ProtectHome=yes",
                "-p",
                "CapabilityBoundingSet=",
                "-p",
                "PrivateTmp=yes",
                "-p",
                "MemoryMax=128M",
                "-p",
                runtime_max,
                "-p",
                &inaccessible,
                "-p",
                &bind,
                "/run/luminovia-storage-verifier",
            ];
            full_args.extend_from_slice(args);
            Ok(compose::run_command(
                "/usr/bin/systemd-run",
                &full_args,
                stdin_data,
                timeout_secs,
                error_code,
            )
            .await?)
        })
    }
}

pub(crate) struct CopyRuntimeParams<'a> {
    pub(crate) tree: &'a Path,
    pub(crate) manifest: &'a Value,
    pub(crate) rollback: &'a Path,
    pub(crate) original: &'a mut BTreeMap<String, bool>,
    pub(crate) omitted: &'a BTreeSet<String>,
    pub(crate) deferred: &'a mut BTreeMap<String, String>,
    pub(crate) delivery_only: bool,
    pub(crate) native_compose: bool,
    pub(crate) monitor_unit_verified: bool,
}

/// Core orchestrator implementing the CMS update state machine.
pub(crate) struct UpdateController<D: HostDriver> {
    pub(crate) config: UpdaterConfig,
    pub(crate) driver: D,
    pub(crate) state: StateMap,
    pub(crate) queries_override: Option<UpdaterQueries>,
    pub(crate) checkpoint_pin: Option<String>,
    pub(crate) reviewed_global_lock_held: bool,
    pub(crate) storage_only: bool,
    pub(crate) no_edge: bool,
    pub(crate) removal_accounts: bool,
    pub(crate) host_switches: HostSwitches,
    pub(crate) database_probes: Option<(String, String)>,
    pub(crate) verification_stage: Option<PathBuf>,
    pub(crate) changed_image_services: Vec<String>,
    pub(crate) stopped_native_units: Vec<&'static str>,
    pub(crate) cancel_signal: CancelSignal,
    #[cfg(test)]
    pub(crate) override_pending: Option<Vec<PendingMigration>>,
    #[cfg(test)]
    pub(crate) override_runtime_change: Option<(bool, bool, Vec<String>)>,
    #[cfg(test)]
    pub(crate) override_database_bytes: Option<u64>,
    #[cfg(test)]
    pub(crate) override_collations: Option<Vec<String>>,
    #[cfg(test)]
    pub(crate) override_headroom_results: Vec<OrchestratorResult<()>>,
    #[cfg(test)]
    pub(crate) override_backup_result: Option<OrchestratorResult<PathBuf>>,
    #[cfg(test)]
    pub(crate) override_checkpoint_result: Option<OrchestratorResult<String>>,
    #[cfg(test)]
    pub(crate) override_restore_error: Option<&'static str>,
    #[cfg(test)]
    pub(crate) override_activation_verifier: Option<Vec<u8>>,
    #[cfg(test)]
    pub(crate) override_batch_clock: Option<Box<dyn BatchClock>>,
}

impl<D: HostDriver> UpdateController<D> {
    pub(crate) fn new(config: UpdaterConfig, mut driver: D) -> OrchestratorResult<Self> {
        let state = load_state(&config.state_file)?;
        let switches = match fs::symlink_metadata(&config.selfhost_env_file) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => HostSwitches::default(),
            _ => HostSwitches::from_config(&config)?,
        };
        driver.configure_compose_profile(switches.compose_profile());
        Ok(Self {
            config,
            driver,
            state,
            queries_override: None,
            checkpoint_pin: None,
            reviewed_global_lock_held: false,
            storage_only: switches.storage_only,
            no_edge: switches.no_edge,
            removal_accounts: switches.removal_accounts,
            host_switches: switches,
            database_probes: None,
            verification_stage: None,
            changed_image_services: Vec::new(),
            stopped_native_units: Vec::new(),
            cancel_signal: CancelSignal::new(),
            #[cfg(test)]
            override_pending: None,
            #[cfg(test)]
            override_runtime_change: None,
            #[cfg(test)]
            override_database_bytes: None,
            #[cfg(test)]
            override_collations: None,
            #[cfg(test)]
            override_headroom_results: Vec::new(),
            #[cfg(test)]
            override_backup_result: None,
            #[cfg(test)]
            override_checkpoint_result: None,
            #[cfg(test)]
            override_restore_error: None,
            #[cfg(test)]
            override_activation_verifier: None,
            #[cfg(test)]
            override_batch_clock: None,
        })
    }

    fn updater_queries(&self) -> OrchestratorResult<UpdaterQueries> {
        if let Some(ref q) = self.queries_override {
            return Ok(q.clone());
        }
        migration::installed_queries(&self.config.source_dir).map_err(UpdateFailure::new)
    }

    fn active_writers(&self) -> Vec<&'static str> {
        gateway::active_writers(self.no_edge)
    }

    fn check_disk_space(
        &self,
        path: &Path,
        required_bytes: u64,
        reason: &'static str,
    ) -> OrchestratorResult<u64> {
        let available = self
            .driver
            .disk_free_bytes(path)
            .map_err(|_| UpdateFailure::new(reason))?;
        config::validate_free_disk_bytes(available, required_bytes, reason)
            .map_err(UpdateFailure::from)
    }

    pub(crate) async fn candidate(&mut self) -> OrchestratorResult<Value> {
        let commit = self.driver.fetch_main_commit().await?;
        if state_str(&self.state, "currentCommit") == Some(commit.as_str()) {
            return Ok(json!({"status": "current", "commit": commit}));
        }
        if state_str(&self.state, "failedCommit") == Some(commit.as_str()) {
            return Ok(json!({"status": "failed_release_suppressed", "commit": commit}));
        }
        match self.driver.fetch_release_for_commit(&commit, false).await? {
            Some(cand) => Ok(release_candidate_json(&cand)),
            None => Ok(json!({"status": "waiting_for_main_release", "commit": commit})),
        }
    }

    pub(crate) async fn current_history(&mut self) -> OrchestratorResult<BTreeMap<String, String>> {
        let queries = self.updater_queries()?;
        let raw = self
            .driver
            .sql(&queries.history, "postgres", "postgres")
            .await?;
        migration::parse_history(&raw).map_err(UpdateFailure::new)
    }

    pub(crate) async fn plan_migrations(
        &mut self,
        tree: &Path,
        manifest: &Value,
    ) -> OrchestratorResult<Vec<PendingMigration>> {
        #[cfg(test)]
        if let Some(ref pending) = self.override_pending {
            return Ok(pending.clone());
        }
        let history = self.current_history().await?;
        migration::migration_inventory(tree, manifest, &history, false).map_err(UpdateFailure::new)
    }

    async fn init_database_probes(&mut self, tree: &Path) -> OrchestratorResult<()> {
        let batch = self
            .driver
            .run_candidate_verifier(
                tree,
                &["--emit-database-probes"],
                None,
                "unverified_database_probes",
            )
            .await?;
        if config::sha256_hex(&batch) != config::DATABASE_PROBES_SHA256 {
            return Err(UpdateFailure::new("unverified_database_probes"));
        }
        let text = std::str::from_utf8(&batch)
            .map_err(|_| UpdateFailure::new("unverified_database_probes"))?;
        let mut lines = text.lines();
        let size_query = lines
            .next()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| UpdateFailure::new("unverified_database_probes"))?
            .to_owned();
        let inventory_query = lines
            .next()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| UpdateFailure::new("unverified_database_probes"))?
            .to_owned();
        if lines.next().is_some() {
            return Err(UpdateFailure::new("unverified_database_probes"));
        }
        self.database_probes = Some((size_query, inventory_query));
        self.verification_stage = Some(tree.to_path_buf());
        Ok(())
    }

    pub(crate) async fn database_bytes(&mut self) -> OrchestratorResult<u64> {
        #[cfg(test)]
        if let Some(bytes) = self.override_database_bytes {
            return Ok(bytes);
        }
        if let Some((size_query, _)) = self.database_probes.clone() {
            let raw = self.driver.sql(&size_query, "postgres", "postgres").await?;
            return migration::parse_database_bytes(&raw).map_err(UpdateFailure::new);
        }
        if self.storage_only {
            return Err(UpdateFailure::new("missing_database_probes"));
        }
        let queries = self.updater_queries()?;
        let size_query = queries
            .probes
            .lines()
            .next()
            .ok_or_else(|| UpdateFailure::new("unverified_updater_queries"))?;
        let raw = self.driver.sql(size_query, "postgres", "postgres").await?;
        migration::parse_database_bytes(&raw).map_err(UpdateFailure::new)
    }

    pub(crate) async fn require_migration_headroom(&mut self) -> OrchestratorResult<()> {
        #[cfg(test)]
        if !self.override_headroom_results.is_empty() {
            return self.override_headroom_results.remove(0);
        }
        let meta = fs::symlink_metadata(&self.config.postgres_data_dir)
            .map_err(|_| UpdateFailure::new("unexpected_migration_data_directory"))?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(UpdateFailure::new("unexpected_migration_data_directory"));
        }
        let db_bytes = self.database_bytes().await?;
        let required = MIN_FREE
            .checked_add(db_bytes)
            .ok_or_else(|| UpdateFailure::new("insufficient_database_migration_headroom"))?;
        self.check_disk_space(
            &self.config.postgres_data_dir,
            required,
            "insufficient_database_migration_headroom",
        )?;
        Ok(())
    }

    pub(crate) async fn collation_changes(&mut self) -> OrchestratorResult<Vec<String>> {
        #[cfg(test)]
        if let Some(ref cols) = self.override_collations {
            return Ok(cols.clone());
        }
        if let Some((_, inventory_query)) = self.database_probes.clone() {
            let stage = self
                .verification_stage
                .clone()
                .ok_or_else(|| UpdateFailure::new("missing_database_probes"))?;
            let facts = self
                .driver
                .sql(&inventory_query, "postgres", "supabase_admin")
                .await?;
            let out = self
                .driver
                .run_candidate_verifier(
                    &stage,
                    &["--check-database-collations"],
                    Some(facts.as_bytes()),
                    "invalid_database_inventory",
                )
                .await?;
            let names: Vec<String> = serde_json::from_slice(&out)
                .map_err(|_| UpdateFailure::new("invalid_database_inventory"))?;
            let mut seen = BTreeSet::new();
            if names.len() > 4096
                || names
                    .iter()
                    .any(|n| !is_valid_db_identifier(n) || !seen.insert(n.as_str()))
            {
                return Err(UpdateFailure::new("invalid_database_inventory"));
            }
            return Ok(names);
        }
        if self.storage_only {
            return Err(UpdateFailure::new("missing_database_probes"));
        }
        let queries = self.updater_queries()?;
        let inventory_query = queries
            .probes
            .lines()
            .nth(1)
            .ok_or_else(|| UpdateFailure::new("unverified_updater_queries"))?;
        let raw = self
            .driver
            .sql(inventory_query, "postgres", "supabase_admin")
            .await?;
        compatibility_collations(&raw)
    }

    pub(crate) async fn collation_guard(&mut self, manifest: &Value) -> OrchestratorResult<()> {
        let names = self.collation_changes().await?;
        if names.is_empty() {
            return Ok(());
        }
        let runtime = manifest
            .get("runtime")
            .and_then(Value::as_object)
            .ok_or_else(|| UpdateFailure::new("collation_rebuild_requires_operator_review"))?;
        let approved = runtime
            .get("collationReindexApproved")
            .and_then(Value::as_bool)
            == Some(true);
        let permitted: BTreeSet<String> = runtime
            .get("collationDatabases")
            .and_then(Value::as_array)
            .ok_or_else(|| UpdateFailure::new("collation_rebuild_requires_operator_review"))?
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        if !approved
            || names
                .iter()
                .any(|n| !permitted.contains(n) || !is_valid_db_identifier(n))
        {
            return Err(UpdateFailure::new(
                "collation_rebuild_requires_operator_review",
            ));
        }
        for name in &names {
            let reindex_sql = format!("{} \"{name}\";", concat!("REIND", "EX DATABASE"));
            let alter_sql = format!(
                "{} \"{name}\" REFRESH COLLATION VERSION;",
                concat!("ALT", "ER DATABASE")
            );
            self.driver
                .sql(&reindex_sql, name, "supabase_admin")
                .await?;
            self.driver
                .sql(&alter_sql, "postgres", "supabase_admin")
                .await?;
        }
        if !self.collation_changes().await?.is_empty() {
            return Err(UpdateFailure::new("collation_rebuild_not_confirmed"));
        }
        Ok(())
    }

    pub(crate) async fn apply_pending_migrations(
        &mut self,
        pending: &[PendingMigration],
        operator_reviewed: bool,
    ) -> OrchestratorResult<()> {
        if pending.is_empty() {
            return Ok(());
        }
        if self.storage_only {
            return Err(UpdateFailure::new(
                "storage_only_disallows_migration_execution",
            ));
        }
        let queries = self.updater_queries()?;
        let start = self.batch_now();
        let deadline = start + Duration::from_secs(config::MIGRATION_BATCH_TIMEOUT_SECONDS);
        for item in pending {
            self.require_migration_headroom().await?;
            let now = self.batch_now();
            if now >= deadline {
                return Err(UpdateFailure::new("migration_batch_timeout"));
            }
            let remaining_ms = deadline.duration_since(now).as_millis();
            if remaining_ms == 0 {
                return Err(UpdateFailure::new("migration_batch_timeout"));
            }
            let tx_budget = (remaining_ms as u64).min(config::MIGRATION_TRANSACTION_TIMEOUT_MS);
            let wrapped = migration::migration_sql(
                &item.source,
                &item.version,
                &item.name,
                &queries,
                operator_reviewed,
                tx_budget,
            )
            .map_err(UpdateFailure::new)?;
            self.driver.sql(&wrapped, "postgres", "postgres").await?;
        }
        Ok(())
    }

    fn batch_now(&self) -> std::time::Instant {
        #[cfg(test)]
        if let Some(ref clock) = self.override_batch_clock {
            return clock.now();
        }
        std::time::Instant::now()
    }

    pub(crate) async fn rendered_images(
        &mut self,
        tree: &Path,
    ) -> OrchestratorResult<BTreeMap<String, String>> {
        let mut images = BTreeMap::new();
        for kind in [ComposeKind::Backend, ComposeKind::Web] {
            let raw = self
                .driver
                .compose(kind, &["config", "--format", "json"], Some(tree), false)
                .await?;
            let cfg_images = compose::extract_rendered_images(&raw)?;
            for (svc, img) in cfg_images {
                if images.insert(svc, img).is_some() {
                    return Err(UpdateFailure::new("runtime_images_must_be_immutable"));
                }
            }
        }
        Ok(images)
    }

    pub(crate) async fn verify_runtime(
        &mut self,
        tree: &Path,
        manifest: &Value,
    ) -> OrchestratorResult<(bool, bool, Vec<String>)> {
        #[cfg(test)]
        if let Some(ref res) = self.override_runtime_change {
            self.changed_image_services = res.2.clone();
            return Ok(res.clone());
        }
        let candidate = self.rendered_images(tree).await?;
        let runtime = manifest
            .get("runtime")
            .and_then(Value::as_object)
            .ok_or_else(|| UpdateFailure::new("missing_reviewed_image_inventory"))?;
        let images_arr = runtime
            .get("images")
            .and_then(Value::as_array)
            .ok_or_else(|| UpdateFailure::new("missing_reviewed_image_inventory"))?;
        let mut declared = BTreeMap::new();
        for item in images_arr {
            let svc = item
                .get("service")
                .and_then(Value::as_str)
                .ok_or_else(|| UpdateFailure::new("invalid_image_inventory"))?;
            let img = item
                .get("image")
                .and_then(Value::as_str)
                .ok_or_else(|| UpdateFailure::new("invalid_image_inventory"))?;
            declared.insert(svc.to_owned(), img.to_owned());
        }
        let current = self
            .rendered_images(&self.config.source_dir.clone())
            .await?;
        let reviewed = runtime.get("reviewed").and_then(Value::as_bool) == Some(true);
        let (changed, db_changed, delta) = compose::validate_rendered_images(
            &declared,
            &candidate,
            &current,
            reviewed,
            self.removal_accounts,
        )?;
        if self.storage_only {
            fn pairs(map: &BTreeMap<String, String>) -> Vec<(&str, &str)> {
                map.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
            }
            let payload = serde_json::to_vec(&json!({
                "declared": pairs(&declared),
                "candidate": pairs(&candidate),
                "installed": pairs(&current),
                "reviewed": reviewed,
                "removal_accounts": self.removal_accounts,
            }))
            .map_err(|_| UpdateFailure::new("invalid_runtime_image_inventory"))?;
            if payload.len() > MAX_RUNTIME_PLAN_BYTES {
                return Err(UpdateFailure::new("invalid_runtime_image_inventory"));
            }
            let out = self
                .driver
                .run_candidate_verifier(
                    tree,
                    &["--plan-runtime-images"],
                    Some(&payload),
                    "invalid_native_runtime_plan",
                )
                .await?;
            let line = std::str::from_utf8(&out)
                .map_err(|_| UpdateFailure::new("invalid_native_runtime_plan"))?;
            let body = line
                .strip_suffix('\n')
                .ok_or_else(|| UpdateFailure::new("invalid_native_runtime_plan"))?;
            let parts: Vec<&str> = body.split(' ').collect();
            if parts.len() != 4
                || parts[0] != "runtime-images-v1"
                || !matches!(parts[1], "0" | "1")
                || !matches!(parts[2], "0" | "1")
            {
                return Err(UpdateFailure::new("invalid_native_runtime_plan"));
            }
            let plan_changed = parts[1] == "1";
            let plan_db = parts[2] == "1";
            let plan_services: Vec<String> = if parts[3].is_empty() {
                Vec::new()
            } else {
                parts[3].split(',').map(str::to_owned).collect()
            };
            if plan_services.iter().any(|s| !is_valid_service_name(s))
                || plan_changed != changed
                || plan_db != db_changed
                || plan_services != delta
            {
                return Err(UpdateFailure::new("inconsistent_native_runtime_plan"));
            }
        }
        self.changed_image_services = delta.clone();
        Ok((changed, db_changed, delta))
    }

    pub(crate) async fn preflight_space(&mut self, tree: &Path) -> OrchestratorResult<()> {
        // A missing bind source must not silently become an empty installation.
        let storage_dir = compose::no_symlink_under(&self.config.root, "data/storage")
            .map_err(|_| UpdateFailure::new("unsafe_storage_symlink"))?;
        let object_bytes = tokio::task::spawn_blocking(move || {
            if !storage_dir.is_dir() {
                return Err(UpdateFailure::new("storage_directory_unavailable"));
            }
            sum_plain_tree_bytes(&storage_dir, "unsafe_storage_symlink")
        })
        .await
        .map_err(|_| UpdateFailure::new("unexpected_update_failure"))??;
        let db_bytes = self.database_bytes().await?;
        let tree_path = tree.to_path_buf();
        let stage_bytes = tokio::task::spawn_blocking(move || {
            sum_plain_tree_bytes(&tree_path, "unsafe_existing_source_path")
        })
        .await
        .map_err(|_| UpdateFailure::new("unexpected_update_failure"))??;
        let required = object_bytes
            .saturating_add(db_bytes.saturating_mul(2))
            .saturating_add(stage_bytes.saturating_mul(2))
            .saturating_add(MIN_FREE);
        self.check_disk_space(
            &self.config.root,
            required,
            "insufficient_free_disk_for_safe_update",
        )?;
        Ok(())
    }

    pub(crate) async fn checkpoint_owner(
        &mut self,
        env: &BTreeMap<String, String>,
    ) -> OrchestratorResult<Option<String>> {
        if let Some(owner) = state_str(&self.state, "checkpointOwner")
            && owner != "runtime-checkpoint-v2"
        {
            return Err(UpdateFailure::new("unknown_checkpoint_owner"));
        }
        let Some(pin) = env.get("PORTAL_RUST_CHECKPOINT_SHA256") else {
            if self.state.contains_key("checkpointOwner") {
                return Err(UpdateFailure::new("native_checkpoint_required"));
            }
            return Ok(None);
        };
        let guard = self.driver.verify_database_guard(pin)?;
        let guard_str = guard.to_string_lossy().into_owned();
        let cp_ver = self
            .driver
            .command(
                &guard_str,
                &["--runtime-checkpoint-version"],
                None,
                15,
                "native_checkpoint_program_required",
            )
            .await?;
        if cp_ver != b"runtime-checkpoint-v2\n" {
            return Err(UpdateFailure::new("native_checkpoint_program_required"));
        }
        let backup_ver = self
            .driver
            .command(
                &guard_str,
                &["--update-backup-version"],
                None,
                15,
                "native_update_backup_program_required",
            )
            .await?;
        if backup_ver != b"update-backup-v1\n" {
            return Err(UpdateFailure::new("native_update_backup_program_required"));
        }
        Ok(Some(pin.clone()))
    }

    pub(crate) async fn checkpoint_step(
        &mut self,
        action: &str,
        expected: &str,
        identity: Option<&str>,
    ) -> OrchestratorResult<String> {
        let pin = self
            .checkpoint_pin
            .as_deref()
            .ok_or_else(|| UpdateFailure::new("native_checkpoint_required"))?;
        let guard = self.driver.verify_database_guard(pin)?;
        let guard_str = guard.to_string_lossy().into_owned();
        let last_backup = self.state.get("lastBackup").cloned().unwrap_or(Value::Null);
        let request = json!({
            "action": action,
            "id": identity,
            "backup": last_backup,
            "no_edge": self.no_edge,
            "public_unblocked": false,
        });
        let payload = serde_json::to_vec(&request)
            .map_err(|_| UpdateFailure::new("invalid_native_checkpoint_receipt"))?;
        let out = self
            .driver
            .command(
                &guard_str,
                &["--runtime-checkpoint"],
                Some(&payload),
                1200,
                "invalid_native_checkpoint_receipt",
            )
            .await?;
        validate_checkpoint_receipt_json(&out, expected, identity)
    }

    pub(crate) async fn backup(&mut self, commit: &str) -> OrchestratorResult<PathBuf> {
        #[cfg(test)]
        if let Some(ref res) = self.override_backup_result {
            return res.clone();
        }
        if let Some(pin) = self.checkpoint_pin.clone() {
            let guard = self.driver.verify_database_guard(&pin)?;
            let guard_str = guard.to_string_lossy().into_owned();
            let req = json!({
                "commit": commit,
                "no_edge": self.no_edge,
            });
            let payload = serde_json::to_vec(&req)
                .map_err(|_| UpdateFailure::new("invalid_native_backup_receipt"))?;
            let out = self
                .driver
                .command(
                    &guard_str,
                    &["--update-backup"],
                    Some(&payload),
                    6000,
                    "invalid_native_backup_receipt",
                )
                .await?;
            let dir = validate_backup_receipt_json(&out, commit)?;
            return Ok(self.config.private_dir.join("update-backups").join(dir));
        }
        self.legacy_backup(commit).await
    }

    async fn legacy_backup(&mut self, commit: &str) -> OrchestratorResult<PathBuf> {
        let root = self.config.private_dir.join("update-backups");
        let stamp = self.driver.now_utc().strftime("%Y%m%dT%H%M%SZ").to_string();
        let rand_suffix = luminovia_domain::hex::random_hex(4)
            .map_err(|_| UpdateFailure::new("system_rng_unavailable"))?;
        let dir_name = format!("{stamp}-{}-{rand_suffix}", &commit[..12]);
        let backup_dir = tokio::task::spawn_blocking(move || -> OrchestratorResult<PathBuf> {
            config::ensure_private_directory(&root)?;
            let mut complete = Vec::new();
            if let Ok(entries) = fs::read_dir(&root) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if validate_update_backup_dir(&p, None).is_ok() {
                        complete.push(p);
                    }
                }
            }
            complete.sort();
            if complete.len() > 1 {
                for old in &complete[..complete.len() - 1] {
                    let _ = fs::remove_dir_all(old);
                }
            }
            let backup_dir = root.join(dir_name);
            config::ensure_private_directory(&backup_dir)?;
            Ok(backup_dir)
        })
        .await
        .map_err(|_| UpdateFailure::new("unexpected_update_failure"))??;

        let result: OrchestratorResult<()> = async {
            let db_bytes = self
                .driver
                .command(
                    "/usr/bin/docker",
                    &[
                        "exec",
                        DB_CONTAINER,
                        "pg_dump",
                        "-U",
                        "postgres",
                        "-d",
                        "postgres",
                        "--format=custom",
                        "--no-password",
                    ],
                    None,
                    1800,
                    "subprocess_docker_failed",
                )
                .await?;
            let roles_bytes = self
                .driver
                .command(
                    "/usr/bin/docker",
                    &[
                        "exec",
                        DB_CONTAINER,
                        "pg_dumpall",
                        "-U",
                        "postgres",
                        "--roles-only",
                        "--no-role-passwords",
                    ],
                    None,
                    1800,
                    "subprocess_docker_failed",
                )
                .await?;
            let storage_dir = self.config.root.join("data/storage");
            let storage_arg = format!("--directory={}", storage_dir.display());
            let storage_bytes = self
                .driver
                .command(
                    "/bin/tar",
                    &["--create", "--file=-", &storage_arg, "."],
                    None,
                    1800,
                    "subprocess_tar_failed",
                )
                .await?;

            let write_dir = backup_dir.clone();
            let commit_owned = commit.to_owned();
            let created_at = now_utc_iso(self.driver.now_utc());
            tokio::task::spawn_blocking(move || -> OrchestratorResult<()> {
                let mut artifacts = Map::new();
                for (name, data) in [
                    ("database.dump", db_bytes),
                    ("roles.sql", roles_bytes),
                    ("storage.tar", storage_bytes),
                ] {
                    let target = write_dir.join(name);
                    tarball::atomic_write_file(&target, &data, 0o600)?;
                    artifacts.insert(
                        name.to_owned(),
                        json!({
                            "sha256": config::sha256_hex(&data),
                            "size": data.len() as u64,
                        }),
                    );
                }
                atomic_json(
                    &write_dir.join("manifest.json"),
                    &json!({
                        "format": UPDATE_BACKUP_FORMAT,
                        "status": "complete",
                        "commit": commit_owned,
                        "createdAt": created_at,
                        "quiescence": "backend writer services stopped",
                        "offSite": false,
                        "configurationSecretsIncluded": false,
                        "artifacts": Value::Object(artifacts),
                    }),
                )?;
                validate_update_backup_dir(&write_dir, Some(&commit_owned))?;
                Ok(())
            })
            .await
            .map_err(|_| UpdateFailure::new("unexpected_update_failure"))??;
            Ok(())
        }
        .await;

        if let Err(err) = result {
            let _ = tokio::fs::remove_dir_all(&backup_dir).await;
            return Err(err);
        }
        Ok(backup_dir)
    }

    pub(crate) async fn create_checkpoint(&mut self) -> OrchestratorResult<String> {
        #[cfg(test)]
        if let Some(ref res) = self.override_checkpoint_result {
            return res.clone();
        }
        if self.checkpoint_pin.is_some() {
            return self.checkpoint_step("capture", "complete", None).await;
        }
        Err(UpdateFailure::new("native_checkpoint_required"))
    }

    pub(crate) async fn restore_checkpoint(
        &mut self,
        checkpoint: &str,
        public_unblocked: bool,
        env: &BTreeMap<String, String>,
    ) -> OrchestratorResult<()> {
        if public_unblocked {
            return Err(UpdateFailure::new(
                "automatic_data_restore_forbidden_after_public_unblock",
            ));
        }
        #[cfg(test)]
        if let Some(code) = self.override_restore_error {
            return Err(UpdateFailure::new(code));
        }
        self.detach_removal_auth().await?;
        let writers = self.active_writers();
        let mut stop_args = vec!["stop"];
        stop_args.extend(writers.iter().copied());
        stop_args.extend(["db", "mailpit"]);
        self.driver
            .compose(ComposeKind::Backend, &stop_args, None, false)
            .await?;
        self.driver
            .compose(ComposeKind::Web, &["stop", "web"], None, false)
            .await?;

        #[cfg(test)]
        let mock_checkpoint =
            self.override_checkpoint_result.is_some() && self.checkpoint_pin.is_none();
        #[cfg(not(test))]
        let mock_checkpoint = false;

        if !mock_checkpoint {
            self.checkpoint_step("restore", "data_restored_pending_health", Some(checkpoint))
                .await?;
        }

        self.restart_old_runtime()
            .await
            .map_err(|_| UpdateFailure::new("old_runtime_private_health_failed"))?;
        self.restart_native_units(true, false)
            .await
            .map_err(|_| UpdateFailure::new("old_runtime_private_health_failed"))?;
        self.driver
            .health(env, None, true)
            .await
            .map_err(|_| UpdateFailure::new("old_runtime_private_health_failed"))?;
        if !mock_checkpoint {
            self.checkpoint_step("confirm", "restored", Some(checkpoint))
                .await?;
        }
        Ok(())
    }

    async fn quiesce_native_units(
        &mut self,
        env: &BTreeMap<String, String>,
    ) -> OrchestratorResult<()> {
        if !should_quiesce_native_units(self.storage_only, env) {
            return Ok(());
        }
        for (unit, restart_after) in native_quiesce_sequence() {
            let state_raw = self
                .driver
                .command(
                    "/usr/bin/systemctl",
                    &["show", unit, "--property=ActiveState", "--value"],
                    None,
                    10,
                    "native_unit_status_failed",
                )
                .await?;
            let state = std::str::from_utf8(&state_raw)
                .map_err(|_| UpdateFailure::new("native_unit_status_failed"))?;
            if !is_active_systemd_state(state) {
                continue;
            }
            if restart_after {
                self.stopped_native_units.push(unit);
            }
            self.driver
                .command(
                    "/usr/bin/systemctl",
                    &["stop", unit],
                    None,
                    native_unit_stop_timeout_secs(unit),
                    "native_unit_stop_failed",
                )
                .await?;
        }
        Ok(())
    }

    async fn restart_native_units(
        &mut self,
        daemon_reload: bool,
        include_timers: bool,
    ) -> OrchestratorResult<()> {
        let mut to_start = Vec::new();
        let mut remaining = Vec::new();
        for unit in self.stopped_native_units.drain(..).rev() {
            if !include_timers && unit.ends_with(".timer") {
                remaining.push(unit);
            } else {
                to_start.push(unit);
            }
        }
        // Restore original stop order so a later reverse drain starts dependencies first.
        remaining.reverse();
        self.stopped_native_units = remaining;

        if to_start.is_empty() {
            return Ok(());
        }
        if daemon_reload {
            self.driver.sync_finance_service_dropin()?;
            self.driver
                .command(
                    "/usr/bin/systemctl",
                    &["daemon-reload"],
                    None,
                    30,
                    "native_unit_reload_failed",
                )
                .await?;
        }
        let mut first_err: Option<UpdateFailure> = None;
        let mut unstarted = Vec::new();
        for unit in to_start {
            if let Err(err) = self
                .driver
                .command(
                    "/usr/bin/systemctl",
                    &["start", unit],
                    None,
                    60,
                    "native_unit_start_failed",
                )
                .await
            {
                unstarted.push(unit);
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
        if !unstarted.is_empty() {
            unstarted.reverse();
            unstarted.append(&mut self.stopped_native_units);
            self.stopped_native_units = unstarted;
        }
        match first_err {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    async fn detach_removal_auth(&mut self) -> OrchestratorResult<()> {
        if !self.removal_accounts {
            return Ok(());
        }
        self.driver
            .compose(
                ComposeKind::Backend,
                &["rm", "--force", "--stop", compose::REMOVAL_AUTH_SERVICE],
                None,
                false,
            )
            .await?;
        Ok(())
    }

    async fn restart_old_runtime(&mut self) -> OrchestratorResult<()> {
        self.driver
            .compose(
                ComposeKind::Backend,
                &["up", "-d", "--wait", "--force-recreate", "db", "mailpit"],
                None,
                false,
            )
            .await?;
        self.start_writers().await?;
        self.driver
            .compose(
                ComposeKind::Web,
                &["up", "-d", "--wait", "--force-recreate", "--no-deps", "web"],
                None,
                false,
            )
            .await?;
        Ok(())
    }

    async fn start_writers(&mut self) -> OrchestratorResult<()> {
        let relay =
            gateway::mail_relay_services(&self.config.source_dir).map_err(UpdateFailure::new)?;
        let writers = self.active_writers();
        let args = gateway::build_start_writers_args(&writers, &relay);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.driver
            .compose(ComposeKind::Backend, &refs, None, false)
            .await?;
        if self.removal_accounts {
            self.driver
                .compose(
                    ComposeKind::Backend,
                    &[
                        "up",
                        "-d",
                        "--wait",
                        "--force-recreate",
                        "--no-deps",
                        compose::REMOVAL_AUTH_SERVICE,
                    ],
                    None,
                    false,
                )
                .await?;
        }
        Ok(())
    }

    async fn activate_web(&mut self, recreate: bool) -> OrchestratorResult<()> {
        let args = gateway::build_activate_web_args(recreate);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.driver
            .compose(ComposeKind::Web, &refs, None, false)
            .await?;
        Ok(())
    }

    pub(crate) async fn verify_postgres_guard(
        &mut self,
        tree: &Path,
        pin: &str,
    ) -> OrchestratorResult<()> {
        let guard = self.driver.verify_database_guard(pin)?;
        let guard_str = guard.to_string_lossy().into_owned();
        let tree_str = tree.to_string_lossy().into_owned();
        let out = self
            .driver
            .command(
                &guard_str,
                &["--postgres-preflight-plan", &tree_str],
                None,
                15,
                "postgres_preflight_program_required",
            )
            .await?;
        if out != b"postgres-preflight-v1\n" {
            return Err(UpdateFailure::new("postgres_preflight_program_required"));
        }
        Ok(())
    }

    pub(crate) async fn postgres_preflight(
        &mut self,
        tree: &Path,
        manifest: &Value,
        pin: &str,
    ) -> OrchestratorResult<Value> {
        let image = manifest
            .get("runtime")
            .and_then(|r| r.get("images"))
            .and_then(Value::as_array)
            .and_then(|arr| {
                arr.iter()
                    .find(|i| i.get("service").and_then(Value::as_str) == Some("db"))
            })
            .and_then(|i| i.get("image"))
            .and_then(Value::as_str)
            .ok_or_else(|| UpdateFailure::new("invalid_postgres_preflight_result"))?;

        let cfg_bytes = self
            .driver
            .compose(
                ComposeKind::Backend,
                &["config", "--format", "json"],
                Some(tree),
                false,
            )
            .await?;
        let services = compose::compose_services_object(&cfg_bytes)?;
        let settings = services
            .get("db")
            .cloned()
            .ok_or_else(|| UpdateFailure::new("invalid_postgres_preflight_result"))?;

        let req = json!({
            "image": image,
            "tree": tree.to_string_lossy(),
            "backup": self.state.get("lastBackup").cloned().unwrap_or(Value::Null),
            "no_edge": self.no_edge,
            "settings": settings,
        });
        let payload = serde_json::to_vec(&req)
            .map_err(|_| UpdateFailure::new("invalid_postgres_preflight_result"))?;
        let guard = self.driver.verify_database_guard(pin)?;
        let guard_str = guard.to_string_lossy().into_owned();
        let out = self
            .driver
            .command(
                &guard_str,
                &["--postgres-preflight"],
                Some(&payload),
                1250,
                "invalid_postgres_preflight_result",
            )
            .await?;
        let result: Value = serde_json::from_slice(&out)
            .map_err(|_| UpdateFailure::new("invalid_postgres_preflight_result"))?;
        if result.get("status").and_then(Value::as_str) != Some("passed")
            || result.get("candidateImage").and_then(Value::as_str) != Some(image)
        {
            return Err(UpdateFailure::new("invalid_postgres_preflight_result"));
        }
        Ok(result)
    }

    fn prepare_site(
        &self,
        tree: &Path,
        commit: &str,
        files: &ExpectedFiles,
    ) -> OrchestratorResult<PathBuf> {
        let www = &self.config.www_dir;
        if !is_sha40(commit) {
            return Err(UpdateFailure::new("invalid_release_identity"));
        }
        let target = format!("releases/{commit}");
        if self.driver.read_current_symlink(www)?.as_deref() == Some(&target) {
            return Err(UpdateFailure::new("refusing_to_overwrite_active_release"));
        }
        let index = compose::no_symlink_under(tree, "site/index.html")
            .map_err(|_| UpdateFailure::new("unsafe_release_path"))?;
        let html = fs::read(index).map_err(|_| UpdateFailure::new("missing_site_index"))?;
        packer::validate_index_assets(&html, |name| files.contains_key(name))
            .map_err(|_| UpdateFailure::new("missing_index_asset"))?;
        ensure_public_parent_dirs(www, &target, "unsafe_release_path")?;
        let release = compose::no_symlink_under(www, &target)
            .map_err(|_| UpdateFailure::new("unsafe_release_path"))?;
        if release
            .try_exists()
            .map_err(|_| UpdateFailure::new("unsafe_release_path"))?
        {
            fs::remove_dir_all(&release).map_err(|_| UpdateFailure::new("unsafe_release_path"))?;
        }
        ensure_public_parent_dirs(www, &format!("{target}/index.html"), "unsafe_release_path")?;

        // Use the verified manifest as the inventory. Directory traversal alone
        // cannot detect an omitted chunk or a failed directory entry read.
        for (name, entry) in files {
            let Some(rel) = name.strip_prefix("site/") else {
                continue;
            };
            let src = compose::no_symlink_under(tree, name)
                .map_err(|_| UpdateFailure::new("unsafe_release_path"))?;
            ensure_public_parent_dirs(&release, rel, "unsafe_release_path")?;
            let dst = release.join(rel);
            tarball::atomic_replace_file(&src, &dst, 0o644)?;
            verify_public_file(&release, rel, entry, "release_file_mismatch")?;
            if shared_asset(rel) {
                ensure_public_parent_dirs(www, rel, "immutable_asset_collision")?;
                let shared = www.join(rel);
                match fs::symlink_metadata(&shared) {
                    Ok(_) => (),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        tarball::atomic_replace_file(&dst, &shared, 0o644)?;
                    }
                    Err(_) => return Err(UpdateFailure::new("immutable_asset_collision")),
                }
                verify_public_file(www, rel, entry, "immutable_asset_collision")?;
            }
        }
        Ok(release)
    }

    pub(crate) fn install_controller(&self, tree: &Path) -> OrchestratorResult<()> {
        let updater = tree.join(config::CONTROLLER);
        if !updater.is_file() {
            return Ok(());
        }
        let destination = compose::no_symlink_under(&self.config.source_dir, config::CONTROLLER)
            .map_err(|_| UpdateFailure::new("unsafe_existing_controller_path"))?;
        if let Ok(meta) = fs::symlink_metadata(&destination)
            && meta.file_type().is_symlink()
        {
            return Err(UpdateFailure::new("unsafe_existing_controller_path"));
        }
        ensure_public_parent_dirs(
            &self.config.source_dir,
            config::CONTROLLER,
            "unsafe_existing_controller_path",
        )?;
        tarball::atomic_replace_file(&updater, &destination, 0o755)?;
        Ok(())
    }

    pub(crate) fn copy_runtime(&self, params: CopyRuntimeParams<'_>) -> OrchestratorResult<()> {
        let CopyRuntimeParams {
            tree,
            manifest,
            rollback,
            original,
            omitted,
            deferred,
            delivery_only,
            native_compose,
            monitor_unit_verified,
        } = params;
        let previous_deferred = parse_string_map(
            self.state.get("deferredEdgeHashes"),
            "invalid_installed_edge_inventory",
        )?;
        let installed: BTreeSet<String> = self
            .state
            .get("installedRuntimeFiles")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let installed_edge_hashes = parse_string_map(
            self.state.get("installedEdgeHashes"),
            "invalid_installed_edge_inventory",
        )?;
        let installed_delivery_hashes = parse_string_map(
            self.state.get("installedDeliveryHashes"),
            "invalid_installed_delivery_inventory",
        )?;
        let file_items = manifest
            .get("files")
            .and_then(Value::as_array)
            .ok_or_else(|| UpdateFailure::new("invalid_release_file_list"))?;
        let incoming: BTreeSet<String> = file_items
            .iter()
            .filter_map(|i| i.get("path").and_then(Value::as_str))
            .filter(|p| !omitted.contains(*p))
            .map(str::to_owned)
            .collect();

        let cleanup = compose::plan_and_stage_retired_cleanups(compose::RetiredCleanupParams {
            source_root: &self.config.source_dir,
            rollback_root: rollback,
            installed: &installed,
            incoming: &incoming,
            omitted,
            installed_edge_hashes: &installed_edge_hashes,
            installed_delivery_hashes: &installed_delivery_hashes,
            deferred,
            storage_only: self.storage_only,
            no_edge: self.no_edge,
            native_compose,
            delivery_only,
            monitor_unit_verified,
        })?;
        *original = cleanup.original;
        *deferred = cleanup.deferred;

        let mut replacements = Vec::new();
        for item in file_items {
            let name = item
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| UpdateFailure::new("unsafe_release_path"))?;
            if omitted.contains(name) || name.starts_with("site/") || name == config::CONTROLLER {
                continue;
            }
            let item_sha = item.get("sha256").and_then(Value::as_str).unwrap_or("");
            compose::guard_reintroduced_file(
                &self.config.source_dir,
                &previous_deferred,
                name,
                item_sha,
            )?;
            let source = tree.join(name);
            let target = compose::no_symlink_under(&self.config.source_dir, name)?;
            let existed = match fs::symlink_metadata(&target) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() || !meta.is_file() {
                        return Err(UpdateFailure::new("unsafe_existing_source_path"));
                    }
                    let saved = rollback.join(name);
                    if let Some(parent) = saved.parent() {
                        fs::create_dir_all(parent)
                            .map_err(|_| UpdateFailure::new("unexpected_update_failure"))?;
                    }
                    fs::copy(&target, &saved)
                        .map_err(|_| UpdateFailure::new("unexpected_update_failure"))?;
                    true
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => false,
                Err(_) => return Err(UpdateFailure::new("unsafe_existing_source_path")),
            };
            original.insert(name.to_owned(), existed);
            replacements.push((name.to_owned(), source, target));
        }

        let map_parent = rollback
            .parent()
            .ok_or_else(|| UpdateFailure::new("unsafe_private_directory"))?;
        atomic_json(
            &map_parent.join("runtime-original-map.json"),
            &json!({
                "format": "luminovia-runtime-recovery-v1",
                "capturedAt": now_utc_iso(self.driver.now_utc()),
                "sourceRoot": self.config.source_dir.to_string_lossy(),
                "files": original,
            }),
        )?;

        compose::commit_retired_unlinks(&cleanup.retirements)?;
        for (name, source, target) in replacements {
            ensure_public_parent_dirs(
                &self.config.source_dir,
                &name,
                "unsafe_existing_source_path",
            )?;
            let mode = if config::is_native_binary_path(&name) || is_executable_file(&source) {
                0o755
            } else {
                0o644
            };
            tarball::atomic_replace_file(&source, &target, mode)?;
        }
        Ok(())
    }

    pub(crate) fn rollback_runtime(
        &self,
        original: &BTreeMap<String, bool>,
        rollback: &Path,
    ) -> OrchestratorResult<()> {
        compose::rollback_runtime_files(&self.config.source_dir, rollback, original)?;
        Ok(())
    }

    pub(crate) async fn activation_plan(
        &mut self,
        tree: &Path,
        facts: &ReleaseFacts,
        recovering: bool,
        has_pending: bool,
        runtime_changed: bool,
        old_target_present: bool,
    ) -> OrchestratorResult<ActivationPlanResult> {
        let mut runtime_files: Vec<String> = facts
            .files
            .keys()
            .filter(|k| k.as_str() != config::CONTROLLER)
            .cloned()
            .collect();
        runtime_files.sort();

        if self.storage_only {
            if has_pending {
                return Err(UpdateFailure::new("storage_only_disallows_migration_plan"));
            }
            let verifier_bytes = self
                .activation_verifier_bytes(
                    tree,
                    facts,
                    recovering,
                    runtime_changed,
                    old_target_present,
                )
                .await?;

            let (mode, controller, recreate, inventory) =
                activation_inventory(&verifier_bytes, &runtime_files)?;
            let web = "deploy/hostinger/Caddyfile";
            let web_changed = facts.files.get(web) == Some(&false)
                || (facts.previous.iter().any(|p| p == web) && !facts.files.contains_key(web));
            let previous_set: BTreeSet<&str> = facts.previous.iter().map(String::as_str).collect();
            let files_set: BTreeSet<&str> = facts.files.keys().map(String::as_str).collect();
            let controller_mismatch =
                controller != (facts.files.get(config::CONTROLLER) == Some(&false));
            let site_violation = mode == "site_controller"
                && (recovering
                    || runtime_changed
                    || !old_target_present
                    || recreate
                    || facts
                        .files
                        .iter()
                        .any(|(name, ok)| name != config::CONTROLLER && !ok)
                    || facts.observations.iter().any(|(_, matched)| *matched)
                    || !previous_set.is_subset(&files_set));
            if controller_mismatch || recreate != web_changed || site_violation {
                return Err(UpdateFailure::new("inconsistent_native_activation_plan"));
            }
            return Ok(ActivationPlanResult {
                mode,
                controller_changed: controller,
                recreate_web: recreate,
                runtime_files,
                inventory,
            });
        }

        let mut changed: BTreeSet<&str> = runtime_files
            .iter()
            .filter(|name| facts.files.get(*name) == Some(&false))
            .map(String::as_str)
            .collect();
        let runtime_set: BTreeSet<&str> = runtime_files.iter().map(String::as_str).collect();
        for prev in &facts.previous {
            if !runtime_set.contains(prev.as_str()) {
                changed.insert(prev.as_str());
            }
        }
        let mode = if recovering
            || !changed.is_empty()
            || has_pending
            || runtime_changed
            || !old_target_present
        {
            "full".to_owned()
        } else {
            "site_controller".to_owned()
        };
        let controller_changed = facts.files.get(config::CONTROLLER) == Some(&false);
        let recreate_web = changed.contains("deploy/hostinger/Caddyfile");
        let inventory = owned_runtime_paths(&runtime_files);
        Ok(ActivationPlanResult {
            mode,
            controller_changed,
            recreate_web,
            runtime_files,
            inventory,
        })
    }

    async fn activation_verifier_bytes(
        &mut self,
        tree: &Path,
        facts: &ReleaseFacts,
        recovering: bool,
        runtime_changed: bool,
        old_target_present: bool,
    ) -> OrchestratorResult<Vec<u8>> {
        #[cfg(test)]
        if let Some(ref bytes) = self.override_activation_verifier {
            return Ok(bytes.clone());
        }
        let files_pairs: Vec<(&str, bool)> =
            facts.files.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let payload = serde_json::to_vec(&json!({
            "files": files_pairs,
            "previous": &facts.previous,
            "deferred": &facts.observations,
            "recovering": recovering,
            "images_changed": runtime_changed,
            "site_installed": old_target_present,
        }))
        .map_err(|_| UpdateFailure::new("invalid_native_activation_plan"))?;
        self.driver
            .run_candidate_verifier(
                tree,
                &["--plan-activation-v2"],
                Some(&payload),
                "invalid_native_activation_plan",
            )
            .await
    }

    fn verify_release_handoff(
        &self,
        stage: &Path,
        manifest: &Value,
        switches: &HostSwitches,
    ) -> OrchestratorResult<ReleaseHandoff> {
        let Some(build) = read_build_json(stage)? else {
            if switches.storage_only {
                return Err(UpdateFailure::new("native_package_incomplete"));
            }
            if state_str(&self.state, "nativeComposeOwner") == Some("native-compose-v1") {
                return Err(UpdateFailure::new("native_compose_downgrade"));
            }
            if state_str(&self.state, "nativeRelayOwner") == Some("native-relay-v1") {
                return Err(UpdateFailure::new("native_relay_handoff_required"));
            }
            if state_str(&self.state, "nativeFunctionOwner") == Some("native-functions-v1") {
                return Err(UpdateFailure::new("native_function_handoff_required"));
            }
            return Ok(ReleaseHandoff::default());
        };

        let files_arr = manifest
            .get("files")
            .and_then(Value::as_array)
            .ok_or_else(|| UpdateFailure::new("invalid_release_file_list"))?;
        let mut incoming_paths = BTreeSet::new();
        let mut notices_files = BTreeMap::new();
        for item in files_arr {
            let path = item
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| UpdateFailure::new("unsafe_release_path"))?;
            incoming_paths.insert(path.to_owned());
            if path.starts_with(gateway::PDF_NOTICES_PREFIX) {
                let size = item
                    .get("size")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| UpdateFailure::new("invalid_native_pdf_notices"))?;
                let sha = item
                    .get("sha256")
                    .and_then(Value::as_str)
                    .ok_or_else(|| UpdateFailure::new("invalid_native_pdf_notices"))?
                    .to_owned();
                notices_files.insert(path.to_owned(), (size, sha));
            }
        }
        let runtime_image_services: BTreeSet<String> = manifest
            .get("runtime")
            .and_then(|r| r.get("images"))
            .and_then(Value::as_array)
            .ok_or_else(|| UpdateFailure::new("missing_reviewed_image_inventory"))?
            .iter()
            .filter_map(|i| i.get("service").and_then(Value::as_str).map(str::to_owned))
            .collect();

        if switches.storage_only {
            let migrations_empty = manifest
                .get("migrations")
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty);
            if !migrations_empty || !check_manifest_prefix(manifest, &BTreeSet::new())? {
                return Err(UpdateFailure::new(
                    "storage_only_requires_migration_free_release",
                ));
            }
        }

        let ctx = NativeHandoffContext {
            state_compose_owner: state_str(&self.state, "nativeComposeOwner").map(str::to_owned),
            state_relay_owner: state_str(&self.state, "nativeRelayOwner").map(str::to_owned),
            state_function_owner: state_str(&self.state, "nativeFunctionOwner").map(str::to_owned),
            no_edge: switches.no_edge,
            all_edge_handlers_native: switches.all_edge_handlers_native,
            storage_only: switches.storage_only,
            deliveries: switches.deliveries.clone(),
            workers: switches.workers.clone(),
        };
        let flags = gateway::verify_native_handoff_profile(
            &build,
            &incoming_paths,
            &runtime_image_services,
            &notices_files,
            &ctx,
        )
        .map_err(UpdateFailure::new)?;

        if switches.storage_only {
            if build.get("scheduleOwner").and_then(Value::as_str) != Some("native-schedules-v2") {
                return Err(UpdateFailure::new("native_scheduler_upgrade_required"));
            }
            if build.get("ingress").and_then(Value::as_str) != Some("native-ingress-v1") {
                return Err(UpdateFailure::new("native_gateway_verifier_required"));
            }
            if build.get("storageBaseline").and_then(Value::as_str) != Some("storage-d9d0bed6-v1") {
                return Err(UpdateFailure::new("native_baseline_verifier_required"));
            }
            verify_candidate_verifier(stage, self.driver.expected_root_uid())?;
        }

        Ok(ReleaseHandoff {
            native_compose: flags.native_compose,
            native_relay: flags.native_relay,
            function_only: flags.function_only,
            delivery_only: flags.delivery_only,
            delivery_plan: flags.delivery_plan,
        })
    }

    async fn verify_native_release_and_baseline(
        &mut self,
        stage: &Path,
        manifest: &Value,
        handoff: &ReleaseHandoff,
    ) -> OrchestratorResult<bool> {
        let migrations_empty = manifest
            .get("migrations")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty);
        if !migrations_empty || !check_manifest_prefix(manifest, &BTreeSet::new())? {
            return Err(UpdateFailure::new(
                "storage_only_requires_migration_free_release",
            ));
        }

        let incoming: BTreeSet<&str> = manifest
            .get("files")
            .and_then(Value::as_array)
            .ok_or_else(|| UpdateFailure::new("invalid_release_file_list"))?
            .iter()
            .filter_map(|i| i.get("path").and_then(Value::as_str))
            .collect();
        let installed: BTreeSet<&str> = self
            .state
            .get("installedRuntimeFiles")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();

        let monitor_unit_verified = if installed.contains(config::MONITOR_SCRIPT)
            && !incoming.contains(config::MONITOR_SCRIPT)
            && incoming.contains(config::MONITOR_SERVICE)
        {
            let facts = self
                .driver
                .command(
                    "/usr/bin/systemctl",
                    &[
                        "show",
                        "--all",
                        "--property=LoadState,NeedDaemonReload,ExecStart",
                        compose::MONITOR_UNIT,
                    ],
                    None,
                    10,
                    "native_monitor_unit_review_required",
                )
                .await?;
            let verdict = self
                .driver
                .run_candidate_verifier(
                    stage,
                    &["--verify-monitor-unit"],
                    Some(&facts),
                    "native_monitor_unit_review_required",
                )
                .await?;
            if verdict != b"native-monitor-unit-v1\n" {
                return Err(UpdateFailure::new("native_monitor_unit_review_required"));
            }
            true
        } else {
            false
        };

        let caddy_path = compose::no_symlink_under(stage, "deploy/hostinger/Caddyfile")
            .map_err(|_| UpdateFailure::new("invalid_native_gateway"))?;
        let caddy_bytes = read_plain_limited(
            &caddy_path,
            gateway::MAX_GATEWAY_FILE_BYTES as u64,
            "invalid_native_gateway",
        )?;
        if caddy_bytes.is_empty() || std::str::from_utf8(&caddy_bytes).is_err() {
            return Err(UpdateFailure::new("invalid_native_gateway"));
        }
        let routes_verdict = self
            .driver
            .run_candidate_verifier(
                stage,
                &["--verify-storage-routes"],
                Some(&caddy_bytes),
                "native_gateway_route_mismatch",
            )
            .await?;
        gateway::verify_storage_routes_verdict(&routes_verdict).map_err(UpdateFailure::new)?;

        if self.no_edge {
            if incoming.contains("deploy/hostinger/selfhost/envoy/cds.yaml") {
                let cds_path =
                    compose::no_symlink_under(stage, "deploy/hostinger/selfhost/envoy/cds.yaml")
                        .map_err(|_| UpdateFailure::new("native_cluster_mismatch"))?;
                let cds_bytes = read_plain_limited(
                    &cds_path,
                    gateway::MAX_GATEWAY_FILE_BYTES as u64,
                    "native_cluster_mismatch",
                )?;
                let cds_native_path = compose::no_symlink_under(
                    stage,
                    "deploy/hostinger/selfhost/envoy/cds.native.yaml",
                )
                .map_err(|_| UpdateFailure::new("native_cluster_mismatch"))?;
                let cds_native = read_plain_limited(
                    &cds_native_path,
                    gateway::MAX_GATEWAY_FILE_BYTES as u64,
                    "native_cluster_mismatch",
                )?;
                let rendered = self
                    .driver
                    .run_candidate_verifier(
                        stage,
                        &["--render-native-clusters"],
                        Some(&cds_bytes),
                        "native_cluster_mismatch",
                    )
                    .await?;
                if rendered.is_empty() || rendered != cds_native {
                    return Err(UpdateFailure::new("native_cluster_mismatch"));
                }
            } else {
                let gw_caddy_path =
                    compose::no_symlink_under(stage, "deploy/hostinger/selfhost/caddy/Caddyfile")
                        .map_err(|_| UpdateFailure::new("invalid_native_gateway"))?;
                let gw_caddy_bytes = read_plain_limited(
                    &gw_caddy_path,
                    gateway::MAX_GATEWAY_FILE_BYTES as u64,
                    "invalid_native_gateway",
                )?;
                if gw_caddy_bytes.is_empty() || std::str::from_utf8(&gw_caddy_bytes).is_err() {
                    return Err(UpdateFailure::new("invalid_native_gateway"));
                }
            }
            if handoff.native_relay {
                let compose_path =
                    compose::no_symlink_under(stage, "deploy/hostinger/selfhost/compose.yml")
                        .map_err(|_| UpdateFailure::new("invalid_native_compose"))?;
                let compose_bytes = read_plain_limited(
                    &compose_path,
                    gateway::MAX_GATEWAY_FILE_BYTES as u64,
                    "invalid_native_compose",
                )?;
                let compose_text = std::str::from_utf8(&compose_bytes)
                    .map_err(|_| UpdateFailure::new("invalid_native_compose"))?;
                if handoff.native_compose {
                    let native_gw = compose::no_symlink_under(
                        stage,
                        "deploy/hostinger/selfhost/compose.native.yml",
                    )
                    .map_err(|_| UpdateFailure::new("native_compose_mismatch"))?;
                    let mail_admin = compose::no_symlink_under(
                        stage,
                        "deploy/hostinger/finance/native-mail-admin.yml",
                    )
                    .map_err(|_| UpdateFailure::new("native_compose_mismatch"))?;
                    let gw_sha = compose::digest_file(&native_gw)
                        .map_err(|_| UpdateFailure::new("native_compose_mismatch"))?;
                    let admin_sha = compose::digest_file(&mail_admin)
                        .map_err(|_| UpdateFailure::new("native_compose_mismatch"))?;
                    let verdict = self
                        .driver
                        .run_candidate_verifier(
                            stage,
                            &["--verify-native-compose"],
                            Some(&compose_bytes),
                            "native_compose_mismatch",
                        )
                        .await?;
                    gateway::verify_native_compose_verdict(
                        compose_text,
                        &verdict,
                        true,
                        &gw_sha,
                        &admin_sha,
                    )
                    .map_err(UpdateFailure::new)?;
                } else {
                    let verdict = self
                        .driver
                        .run_candidate_verifier(
                            stage,
                            &["--verify-native-relay"],
                            Some(&compose_bytes),
                            "native_relay_mismatch",
                        )
                        .await?;
                    gateway::verify_native_compose_verdict(compose_text, &verdict, false, "", "")
                        .map_err(UpdateFailure::new)?;
                }
            }
        }

        let query_bytes = self
            .driver
            .run_candidate_verifier(
                stage,
                &["--emit-storage-history"],
                None,
                "unverified_storage_history_query",
            )
            .await?;
        if config::sha256_hex(&query_bytes) != config::STORAGE_HISTORY_QUERY_SHA256 {
            return Err(UpdateFailure::new("unverified_storage_history_query"));
        }
        let query = std::str::from_utf8(&query_bytes)
            .map_err(|_| UpdateFailure::new("unverified_storage_history_query"))?;
        let facts = self.driver.sql(query, "postgres", "postgres").await?;
        if facts.is_empty() || facts.len() > MAX_STORAGE_HISTORY_BYTES {
            return Err(UpdateFailure::new("storage_history_missing"));
        }
        let verdict = self
            .driver
            .run_candidate_verifier(
                stage,
                &["--verify-storage-history"],
                Some(facts.as_bytes()),
                "installed_migration_prefix_mismatch",
            )
            .await?;
        if verdict.trim_ascii() != b"storage-d9d0bed6-v1" {
            return Err(UpdateFailure::new("installed_migration_prefix_mismatch"));
        }

        Ok(monitor_unit_verified)
    }

    async fn direct_edge_modules(
        &mut self,
        stage: &Path,
        switches: &HostSwitches,
        handoff: &ReleaseHandoff,
    ) -> OrchestratorResult<BTreeSet<String>> {
        let mut flags: Vec<&str> = config::EDGE_GROUP_DIGESTS
            .iter()
            .filter_map(|&(name, _)| switches.edge_groups.contains(name).then_some(name))
            .collect();
        let mut delivery: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut modules: BTreeSet<String> = BTreeSet::new();

        if handoff.delivery_only {
            delivery.insert(
                "delivery".to_owned(),
                gateway::LEGACY_DELIVERY_FILES
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect(),
            );
            if handoff.native_relay {
                delivery.insert(
                    "relay".to_owned(),
                    gateway::LEGACY_RELAY_INPUTS
                        .iter()
                        .map(|s| (*s).to_owned())
                        .collect(),
                );
            }
            if handoff.delivery_plan {
                if delivery.contains_key("delivery") {
                    flags.push("delivery");
                }
                if delivery.contains_key("relay") {
                    flags.push("relay");
                }
            } else {
                for paths in delivery.values() {
                    modules.extend(paths.iter().cloned());
                }
            }
        }

        if flags.is_empty() {
            return Ok(modules);
        }

        let payload = serde_json::to_vec(&flags)
            .map_err(|_| UpdateFailure::new("invalid_native_edge_plan"))?;
        let out = self
            .driver
            .run_candidate_verifier(
                stage,
                &["--edge-retirement"],
                Some(&payload),
                "invalid_native_edge_plan",
            )
            .await?;
        let verified = gateway::verify_edge_retirement_response(&out, &flags, &delivery)
            .map_err(UpdateFailure::new)?;
        modules.extend(verified);
        Ok(modules)
    }

    pub(crate) fn defer_network_retry(
        &mut self,
        code: &str,
        commit: Option<&str>,
    ) -> OrchestratorResult<Value> {
        let prev_attempts = self
            .state
            .get("networkRetryAttempts")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        let attempts = (prev_attempts + 1).min(RETRY_MAX_ATTEMPTS);
        let delay = RETRY_MAX_SECONDS.min(RETRY_BASE_SECONDS * (1i64 << (attempts - 1)));
        let now = self.driver.now_utc();
        let deadline = now
            .checked_add(SignedDuration::from_secs(delay))
            .map_err(|_| UpdateFailure::new("unexpected_update_failure"))?;
        let retry_at = now_utc_iso(deadline);
        if let Some(c) = commit
            && state_str(&self.state, "failedCommit") == Some(c)
        {
            self.state.insert("failedCommit".to_owned(), Value::Null);
        }
        self.state.insert(
            "status".to_owned(),
            Value::String("waiting_for_network_retry".to_owned()),
        );
        self.state
            .insert("networkRetryAttempts".to_owned(), json!(attempts));
        self.state.insert(
            "nextNetworkRetryAt".to_owned(),
            Value::String(retry_at.clone()),
        );
        self.state.insert(
            "lastTransientFailureCode".to_owned(),
            Value::String(code.to_owned()),
        );
        self.state.insert(
            "lastTransientFailureAt".to_owned(),
            Value::String(now_utc_iso(now)),
        );
        save_state(&self.config.state_file, &self.state)?;
        Ok(json!({
            "status": "waiting_for_network_retry",
            "commit": commit,
            "retryAt": retry_at,
        }))
    }

    async fn verify_published_manifest(
        &mut self,
        manifest: &Value,
        release: &ReleaseCandidate,
    ) -> OrchestratorResult<()> {
        config::ensure_private_directory(&self.config.downloads_dir)?;
        let temp_dir = tempfile::Builder::new()
            .prefix("reviewed-identity-")
            .tempdir_in(&self.config.downloads_dir)
            .map_err(|_| UpdateFailure::new("unexpected_update_failure"))?;
        let dest = temp_dir.path().join("manifest.json");
        self.driver
            .download_manifest(&release.manifest_asset.browser_download_url, &dest)
            .await?;
        let raw = tokio::fs::read_to_string(&dest)
            .await
            .map_err(|_| UpdateFailure::new("invalid_reviewed_published_manifest"))?;
        let published: Value = serde_json::from_str(&raw)
            .map_err(|_| UpdateFailure::new("invalid_reviewed_published_manifest"))?;
        validate_manifest(&published)
            .map_err(|_| UpdateFailure::new("invalid_reviewed_published_manifest"))?;
        let pub_digest = migration::canonical_digest(&published).map_err(UpdateFailure::new)?;
        let man_digest = migration::canonical_digest(manifest).map_err(UpdateFailure::new)?;
        if pub_digest != man_digest {
            return Err(UpdateFailure::new(
                "reviewed_local_manifest_differs_from_release",
            ));
        }
        Ok(())
    }

    pub(crate) async fn verify_reviewed_release_identity(
        &mut self,
        manifest: &Value,
    ) -> OrchestratorResult<()> {
        let commit = manifest
            .get("commit")
            .and_then(Value::as_str)
            .ok_or_else(|| UpdateFailure::new("invalid_release_identity"))?;
        let head = self.driver.fetch_main_commit().await?;
        if head != commit {
            return Err(UpdateFailure::new(
                "reviewed_release_requires_eligible_current_main",
            ));
        }
        let release = self
            .driver
            .fetch_release_for_commit(commit, false)
            .await?
            .ok_or_else(|| UpdateFailure::new("reviewed_release_requires_eligible_current_main"))?;
        self.verify_published_manifest(manifest, &release).await
    }

    pub(crate) async fn verify_forward_retry_identity(
        &mut self,
        manifest: &Value,
    ) -> OrchestratorResult<()> {
        let commit = manifest
            .get("commit")
            .and_then(Value::as_str)
            .ok_or_else(|| UpdateFailure::new("invalid_release_identity"))?;
        let release = self
            .driver
            .fetch_release_for_commit(commit, true)
            .await?
            .ok_or_else(|| {
                UpdateFailure::new("forward_recovery_requires_published_failed_release")
            })?;
        self.verify_published_manifest(manifest, &release).await
    }

    pub(crate) async fn apply(
        &mut self,
        archive: &Path,
        manifest: &Value,
        reviewed_migration_plan: Option<&Path>,
    ) -> OrchestratorResult<Value> {
        validate_manifest(manifest)?;
        if reviewed_migration_plan.is_some() && !self.reviewed_global_lock_held {
            return Err(UpdateFailure::new(
                "reviewed_migration_requires_host_maintenance_lock",
            ));
        }
        let commit = manifest["commit"]
            .as_str()
            .ok_or_else(|| UpdateFailure::new("invalid_release_identity"))?
            .to_owned();
        let env = verify_public_build(&self.config, manifest)?;
        let switches = HostSwitches::from_config(&self.config)?;
        if super::uploads::required(&env, switches.no_edge) {
            let origin = env
                .get("PORTAL_APP_ORIGIN")
                .ok_or_else(|| UpdateFailure::new("upload_origin_missing"))?;
            self.driver.preflight_uploads(origin).await?;
        }
        self.storage_only = switches.storage_only;
        self.no_edge = switches.no_edge;
        self.removal_accounts = switches.removal_accounts;
        self.host_switches = switches.clone();
        self.driver
            .configure_compose_profile(switches.compose_profile());
        self.database_probes = None;
        self.verification_stage = None;
        self.stopped_native_units.clear();
        let cancel = self.cancel_signal.clone();
        let files_arr = manifest["files"]
            .as_array()
            .ok_or_else(|| UpdateFailure::new("invalid_release_file_list"))?;
        let total_files: u64 = files_arr
            .iter()
            .filter_map(|i| i.get("size").and_then(Value::as_u64))
            .sum();
        let stage_reserve = total_files
            .saturating_mul(2)
            .saturating_add(MAX_ARCHIVE)
            .saturating_add(MIN_FREE);
        self.check_disk_space(
            &self.config.root,
            stage_reserve,
            "insufficient_free_disk_for_release_staging",
        )?;

        let staging_root = self.config.control_dir.join("staging");
        config::ensure_private_directory(&staging_root)?;
        let stage_dir = tempfile::Builder::new()
            .prefix(&format!("{commit}-"))
            .tempdir_in(&staging_root)
            .map_err(|_| UpdateFailure::new("unexpected_update_failure"))?;
        let stage = stage_dir.path().to_path_buf();
        let mut rollback = stage.join(".rollback");
        let mut original = BTreeMap::new();
        let mut runtime_mutated = false;
        let mut stopped = false;
        let mut promoted = false;
        let mut checkpoint: Option<String> = None;
        let mut public_unblocked = false;
        let recovering = state_bool(&self.state, "manualRecoveryRequired");
        let mut mode = "validation".to_owned();
        let previous_relay =
            gateway::mail_relay_services(&self.config.source_dir).map_err(UpdateFailure::new)?;
        let old_target = self.driver.read_current_symlink(&self.config.www_dir)?;

        let attempt: OrchestratorResult<Value> = {
            let attempt_fut = async {
                let expected_files = expected_files_from_manifest(manifest)?;
                let archive_sha = manifest["archiveSha256"]
                    .as_str()
                    .ok_or_else(|| UpdateFailure::new("invalid_release_identity"))?;
                let archive_path = archive.to_path_buf();
                let archive_sha_owned = archive_sha.to_owned();
                let stage_path = stage.clone();
                let expected_files = tokio::task::spawn_blocking(move || {
                    tarball::unpack_verified(
                        &archive_path,
                        &archive_sha_owned,
                        &expected_files,
                        &stage_path,
                    )
                    .map(|_| expected_files)
                })
                .await
                .map_err(|_| UpdateFailure::new("unexpected_update_failure"))??;

                if env.get("PORTAL_RUST_RUNTIME").map(String::as_str) == Some("1")
                    && self.config.root != Path::new(DEFAULT_ROOT)
                {
                    return Err(UpdateFailure::new("unsupported_native_host"));
                }

                let handoff = self.verify_release_handoff(&stage, manifest, &switches)?;
                let mut monitor_unit_verified = false;
                let mut reviewed_plan: Option<ReviewedMigrationPlan> = None;
                let pending = if self.storage_only {
                    if reviewed_migration_plan.is_some() {
                        return Err(UpdateFailure::new("storage_only_disallows_migration_plan"));
                    }
                    monitor_unit_verified = self
                        .verify_native_release_and_baseline(&stage, manifest, &handoff)
                        .await?;
                    Vec::new()
                } else if let Some(plan_path) = reviewed_migration_plan {
                    let current_commit = state_str(&self.state, "currentCommit")
                        .unwrap_or("")
                        .to_owned();
                    let history = self.current_history().await?;
                    let uid = self.driver.expected_root_uid();
                    let (plan, pending) = migration::validate_reviewed_migration_plan(
                        &self.config.root,
                        plan_path,
                        &stage,
                        manifest,
                        &current_commit,
                        &history,
                        uid,
                    )
                    .map_err(UpdateFailure::new)?;
                    reviewed_plan = Some(plan);
                    pending
                } else {
                    self.plan_migrations(&stage, manifest).await?
                };
                if recovering && !pending.is_empty() {
                    return Err(UpdateFailure::new(
                        "forward_recovery_requires_applied_migrations",
                    ));
                }

                let omitted = if self.storage_only {
                    self.direct_edge_modules(&stage, &switches, &handoff)
                        .await?
                } else {
                    BTreeSet::new()
                };
                let native_compose = handoff.native_compose
                    || gateway::verify_native_compose_tree(&stage).map_err(UpdateFailure::new)?;
                let (facts, mut deferred) = compute_release_facts(
                    &self.config,
                    &self.state,
                    manifest,
                    &omitted,
                    native_compose,
                    self.storage_only,
                )?;

                let (runtime_changed, database_changed, _changed_services) =
                    self.verify_runtime(&stage, manifest).await?;
                if database_changed {
                    let pin = env
                        .get("PORTAL_RUST_DB_GUARD_SHA256")
                        .map(String::as_str)
                        .unwrap_or("");
                    self.verify_postgres_guard(&stage, pin).await?;
                }
                if let Ok(meta) =
                    tokio::fs::symlink_metadata(self.config.www_dir.join("current")).await
                    && !meta.file_type().is_symlink()
                {
                    return Err(UpdateFailure::new("static_current_must_be_release_symlink"));
                }

                let plan = self
                    .activation_plan(
                        &stage,
                        &facts,
                        recovering,
                        !pending.is_empty(),
                        runtime_changed,
                        old_target.is_some(),
                    )
                    .await?;
                mode = plan.mode.clone();

                if mode == "full" {
                    self.checkpoint_pin = self.checkpoint_owner(&env).await?;
                    if self.storage_only {
                        self.init_database_probes(&stage).await?;
                    }
                    self.preflight_space(&stage).await?;
                    self.driver.pull_runtime_images(&stage).await?;
                    self.preflight_space(&stage).await?;
                }

                let release = self.prepare_site(&stage, &commit, &expected_files)?;

                if mode == "full" {
                    check_cancelled(&cancel)?;
                    gateway::fence_gateway(&self.config.www_dir, FenceReason::UpdateInProgress)
                        .map_err(UpdateFailure::new)?;
                    stopped = true;

                    self.quiesce_native_units(&env).await?;
                    check_cancelled(&cancel)?;
                    self.detach_removal_auth().await?;
                    let writers = self.active_writers();
                    let stop_args = gateway::build_stop_writers_args(&writers, &previous_relay);
                    let stop_refs: Vec<&str> = stop_args.iter().map(String::as_str).collect();
                    self.driver
                        .compose(ComposeKind::Backend, &stop_refs, None, false)
                        .await?;

                    check_cancelled(&cancel)?;
                    let backup = self.backup(&commit).await?;
                    self.state.insert(
                        "lastBackup".to_owned(),
                        Value::String(backup.to_string_lossy().into_owned()),
                    );
                    if self.checkpoint_pin.is_some() {
                        self.state.insert(
                            "checkpointOwner".to_owned(),
                            Value::String("runtime-checkpoint-v2".to_owned()),
                        );
                    }
                    save_state(&self.config.state_file, &self.state)?;
                    rollback = backup.join("runtime-before");
                    config::ensure_private_directory(&rollback)?;

                    check_cancelled(&cancel)?;
                    let cp_id = self.create_checkpoint().await?;
                    checkpoint = Some(cp_id);

                    if database_changed {
                        let pin = env
                            .get("PORTAL_RUST_DB_GUARD_SHA256")
                            .map(String::as_str)
                            .unwrap_or("");
                        let pf = self.postgres_preflight(&stage, manifest, pin).await?;
                        self.state.insert("lastPostgresPreflight".to_owned(), pf);
                        save_state(&self.config.state_file, &self.state)?;
                    }
                    if !pending.is_empty() {
                        self.require_migration_headroom().await?;
                    }
                    if let (Some(plan_path), Some(initial_plan)) =
                        (reviewed_migration_plan, reviewed_plan.as_ref())
                    {
                        let current_commit = state_str(&self.state, "currentCommit")
                            .unwrap_or("")
                            .to_owned();
                        let history = self.current_history().await?;
                        let uid = self.driver.expected_root_uid();
                        let (current_plan, current_pending) =
                            migration::validate_reviewed_migration_plan(
                                &self.config.root,
                                plan_path,
                                &stage,
                                manifest,
                                &current_commit,
                                &history,
                                uid,
                            )
                            .map_err(UpdateFailure::new)?;
                        let cur_val = serde_json::to_value(&current_plan)
                            .map_err(|_| UpdateFailure::new("unexpected_update_failure"))?;
                        let cur_digest =
                            migration::canonical_digest(&cur_val).map_err(UpdateFailure::new)?;
                        let init_val = serde_json::to_value(initial_plan)
                            .map_err(|_| UpdateFailure::new("unexpected_update_failure"))?;
                        let init_digest =
                            migration::canonical_digest(&init_val).map_err(UpdateFailure::new)?;
                        if cur_digest != init_digest || current_pending != pending {
                            return Err(UpdateFailure::new(
                                "reviewed_plan_changed_during_preflight",
                            ));
                        }
                        self.verify_reviewed_release_identity(manifest).await?;
                        let consumed = migration::consume_reviewed_migration_plan(
                            &self.config.root,
                            initial_plan,
                        )
                        .map_err(UpdateFailure::new)?;
                        let consumed_val = serde_json::to_value(&consumed)
                            .map_err(|_| UpdateFailure::new("unexpected_update_failure"))?;
                        self.state
                            .insert("lastReviewedMigrationPlan".to_owned(), consumed_val);
                        save_state(&self.config.state_file, &self.state)?;
                    }

                    check_cancelled(&cancel)?;
                    runtime_mutated = true;
                    self.copy_runtime(CopyRuntimeParams {
                        tree: &stage,
                        manifest,
                        rollback: &rollback,
                        original: &mut original,
                        omitted: &omitted,
                        deferred: &mut deferred,
                        delivery_only: handoff.delivery_only || self.no_edge,
                        native_compose,
                        monitor_unit_verified,
                    })?;

                    self.driver
                        .compose(
                            ComposeKind::Backend,
                            &["up", "-d", "--wait", "db", "mailpit"],
                            None,
                            false,
                        )
                        .await?;
                    check_cancelled(&cancel)?;
                    self.collation_guard(manifest).await?;
                    if !pending.is_empty() {
                        self.apply_pending_migrations(&pending, reviewed_migration_plan.is_some())
                            .await?;
                    }
                    self.driver
                        .sql("NOTIFY pgrst, 'reload schema';", "postgres", "postgres")
                        .await?;
                    check_cancelled(&cancel)?;
                    self.start_writers().await?;
                    self.activate_web(plan.recreate_web).await?;
                    self.restart_native_units(true, false).await?;
                }

                check_cancelled(&cancel)?;
                verify_site_before_promotion(&self.config.www_dir, &release, &expected_files)?;
                self.driver
                    .promote_symlink(&self.config.www_dir, &format!("releases/{commit}"))?;
                promoted = true;

                let expected_index = tokio::fs::read(stage.join("site/index.html"))
                    .await
                    .map_err(|_| UpdateFailure::new("static_release_health_failed"))?;

                if mode == "full" {
                    self.driver
                        .health(&env, Some(&expected_index), true)
                        .await?;
                    if let Some(cp_id) = checkpoint.as_deref()
                        && self.checkpoint_pin.is_some()
                    {
                        self.checkpoint_step("release", "released", Some(cp_id))
                            .await?;
                    }
                    public_unblocked = true;
                    gateway::unfence_gateway(&self.config.www_dir).map_err(UpdateFailure::new)?;
                    if let Err(timer_err) = self.restart_native_units(false, true).await {
                        eprintln!("failed to restart native timers: {}", timer_err.code);
                        self.state
                            .insert("timerRestartFailed".to_owned(), Value::Bool(true));
                    } else {
                        self.state.remove("timerRestartFailed");
                    }
                }

                self.driver
                    .health(&env, Some(&expected_index), false)
                    .await?;

                if plan.controller_changed {
                    self.install_controller(&stage)?;
                }

                let file_hashes: BTreeMap<String, String> = files_arr
                    .iter()
                    .filter_map(|i| {
                        Some((
                            i.get("path")?.as_str()?.to_owned(),
                            i.get("sha256")?.as_str()?.to_owned(),
                        ))
                    })
                    .collect();
                let mut delivery_hashes = Map::new();
                for name in &plan.inventory.delivery {
                    if let Some(h) = file_hashes.get(name) {
                        delivery_hashes.insert(name.clone(), Value::String(h.clone()));
                    }
                }
                let mut edge_hashes = Map::new();
                for name in &plan.inventory.edge {
                    if let Some(h) = file_hashes.get(name) {
                        edge_hashes.insert(name.clone(), Value::String(h.clone()));
                    }
                }
                let deferred_obj: Map<String, Value> = deferred
                    .into_iter()
                    .map(|(k, v)| (k, Value::String(v)))
                    .collect();

                let previous_commit = self
                    .state
                    .get("currentCommit")
                    .cloned()
                    .unwrap_or(Value::Null);
                let applied_versions: Vec<Value> = pending
                    .iter()
                    .map(|p| Value::String(p.version.clone()))
                    .collect();

                self.state.insert(
                    "installedDeliveryHashes".to_owned(),
                    Value::Object(delivery_hashes),
                );
                self.state
                    .insert("installedEdgeHashes".to_owned(), Value::Object(edge_hashes));
                self.state
                    .insert("deferredEdgeHashes".to_owned(), Value::Object(deferred_obj));
                if self.storage_only {
                    self.state.insert(
                        "lastChangedImageServices".to_owned(),
                        json!(self.changed_image_services),
                    );
                } else {
                    self.state.remove("lastChangedImageServices");
                }
                if handoff.native_compose {
                    self.state.insert(
                        "nativeComposeOwner".to_owned(),
                        Value::String("native-compose-v1".to_owned()),
                    );
                }
                if handoff.native_relay {
                    self.state.insert(
                        "nativeRelayOwner".to_owned(),
                        Value::String("native-relay-v1".to_owned()),
                    );
                }
                if handoff.function_only {
                    self.state.insert(
                        "nativeFunctionOwner".to_owned(),
                        Value::String("native-functions-v1".to_owned()),
                    );
                }
                self.state
                    .insert("status".to_owned(), Value::String("updated".to_owned()));
                self.state
                    .insert("currentCommit".to_owned(), Value::String(commit.clone()));
                self.state
                    .insert("previousCommit".to_owned(), previous_commit);
                self.state.insert(
                    "lastSuccessAt".to_owned(),
                    Value::String(now_utc_iso(self.driver.now_utc())),
                );
                self.state.insert("failedCommit".to_owned(), Value::Null);
                self.state.insert("failureCode".to_owned(), Value::Null);
                self.state
                    .insert("manualRecoveryRequired".to_owned(), Value::Bool(false));
                self.state
                    .insert("forwardRetryAvailable".to_owned(), Value::Bool(false));
                self.state
                    .insert("bootstrapApproved".to_owned(), Value::Bool(false));
                self.state.insert(
                    "appliedMigrationVersions".to_owned(),
                    Value::Array(applied_versions),
                );
                self.state
                    .insert("lastUpdateMode".to_owned(), Value::String(mode.clone()));
                self.state
                    .insert("lastAttemptMode".to_owned(), Value::String(mode.clone()));
                self.state.insert(
                    "backupCreatedForCurrentUpdate".to_owned(),
                    Value::Bool(mode == "full"),
                );
                self.state.insert(
                    "installedRuntimeFiles".to_owned(),
                    json!(plan.runtime_files),
                );
                self.state
                    .insert("networkRetryAttempts".to_owned(), json!(0));
                self.state
                    .insert("nextNetworkRetryAt".to_owned(), Value::Null);
                save_state(&self.config.state_file, &self.state)?;

                Ok(json!({
                    "status": "updated",
                    "commit": commit,
                    "mode": mode,
                }))
            };
            if cancel.is_cancelled() {
                Err(UpdateFailure::new("update_cancelled"))
            } else {
                tokio::select! {
                    res = attempt_fut => res,
                    _ = cancel.cancelled() => Err(UpdateFailure::new("update_cancelled")),
                }
            }
        };
        self.database_probes = None;
        self.verification_stage = None;

        match attempt {
            Ok(result) => {
                self.stopped_native_units.clear();
                Ok(result)
            }
            Err(error) => {
                if error.code == "update_cancelled" {
                    let unpause_ok = if stopped {
                        self.driver.unpause_web_if_paused().await.is_ok()
                    } else {
                        true
                    };
                    if !unpause_ok {
                        eprintln!("failed to unpause web container during cancellation");
                    }
                    if !stopped && !runtime_mutated && !promoted {
                        self.stopped_native_units.clear();
                        return Err(error);
                    }
                    if !runtime_mutated && !promoted {
                        let resume_res: OrchestratorResult<()> = async {
                            if !unpause_ok {
                                return Err(UpdateFailure::new("web_unpause_failed"));
                            }
                            self.rollback_runtime(&original, &rollback)?;
                            self.driver
                                .compose(
                                    ComposeKind::Backend,
                                    &["up", "-d", "--wait", "db", "mailpit"],
                                    None,
                                    false,
                                )
                                .await?;
                            self.start_writers().await?;
                            self.driver
                                .compose(
                                    ComposeKind::Web,
                                    &["up", "-d", "--wait", "--force-recreate", "--no-deps", "web"],
                                    None,
                                    false,
                                )
                                .await?;
                            self.restart_native_units(false, false).await?;
                            self.driver.health(&env, None, true).await?;
                            if !recovering {
                                unfence_if_update_in_progress(&self.config.www_dir)?;
                                if let Err(timer_err) = self.restart_native_units(false, true).await
                                {
                                    eprintln!(
                                        "failed to restart native timers: {}",
                                        timer_err.code
                                    );
                                    self.state
                                        .insert("timerRestartFailed".to_owned(), Value::Bool(true));
                                } else {
                                    self.state.remove("timerRestartFailed");
                                }
                                self.driver.health(&env, None, false).await?;
                            }
                            Ok(())
                        }
                        .await;
                        let resumed_cleanly = resume_res.is_ok() && !recovering;
                        if !resumed_cleanly
                            && let Err(fence_err) = gateway::fence_gateway(
                                &self.config.www_dir,
                                FenceReason::OperatorRecoveryRequired,
                            )
                        {
                            eprintln!("failed to fence gateway during cancellation: {fence_err}");
                        }
                        self.state.insert(
                            "status".to_owned(),
                            Value::String(if resumed_cleanly {
                                "cancelled".to_owned()
                            } else {
                                "failed".to_owned()
                            }),
                        );
                        if !resumed_cleanly {
                            self.state
                                .insert("failedCommit".to_owned(), Value::String(commit));
                        }
                        self.state.insert(
                            "failureCode".to_owned(),
                            Value::String(error.code.to_owned()),
                        );
                        self.state.insert(
                            "lastFailureAt".to_owned(),
                            Value::String(now_utc_iso(self.driver.now_utc())),
                        );
                        self.state.insert(
                            "manualRecoveryRequired".to_owned(),
                            Value::Bool(!resumed_cleanly),
                        );
                        self.state
                            .insert("forwardRetryAvailable".to_owned(), Value::Bool(false));
                        self.state
                            .insert("lastAttemptMode".to_owned(), Value::String(mode));
                        self.state
                            .insert("automaticRollbackCompleted".to_owned(), Value::Bool(false));
                        save_state(&self.config.state_file, &self.state)?;
                        return Err(error);
                    }
                    // Cancellation after runtime mutation or promotion: unpause web to prevent
                    // TCP hangs, revert symlink if still fenced, and fail closed behind
                    // OperatorRecoveryRequired rather than exposing partially mutated state.
                    if promoted
                        && !public_unblocked
                        && let Some(ref old) = old_target
                    {
                        let _ = self.driver.promote_symlink(&self.config.www_dir, old);
                    }
                    if let Err(fence_err) = gateway::fence_gateway(
                        &self.config.www_dir,
                        FenceReason::OperatorRecoveryRequired,
                    ) {
                        eprintln!("failed to fence gateway during cancellation: {fence_err}");
                    }
                    self.state
                        .insert("status".to_owned(), Value::String("failed".to_owned()));
                    self.state
                        .insert("failedCommit".to_owned(), Value::String(commit));
                    self.state.insert(
                        "failureCode".to_owned(),
                        Value::String(error.code.to_owned()),
                    );
                    self.state.insert(
                        "lastFailureAt".to_owned(),
                        Value::String(now_utc_iso(self.driver.now_utc())),
                    );
                    self.state
                        .insert("manualRecoveryRequired".to_owned(), Value::Bool(true));
                    self.state.insert(
                        "forwardRetryAvailable".to_owned(),
                        Value::Bool(public_unblocked),
                    );
                    self.state
                        .insert("lastAttemptMode".to_owned(), Value::String(mode));
                    self.state
                        .insert("automaticRollbackCompleted".to_owned(), Value::Bool(false));
                    save_state(&self.config.state_file, &self.state)?;
                    return Err(error);
                }
                let mut fence_failed = false;
                if stopped
                    && public_unblocked
                    && let Err(fence_err) = gateway::fence_gateway(
                        &self.config.www_dir,
                        FenceReason::OperatorRecoveryRequired,
                    )
                {
                    eprintln!("failed to fence gateway during recovery: {fence_err}");
                    fence_failed = true;
                }
                let mut recovered = !stopped;
                if promoted
                    && let Some(ref old) = old_target
                    && self
                        .driver
                        .promote_symlink(&self.config.www_dir, old)
                        .is_err()
                {
                    recovered = false;
                }
                if stopped
                    && let Some(ref cp_id) = checkpoint
                    && !public_unblocked
                {
                    let rollback_res: OrchestratorResult<()> = async {
                        if runtime_mutated
                            && previous_relay.is_empty()
                            && !gateway::mail_relay_services(&self.config.source_dir)
                                .map_err(UpdateFailure::new)?
                                .is_empty()
                        {
                            self.driver
                                .compose(
                                    ComposeKind::Backend,
                                    &["rm", "--force", "--stop", "mail-relay"],
                                    None,
                                    false,
                                )
                                .await?;
                        }
                        self.rollback_runtime(&original, &rollback)?;
                        self.restore_checkpoint(cp_id, false, &env).await?;
                        if !recovering {
                            gateway::unfence_gateway(&self.config.www_dir)
                                .map_err(UpdateFailure::new)?;
                            if let Err(timer_err) = self.restart_native_units(false, true).await {
                                eprintln!("failed to restart native timers: {}", timer_err.code);
                                self.state
                                    .insert("timerRestartFailed".to_owned(), Value::Bool(true));
                            } else {
                                self.state.remove("timerRestartFailed");
                            }
                            self.driver.health(&env, None, false).await?;
                        }
                        Ok(())
                    }
                    .await;
                    recovered = rollback_res.is_ok();
                } else if stopped && !runtime_mutated {
                    let resume_res: OrchestratorResult<()> = async {
                        self.rollback_runtime(&original, &rollback)?;
                        self.driver
                            .compose(
                                ComposeKind::Backend,
                                &["up", "-d", "--wait", "db", "mailpit"],
                                None,
                                false,
                            )
                            .await?;
                        self.start_writers().await?;
                        self.driver
                            .compose(
                                ComposeKind::Web,
                                &["up", "-d", "--wait", "--force-recreate", "--no-deps", "web"],
                                None,
                                false,
                            )
                            .await?;
                        self.restart_native_units(false, false).await?;
                        self.driver.health(&env, None, true).await?;
                        if !recovering {
                            gateway::unfence_gateway(&self.config.www_dir)
                                .map_err(UpdateFailure::new)?;
                            if let Err(timer_err) = self.restart_native_units(false, true).await {
                                eprintln!("failed to restart native timers: {}", timer_err.code);
                                self.state
                                    .insert("timerRestartFailed".to_owned(), Value::Bool(true));
                            } else {
                                self.state.remove("timerRestartFailed");
                            }
                            self.driver.health(&env, None, false).await?;
                        }
                        Ok(())
                    }
                    .await;
                    recovered = resume_res.is_ok();
                }

                if (recovering || !recovered)
                    && let Err(fence_err) = gateway::fence_gateway(
                        &self.config.www_dir,
                        FenceReason::OperatorRecoveryRequired,
                    )
                {
                    eprintln!("failed to fence gateway during recovery: {fence_err}");
                    fence_failed = true;
                }
                if fence_failed {
                    recovered = false;
                }
                let manual_recovery = recovering || !recovered;
                let forward_retry = public_unblocked || (recovering && recovered);
                let auto_rollback =
                    recovered && !recovering && checkpoint.is_some() && !public_unblocked;

                self.state
                    .insert("status".to_owned(), Value::String("failed".to_owned()));
                self.state
                    .insert("failedCommit".to_owned(), Value::String(commit));
                self.state.insert(
                    "failureCode".to_owned(),
                    Value::String(error.code.to_owned()),
                );
                self.state.insert(
                    "lastFailureAt".to_owned(),
                    Value::String(now_utc_iso(self.driver.now_utc())),
                );
                self.state.insert(
                    "manualRecoveryRequired".to_owned(),
                    Value::Bool(manual_recovery),
                );
                self.state.insert(
                    "forwardRetryAvailable".to_owned(),
                    Value::Bool(forward_retry),
                );
                self.state
                    .insert("lastAttemptMode".to_owned(), Value::String(mode));
                self.state.insert(
                    "automaticRollbackCompleted".to_owned(),
                    Value::Bool(auto_rollback),
                );
                save_state(&self.config.state_file, &self.state)?;

                if error.is_runtime_image_pull && !stopped && !runtime_mutated && !promoted {
                    Err(error)
                } else {
                    Err(UpdateFailure::new(error.code))
                }
            }
        }
    }

    /// Acquire host/updater locks, enforce reboot/OS/recovery guards, and attempt at most one release.
    pub(crate) async fn once(
        &mut self,
        package: Option<&Path>,
        manifest_path: Option<&Path>,
        retry_failed: bool,
        reviewed_migration_plan: Option<&Path>,
    ) -> OrchestratorResult<Value> {
        let local = package.is_some() && manifest_path.is_some();
        if reviewed_migration_plan.is_some() && !local {
            return Err(UpdateFailure::new(
                "reviewed_migration_requires_explicit_local_release",
            ));
        }

        let _host_lock: Option<ReviewedHostLock> = if (reviewed_migration_plan.is_some()
            || (retry_failed && local))
            && !self.reviewed_global_lock_held
        {
            let lock = migration::acquire_reviewed_host_lock(
                self.driver.maintenance_lock_path(),
                self.driver.expected_root_uid(),
            )
            .map_err(UpdateFailure::new)?;
            self.reviewed_global_lock_held = true;
            Some(lock)
        } else {
            None
        };

        let result = self
            .once_inner(
                package,
                manifest_path,
                retry_failed,
                reviewed_migration_plan,
            )
            .await;

        if _host_lock.is_some() {
            self.reviewed_global_lock_held = false;
        }
        result
    }

    async fn once_inner(
        &mut self,
        package: Option<&Path>,
        manifest_path: Option<&Path>,
        retry_failed: bool,
        reviewed_migration_plan: Option<&Path>,
    ) -> OrchestratorResult<Value> {
        config::ensure_private_directory(&self.config.control_dir)?;
        let Some(_lock_guard) = acquire_updater_lock(&self.config.lock_file)? else {
            return Ok(json!({"status": "another_update_running"}));
        };

        self.state = load_state(&self.config.state_file)?;
        if self.driver.reboot_pending() {
            return Ok(json!({"status": "operating_system_reboot_pending"}));
        }

        let recovering = state_bool(&self.state, "manualRecoveryRequired");
        let local = package.is_some() && manifest_path.is_some();
        if recovering
            && !(retry_failed && local && state_bool(&self.state, "forwardRetryAvailable"))
        {
            return Ok(json!({
                "status": "operator_recovery_required",
                "commit": self.state.get("failedCommit").cloned().unwrap_or(Value::Null),
            }));
        }
        if recovering && reviewed_migration_plan.is_some() {
            return Err(UpdateFailure::new(
                "forward_recovery_requires_applied_migrations",
            ));
        }
        if self.driver.os_updates_busy().await? {
            return Ok(json!({"status": "operating_system_security_update_running"}));
        }
        if tokio::fs::symlink_metadata(&self.config.maintenance_flag)
            .await
            .is_ok()
            && !recovering
        {
            return Ok(json!({"status": "maintenance_already_active"}));
        }

        let failed_commit = state_str(&self.state, "failedCommit").map(str::to_owned);
        let verify_local_release = reviewed_migration_plan.is_some() || recovering;
        if retry_failed {
            self.state.insert("failedCommit".to_owned(), Value::Null);
        } else if let Some(val) = self.state.get("nextNetworkRetryAt")
            && !val.is_null()
        {
            let retry_str = val
                .as_str()
                .ok_or_else(|| UpdateFailure::new("invalid_network_retry_state"))?;
            let retry_ts: Timestamp = retry_str
                .parse()
                .map_err(|_| UpdateFailure::new("invalid_network_retry_state"))?;
            if retry_ts > self.driver.now_utc() {
                return Ok(json!({
                    "status": "waiting_for_network_retry",
                    "retryAt": retry_str,
                }));
            }
        }

        if let (Some(pkg_path), Some(mf_path)) = (package, manifest_path) {
            let mf_raw = tokio::fs::read_to_string(mf_path)
                .await
                .map_err(|_| UpdateFailure::new("invalid_release_manifest"))?;
            let manifest: Value = serde_json::from_str(&mf_raw)
                .map_err(|_| UpdateFailure::new("invalid_release_manifest"))?;
            validate_manifest(&manifest)?;
            let commit = manifest["commit"]
                .as_str()
                .ok_or_else(|| UpdateFailure::new("invalid_release_identity"))?;
            if retry_failed && verify_local_release && failed_commit.as_deref() != Some(commit) {
                return Err(UpdateFailure::new(
                    "reviewed_retry_requires_exact_failed_commit",
                ));
            }
            if !recovering && state_str(&self.state, "currentCommit") == Some(commit) {
                return Ok(json!({"status": "current", "commit": commit}));
            }
            if state_str(&self.state, "failedCommit") == Some(commit) {
                return Ok(json!({"status": "failed_release_suppressed", "commit": commit}));
            }
            if recovering {
                self.verify_forward_retry_identity(&manifest).await?;
            } else if verify_local_release {
                self.verify_reviewed_release_identity(&manifest).await?;
            }
            return self
                .apply(pkg_path, &manifest, reviewed_migration_plan)
                .await;
        }

        if state_str(&self.state, "currentCommit").is_none()
            && !state_bool(&self.state, "bootstrapApproved")
        {
            return Ok(json!({"status": "not_initialized"}));
        }

        let cand = match self.candidate().await {
            Ok(c) => c,
            Err(err) if err.code == "github_request_failed" => {
                return self.defer_network_retry(err.code, None);
            }
            Err(err) => return Err(err),
        };
        if cand.get("status").and_then(Value::as_str) != Some("candidate") {
            return Ok(cand);
        }
        let cand_commit = cand["commit"]
            .as_str()
            .ok_or_else(|| UpdateFailure::new("invalid_release_identity"))?
            .to_owned();
        let manifest_url = cand["assets"]["cms-release.json"]
            .as_str()
            .ok_or_else(|| UpdateFailure::new("missing_or_unsafe_release_asset"))?
            .to_owned();
        let archive_url = cand["assets"]["cms-release.tar.gz"]
            .as_str()
            .ok_or_else(|| UpdateFailure::new("missing_or_unsafe_release_asset"))?
            .to_owned();

        config::ensure_private_directory(&self.config.downloads_dir)?;
        enum DownloadStep {
            Advanced(Value),
            Ready(tempfile::TempDir, PathBuf, Value),
        }
        let cancel = self.cancel_signal.clone();
        let dl_attempt: OrchestratorResult<DownloadStep> = {
            let dl_fut = async {
                let required = MAX_ARCHIVE.checked_add(MIN_FREE).ok_or_else(|| {
                    UpdateFailure::new("insufficient_free_disk_for_release_download")
                })?;
                self.check_disk_space(
                    &self.config.root,
                    required,
                    "insufficient_free_disk_for_release_download",
                )?;
                let dl_dir = tempfile::Builder::new()
                    .prefix(&format!("{cand_commit}-"))
                    .tempdir_in(&self.config.downloads_dir)
                    .map_err(|_| UpdateFailure::new("release_download_failed"))?;
                let manifest_file = dl_dir.path().join("manifest.json");
                let archive_file = dl_dir.path().join("release.tar.gz");
                self.driver
                    .download_manifest(&manifest_url, &manifest_file)
                    .await?;
                let manifest_raw = tokio::fs::read_to_string(&manifest_file)
                    .await
                    .map_err(|_| UpdateFailure::new("incomplete_release_metadata_download"))?;
                let manifest: Value = serde_json::from_str(&manifest_raw)
                    .map_err(|_| UpdateFailure::new("incomplete_release_metadata_download"))?;
                validate_manifest(&manifest)?;
                if manifest["commit"].as_str() != Some(cand_commit.as_str()) {
                    return Err(UpdateFailure::new("release_manifest_commit_mismatch"));
                }
                let expected_archive_sha = manifest["archiveSha256"]
                    .as_str()
                    .ok_or_else(|| UpdateFailure::new("invalid_release_identity"))?;
                self.driver
                    .download_archive(
                        &archive_url,
                        &archive_file,
                        expected_archive_sha,
                        MAX_ARCHIVE,
                    )
                    .await?;
                let head = self.driver.fetch_main_commit().await?;
                if head != cand_commit {
                    return Ok(DownloadStep::Advanced(json!({
                        "status": "main_advanced_during_download",
                        "commit": head,
                    })));
                }
                Ok(DownloadStep::Ready(dl_dir, archive_file, manifest))
            };
            if cancel.is_cancelled() {
                Err(UpdateFailure::new("update_cancelled"))
            } else {
                tokio::select! {
                    res = dl_fut => res,
                    _ = cancel.cancelled() => Err(UpdateFailure::new("update_cancelled")),
                }
            }
        };
        let outcome: OrchestratorResult<Value> = match dl_attempt {
            Ok(DownloadStep::Advanced(val)) => Ok(val),
            Ok(DownloadStep::Ready(_dl_dir, archive_file, manifest)) => {
                self.apply(&archive_file, &manifest, None).await
            }
            Err(err) => Err(err),
        };

        match outcome {
            Ok(val) => Ok(val),
            Err(err) if err.code == "update_cancelled" => Err(err),
            Err(err) => {
                let transient = matches!(
                    err.code,
                    "github_request_failed"
                        | "release_download_failed"
                        | "incomplete_release_metadata_download"
                        | "archive_hash_or_size_mismatch"
                ) || err.is_runtime_image_pull;
                if transient && !state_bool(&self.state, "manualRecoveryRequired") {
                    return self.defer_network_retry(err.code, Some(&cand_commit));
                }
                if state_str(&self.state, "failedCommit") != Some(cand_commit.as_str()) {
                    self.state
                        .insert("status".to_owned(), Value::String("failed".to_owned()));
                    self.state
                        .insert("failedCommit".to_owned(), Value::String(cand_commit));
                    self.state
                        .insert("failureCode".to_owned(), Value::String(err.code.to_owned()));
                    self.state.insert(
                        "lastFailureAt".to_owned(),
                        Value::String(now_utc_iso(self.driver.now_utc())),
                    );
                    save_state(&self.config.state_file, &self.state)?;
                }
                Err(err)
            }
        }
    }
}

fn release_candidate_json(cand: &ReleaseCandidate) -> Value {
    json!({
        "status": "candidate",
        "commit": cand.commit,
        "assets": {
            RELEASE_ASSET_ARCHIVE: cand.archive_asset.browser_download_url,
            RELEASE_ASSET_MANIFEST: cand.manifest_asset.browser_download_url,
        }
    })
}

fn sum_plain_tree_bytes(dir: &Path, symlink_err: &'static str) -> OrchestratorResult<u64> {
    let meta = fs::symlink_metadata(dir).map_err(|_| UpdateFailure::new(symlink_err))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(UpdateFailure::new(symlink_err));
    }
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let entries = fs::read_dir(&cur).map_err(|_| UpdateFailure::new(symlink_err))?;
        for entry in entries {
            let entry = entry.map_err(|_| UpdateFailure::new(symlink_err))?;
            let path = entry.path();
            let info = fs::symlink_metadata(&path).map_err(|_| UpdateFailure::new(symlink_err))?;
            if info.file_type().is_symlink() {
                return Err(UpdateFailure::new(symlink_err));
            }
            if info.is_dir() {
                stack.push(path);
            } else if info.is_file() {
                total = total.saturating_add(info.len());
            }
        }
    }
    Ok(total)
}

/// Retained for legacy shared-asset classification of older release/Academy archives;
/// new portal builds emit `/sw.js` and `/push-sw.js`.
fn is_workbox_asset_name(name: &str) -> bool {
    let Some(stem) = name
        .strip_prefix("workbox-")
        .and_then(|s| s.strip_suffix(".js"))
    else {
        return false;
    };
    !stem.is_empty()
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn shared_asset(rel: &str) -> bool {
    rel.starts_with("assets/") || is_workbox_asset_name(rel)
}

fn verify_public_file(
    root: &Path,
    rel: &str,
    entry: &ExpectedEntry,
    error: &'static str,
) -> OrchestratorResult<()> {
    let path = compose::no_symlink_under(root, rel).map_err(|_| UpdateFailure::new(error))?;
    let meta = fs::symlink_metadata(&path).map_err(|_| UpdateFailure::new(error))?;
    if !meta.is_file() || meta.len() != entry.size {
        return Err(UpdateFailure::new(error));
    }
    #[cfg(unix)]
    if meta.nlink() != 1 || meta.mode() & 0o022 != 0 || meta.mode() & 0o004 == 0 {
        return Err(UpdateFailure::new(error));
    }
    let (digest, size) =
        tarball::sha256_file(&path, MAX_FILE).map_err(|_| UpdateFailure::new(error))?;
    if digest != entry.sha256 || size != entry.size {
        return Err(UpdateFailure::new(error));
    }
    Ok(())
}

fn verify_site_before_promotion(
    www: &Path,
    release: &Path,
    files: &ExpectedFiles,
) -> OrchestratorResult<()> {
    for (name, entry) in files {
        if let Some(rel) = name.strip_prefix("site/") {
            verify_public_file(release, rel, entry, "release_file_mismatch")?;
            if shared_asset(rel) {
                verify_public_file(www, rel, entry, "immutable_asset_collision")?;
            }
        }
    }
    Ok(())
}

fn acquire_updater_lock(path: &Path) -> OrchestratorResult<Option<File>> {
    #[cfg(unix)]
    {
        let mut opts = OpenOptions::new();
        opts.read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
        let file = opts
            .open(path)
            .map_err(|_| UpdateFailure::new("unexpected_update_failure"))?;
        match flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(Some(file)),
            Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
            Err(_) => Err(UpdateFailure::new("unexpected_update_failure")),
        }
    }
    #[cfg(not(unix))]
    {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|_| UpdateFailure::new("unexpected_update_failure"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(_)) => Err(UpdateFailure::new("unexpected_update_failure")),
        }
    }
}

fn map_evidence_io_err(err: io::Error) -> UpdateFailure {
    if err.kind() == io::ErrorKind::NotFound {
        UpdateFailure::new("installation_not_initialized")
    } else {
        UpdateFailure::new("installation_evidence_unavailable")
    }
}

#[cfg(unix)]
fn open_private_evidence_file(path: &Path, euid: u32) -> OrchestratorResult<File> {
    let mut opts = OpenOptions::new();
    opts.read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let file = opts.open(path).map_err(map_evidence_io_err)?;
    let meta = file.metadata().map_err(map_evidence_io_err)?;
    if !meta.is_file() || meta.uid() != euid || (meta.mode() & 0o077) != 0 {
        return Err(UpdateFailure::new("installation_evidence_not_private"));
    }
    Ok(file)
}

#[cfg(not(unix))]
fn open_private_evidence_file(path: &Path, _euid: u32) -> OrchestratorResult<File> {
    let meta = fs::symlink_metadata(path).map_err(map_evidence_io_err)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(UpdateFailure::new("installation_evidence_unavailable"));
    }
    OpenOptions::new()
        .read(true)
        .open(path)
        .map_err(map_evidence_io_err)
}

/// Read local installed CMS release evidence without querying GitHub or the runtime.
pub(crate) fn installed_release(root: &Path) -> OrchestratorResult<Value> {
    let private = root.join("private");
    let control = private.join("updates");
    let www = root.join("www");

    #[cfg(unix)]
    let euid = rustix::process::geteuid().as_raw();
    #[cfg(not(unix))]
    let euid = 0u32;

    for dir in [&private, &control] {
        let meta = fs::symlink_metadata(dir).map_err(map_evidence_io_err)?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(UpdateFailure::new("installation_evidence_not_private"));
        }
        #[cfg(unix)]
        if meta.uid() != euid || (meta.mode() & 0o077) != 0 {
            return Err(UpdateFailure::new("installation_evidence_not_private"));
        }
    }

    let lock_file = open_private_evidence_file(&control.join("updater.lock"), euid)?;
    #[cfg(unix)]
    match flock(&lock_file, FlockOperation::NonBlockingLockShared) {
        Ok(()) => {}
        Err(rustix::io::Errno::WOULDBLOCK) => {
            return Err(UpdateFailure::new("installation_update_running"));
        }
        Err(_) => return Err(UpdateFailure::new("installation_evidence_unavailable")),
    }
    #[cfg(not(unix))]
    match lock_file.try_lock_shared() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => {
            return Err(UpdateFailure::new("installation_update_running"));
        }
        Err(fs::TryLockError::Error(_)) => {
            return Err(UpdateFailure::new("installation_evidence_unavailable"));
        }
    }

    let state_file = open_private_evidence_file(&control.join("state.json"), euid)?;
    let mut raw = Vec::new();
    state_file
        .take(MAX_STATE_BYTES + 1)
        .read_to_end(&mut raw)
        .map_err(|_| UpdateFailure::new("installation_evidence_unavailable"))?;
    if raw.len() as u64 > MAX_STATE_BYTES {
        return Err(UpdateFailure::new("installation_state_invalid"));
    }
    let state: Value = serde_json::from_slice(&raw)
        .map_err(|_| UpdateFailure::new("installation_state_invalid"))?;
    let state_obj = state
        .as_object()
        .ok_or_else(|| UpdateFailure::new("installation_state_invalid"))?;
    if state_obj
        .get("manualRecoveryRequired")
        .and_then(Value::as_bool)
        == Some(true)
    {
        return Err(UpdateFailure::new("installation_recovery_required"));
    }
    if fs::symlink_metadata(www.join("maintenance.enabled")).is_ok() {
        return Err(UpdateFailure::new("installation_maintenance_active"));
    }
    let commit = match state_obj.get("currentCommit") {
        None | Some(Value::Null) => return Err(UpdateFailure::new("installation_not_initialized")),
        Some(Value::String(s)) if is_sha40(s) => s.clone(),
        _ => return Err(UpdateFailure::new("installation_state_invalid")),
    };

    let current = www.join("current");
    let current_meta = fs::symlink_metadata(&current)
        .map_err(|_| UpdateFailure::new("installation_release_mismatch"))?;
    if !current_meta.file_type().is_symlink() {
        return Err(UpdateFailure::new("installation_release_mismatch"));
    }
    let link_target =
        fs::read_link(&current).map_err(|_| UpdateFailure::new("installation_release_mismatch"))?;
    if link_target != Path::new(&format!("releases/{commit}")) {
        return Err(UpdateFailure::new("installation_release_mismatch"));
    }

    let releases = www.join("releases");
    let release = releases.join(&commit);
    for dir in [&www, &releases, &release] {
        let meta = fs::symlink_metadata(dir)
            .map_err(|_| UpdateFailure::new("installation_release_missing"))?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(UpdateFailure::new("installation_release_missing"));
        }
    }
    let index_meta = fs::symlink_metadata(release.join("index.html"))
        .map_err(|_| UpdateFailure::new("installation_release_missing"))?;
    if index_meta.file_type().is_symlink() || !index_meta.is_file() || index_meta.len() == 0 {
        return Err(UpdateFailure::new("installation_release_missing"));
    }

    let _ = lock_file;
    Ok(json!({
        "status": "installed",
        "version": format!("{CMS_RELEASE_PREFIX}{commit}"),
        "commit": commit,
    }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CliMode {
    Help,
    Check,
    Installed,
    Once,
    PlanMigrations,
    PackageRelease(Vec<OsString>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliInvocation {
    mode: CliMode,
    root: PathBuf,
    package: Option<PathBuf>,
    manifest: Option<PathBuf>,
    retry_failed: bool,
    reviewed_migration_plan: Option<PathBuf>,
    plan_output: Option<PathBuf>,
    history_file: Option<PathBuf>,
    installed_commit: Option<String>,
    plan_ttl_seconds: Option<i64>,
}

fn parse_cli(args: &[OsString]) -> Result<CliInvocation, String> {
    if args.is_empty() {
        return Err("One of --check, --installed, --once, --plan-migrations, or --package-release is required.".to_owned());
    }
    if args[0] == "--package-release" {
        return Ok(CliInvocation {
            mode: CliMode::PackageRelease(args[1..].to_vec()),
            root: PathBuf::from(DEFAULT_ROOT),
            package: None,
            manifest: None,
            retry_failed: false,
            reviewed_migration_plan: None,
            plan_output: None,
            history_file: None,
            installed_commit: None,
            plan_ttl_seconds: None,
        });
    }

    let mut check = false;
    let mut installed = false;
    let mut once = false;
    let mut plan_migrations = false;
    let mut root: Option<PathBuf> = None;
    let mut package: Option<PathBuf> = None;
    let mut manifest: Option<PathBuf> = None;
    let mut retry_failed = false;
    let mut reviewed_migration_plan: Option<PathBuf> = None;
    let mut plan_output: Option<PathBuf> = None;
    let mut history_file: Option<PathBuf> = None;
    let mut installed_commit: Option<String> = None;
    let mut plan_ttl_seconds: Option<i64> = None;

    let mut idx = 0;
    while idx < args.len() {
        let Some(flag) = args[idx].to_str() else {
            return Err("Arguments must be valid UTF-8.".to_owned());
        };
        let next_val = |i: &mut usize, name: &str| -> Result<OsString, String> {
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("Argument {name} requires a value."))
        };
        match flag {
            "--help" | "-h" => {
                return Ok(CliInvocation {
                    mode: CliMode::Help,
                    root: PathBuf::from(DEFAULT_ROOT),
                    package: None,
                    manifest: None,
                    retry_failed: false,
                    reviewed_migration_plan: None,
                    plan_output: None,
                    history_file: None,
                    installed_commit: None,
                    plan_ttl_seconds: None,
                });
            }
            "--check" => check = true,
            "--installed" => installed = true,
            "--once" => once = true,
            "--plan-migrations" => plan_migrations = true,
            "--retry-failed" => retry_failed = true,
            "--root" => root = Some(PathBuf::from(next_val(&mut idx, "--root")?)),
            "--package" => package = Some(PathBuf::from(next_val(&mut idx, "--package")?)),
            "--manifest" => manifest = Some(PathBuf::from(next_val(&mut idx, "--manifest")?)),
            "--reviewed-migration-plan" => {
                reviewed_migration_plan = Some(PathBuf::from(next_val(
                    &mut idx,
                    "--reviewed-migration-plan",
                )?));
            }
            "--plan-output" => {
                plan_output = Some(PathBuf::from(next_val(&mut idx, "--plan-output")?));
            }
            "--history-file" => {
                history_file = Some(PathBuf::from(next_val(&mut idx, "--history-file")?));
            }
            "--installed-commit" => {
                let val = next_val(&mut idx, "--installed-commit")?;
                let s = val
                    .to_str()
                    .ok_or_else(|| "Arguments must be valid UTF-8.".to_owned())?;
                installed_commit = Some(s.to_owned());
            }
            "--plan-ttl-seconds" => {
                let val = next_val(&mut idx, "--plan-ttl-seconds")?;
                let s = val
                    .to_str()
                    .ok_or_else(|| "Invalid --plan-ttl-seconds integer.".to_owned())?;
                let parsed: i64 = s
                    .parse()
                    .map_err(|_| "Invalid --plan-ttl-seconds integer.".to_owned())?;
                plan_ttl_seconds = Some(parsed);
            }
            other => return Err(format!("Unknown argument: {other}")),
        }
        idx += 1;
    }

    let mode_count =
        u8::from(check) + u8::from(installed) + u8::from(once) + u8::from(plan_migrations);
    if mode_count != 1 {
        return Err(
            "Exactly one mode (--check, --installed, --once, --plan-migrations, or --package-release) is required."
                .to_owned(),
        );
    }
    if package.is_some() != manifest.is_some() {
        return Err("Local packages require --package and --manifest together.".to_owned());
    }
    if (check || installed)
        && (package.is_some() || retry_failed || reviewed_migration_plan.is_some())
    {
        return Err(
            "Read-only inspection cannot apply a local release or reviewed plan.".to_owned(),
        );
    }
    if plan_migrations {
        if package.is_none() || retry_failed || reviewed_migration_plan.is_some() {
            return Err(
                "--plan-migrations requires a local release and cannot apply or retry.".to_owned(),
            );
        }
        if history_file.is_some() != installed_commit.is_some() {
            return Err(
                "Offline planning requires --history-file and --installed-commit together."
                    .to_owned(),
            );
        }
    } else if plan_output.is_some()
        || history_file.is_some()
        || installed_commit.is_some()
        || plan_ttl_seconds.is_some()
    {
        return Err("Plan construction options require --plan-migrations.".to_owned());
    }
    if reviewed_migration_plan.is_some() && (!once || package.is_none()) {
        return Err(
            "Reviewed application requires --once --package --manifest --reviewed-migration-plan."
                .to_owned(),
        );
    }

    let mode = if check {
        CliMode::Check
    } else if installed {
        CliMode::Installed
    } else if once {
        CliMode::Once
    } else {
        CliMode::PlanMigrations
    };

    Ok(CliInvocation {
        mode,
        root: root.unwrap_or_else(|| PathBuf::from(DEFAULT_ROOT)),
        package,
        manifest,
        retry_failed,
        reviewed_migration_plan,
        plan_output,
        history_file,
        installed_commit,
        plan_ttl_seconds,
    })
}

fn print_usage() {
    eprintln!(
        "Usage:\n  luminovia-updater --check [--root PATH]\n  luminovia-updater --installed [--root PATH]\n  luminovia-updater --once [--root PATH] [--package TAR --manifest JSON] [--retry-failed] [--reviewed-migration-plan JSON]\n  luminovia-updater --plan-migrations --package TAR --manifest JSON [--root PATH] [--plan-output JSON] [--history-file JSON --installed-commit SHA] [--plan-ttl-seconds SECS]\n  luminovia-updater --package-release --output DIR [--commit SHA] [--source-root DIR]"
    );
}

#[cfg(unix)]
fn spawn_shutdown_signal_watcher(cancel: CancelSignal) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigint = signal(SignalKind::interrupt()).ok();
        let mut sigterm = signal(SignalKind::terminate()).ok();
        tokio::select! {
            _ = async {
                if let Some(ref mut s) = sigint {
                    let _ = s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
            _ = async {
                if let Some(ref mut s) = sigterm {
                    let _ = s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
        eprintln!("received shutdown signal; cancelling update and running safe cleanup");
        cancel.trigger();
    })
}

#[cfg(not(unix))]
fn spawn_shutdown_signal_watcher(cancel: CancelSignal) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        eprintln!("received shutdown signal; cancelling update and running safe cleanup");
        cancel.trigger();
    })
}

async fn execute_cli(inv: CliInvocation) -> OrchestratorResult<Value> {
    match inv.mode {
        CliMode::Installed => installed_release(&inv.root),
        CliMode::Check => {
            let cfg = UpdaterConfig::from_root(&inv.root)?;
            let driver = SystemHostDriver::new(cfg.clone());
            let mut controller = UpdateController::new(cfg, driver)?;
            controller.candidate().await
        }
        CliMode::Once => {
            let cfg = UpdaterConfig::from_root(&inv.root)?;
            let driver = SystemHostDriver::new(cfg.clone());
            let mut controller = UpdateController::new(cfg, driver)?;
            let watcher = spawn_shutdown_signal_watcher(controller.cancel_signal.clone());
            let result = controller
                .once(
                    inv.package.as_deref(),
                    inv.manifest.as_deref(),
                    inv.retry_failed,
                    inv.reviewed_migration_plan.as_deref(),
                )
                .await;
            watcher.abort();
            result
        }
        CliMode::PlanMigrations => {
            let cfg = UpdaterConfig::from_root(&inv.root)?;
            let driver = SystemHostDriver::new(cfg.clone());
            let mut controller = UpdateController::new(cfg, driver)?;
            let pkg_path = inv
                .package
                .as_deref()
                .ok_or_else(|| UpdateFailure::new("invalid_release_manifest"))?;
            let mf_path = inv
                .manifest
                .as_deref()
                .ok_or_else(|| UpdateFailure::new("invalid_release_manifest"))?;
            let mf_raw = fs::read_to_string(mf_path)
                .map_err(|_| UpdateFailure::new("invalid_release_manifest"))?;
            let manifest: Value = serde_json::from_str(&mf_raw)
                .map_err(|_| UpdateFailure::new("invalid_release_manifest"))?;
            validate_manifest(&manifest)?;

            let history = match inv.history_file.as_deref() {
                Some(path) => migration::imported_history(path).map_err(UpdateFailure::new)?,
                None => controller.current_history().await?,
            };
            let installed_commit = match inv.installed_commit.as_deref() {
                Some(c) => c.to_owned(),
                None => state_str(&controller.state, "currentCommit")
                    .unwrap_or("")
                    .to_owned(),
            };
            let ttl = inv.plan_ttl_seconds.unwrap_or(3600);
            let expected_files = expected_files_from_manifest(&manifest)?;
            let archive_sha = manifest["archiveSha256"]
                .as_str()
                .ok_or_else(|| UpdateFailure::new("invalid_release_identity"))?;
            let stage = tempfile::Builder::new()
                .prefix("luminovia-reviewed-plan-")
                .tempdir()
                .map_err(|_| UpdateFailure::new("unexpected_update_failure"))?;
            tarball::unpack_verified(pkg_path, archive_sha, &expected_files, stage.path())?;
            let plan = migration::make_reviewed_migration_plan(
                &controller.config.root,
                pkg_path,
                stage.path(),
                &manifest,
                &history,
                &installed_commit,
                ttl,
            )
            .map_err(UpdateFailure::new)?;
            let plan_hash = match inv.plan_output.as_deref() {
                Some(out_path) => migration::write_reviewed_migration_plan(
                    &controller.config.root,
                    out_path,
                    &plan,
                    controller.driver.expected_root_uid(),
                )
                .map_err(UpdateFailure::new)?,
                None => {
                    let plan_val = serde_json::to_value(&plan)
                        .map_err(|_| UpdateFailure::new("invalid_reviewed_plan_format"))?;
                    migration::canonical_digest(&plan_val).map_err(UpdateFailure::new)?
                }
            };
            Ok(json!({
                "status": "migration_plan",
                "planSha256": plan_hash,
                "plan": plan,
            }))
        }
        CliMode::Help | CliMode::PackageRelease(_) => unreachable!(),
    }
}

/// CLI entrypoint for `luminovia-updater`.
pub(crate) async fn run(args: &[OsString]) -> ExitCode {
    let inv = match parse_cli(args) {
        Ok(inv) => inv,
        Err(msg) => {
            eprintln!("{msg}");
            print_usage();
            return ExitCode::from(2);
        }
    };
    match inv.mode {
        CliMode::Help => {
            print_usage();
            ExitCode::SUCCESS
        }
        CliMode::PackageRelease(ref pkg_args) => match packer::run_package(pkg_args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(msg) => {
                eprintln!("{msg}");
                ExitCode::FAILURE
            }
        },
        _ => match execute_cli(inv).await {
            Ok(val) => {
                println!(
                    "{}",
                    serde_json::to_string(&val).unwrap_or_else(|_| "{}".to_owned())
                );
                ExitCode::SUCCESS
            }
            Err(err) => {
                println!(
                    "{}",
                    serde_json::to_string(&json!({
                        "status": "failed",
                        "failureCode": err.code,
                    }))
                    .unwrap_or_else(|_| {
                        r#"{"failureCode":"unexpected_update_failure","status":"failed"}"#
                            .to_owned()
                    })
                );
                ExitCode::FAILURE
            }
        },
    }
}

#[cfg(test)]
use crate::maintenance::probe_queries as test_probe_queries;

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use serde_json::json;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::io::Write;
    use std::rc::Rc;
    use tempfile::TempDir;

    const COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const OLD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const KEY: &str = "sb_publishable_dddddddddddddddddddddddddddddddd";

    fn sha_hex(data: &[u8]) -> String {
        config::sha256_hex(data)
    }

    fn test_queries() -> UpdaterQueries {
        migration::verified_queries(&migration::built_in_updater_queries()).unwrap()
    }

    fn write_ustar_header(name: &str, size: u64) -> [u8; 512] {
        let mut block = [0u8; 512];
        let nb = name.as_bytes();
        assert!(nb.len() <= 100);
        block[..nb.len()].copy_from_slice(nb);
        let write_oct = |dst: &mut [u8], val: u64| {
            let w = dst.len() - 1;
            let s = format!("{val:0w$o}");
            dst[..w].copy_from_slice(s.as_bytes());
            dst[w] = 0;
        };
        let mode = if config::is_native_binary_path(name) {
            0o755
        } else {
            0o644
        };
        write_oct(&mut block[100..108], mode);
        write_oct(&mut block[108..116], 0);
        write_oct(&mut block[116..124], 0);
        write_oct(&mut block[124..136], size);
        write_oct(&mut block[136..148], 0);
        block[148..156].fill(b' ');
        block[156] = b'0';
        block[257..263].copy_from_slice(b"ustar\0");
        block[263..265].copy_from_slice(b"00");
        let sum: u32 = block.iter().map(|&b| u32::from(b)).sum();
        let cksum = format!("{sum:06o}\0 ");
        block[148..156].copy_from_slice(cksum.as_bytes());
        block
    }

    fn build_targz(files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
        let mut tar_bytes = Vec::new();
        for (name, data) in files {
            tar_bytes.extend_from_slice(&write_ustar_header(name, data.len() as u64));
            tar_bytes.extend_from_slice(data);
            let rem = data.len() % 512;
            if rem != 0 {
                tar_bytes.resize(tar_bytes.len() + (512 - rem), 0);
            }
        }
        tar_bytes.resize(tar_bytes.len() + 1024, 0);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&tar_bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn fixture(
        dir: &Path,
        extra: Option<BTreeMap<String, Vec<u8>>>,
    ) -> (PathBuf, Value, BTreeMap<String, Vec<u8>>) {
        let mut files = BTreeMap::from([
            (
                "site/index.html".to_owned(),
                b"<html>current CMS release</html>".to_vec(),
            ),
            (
                "site/assets/app-abc123.js".to_owned(),
                b"console.log('immutable public code')".to_vec(),
            ),
            (
                "deploy/hostinger/compose.yml".to_owned(),
                b"services: {}\n".to_vec(),
            ),
            (
                "deploy/hostinger/Caddyfile".to_owned(),
                b"{$PORTAL_DOMAIN} { respond 200 }\n".to_vec(),
            ),
            (
                "deploy/hostinger/selfhost/compose.yml".to_owned(),
                b"services: {}\n".to_vec(),
            ),
            (
                "supabase/migrations/20261116120000_add_example.sql".to_owned(),
                concat!(
                    "BEG",
                    "IN;\nCRE",
                    "ATE TABLE public.example(id integer);\nCOM",
                    "MIT;\n"
                )
                .as_bytes()
                .to_vec(),
            ),
        ]);
        if let Some(ext) = extra {
            files.extend(ext);
        }
        let archive = dir.join("release.tar.gz");
        let tgz = build_targz(&files);
        fs::write(&archive, &tgz).unwrap();
        let archive_sha = sha_hex(&tgz);
        let manifest_files: Vec<Value> = files
            .iter()
            .map(|(p, data)| {
                json!({
                    "path": p,
                    "size": data.len() as u64,
                    "sha256": sha_hex(data),
                })
            })
            .collect();
        let migrations: Vec<Value> = files
            .iter()
            .filter(|(p, _)| p.starts_with("supabase/migrations/"))
            .map(|(p, data)| {
                let version = p.rsplit('/').next().unwrap()[..14].to_owned();
                json!({
                    "version": version,
                    "path": p,
                    "sha256": sha_hex(data),
                })
            })
            .collect();
        let manifest = json!({
            "schemaVersion": 1,
            "repository": REPOSITORY,
            "branch": BRANCH,
            "commit": COMMIT,
            "archiveSha256": archive_sha,
            "files": manifest_files,
            "migrations": migrations,
            "runtime": {
                "postgresMajor": 17,
                "reviewed": true,
                "images": [{
                    "service": "db",
                    "image": format!("supabase/postgres:17.12.0@sha256:{}", "c".repeat(64)),
                }],
            },
            "publicBuild": {
                "apiUrl": "https://cms.luminovia.org/backend",
                "publishableKeySha256": sha_hex(KEY.as_bytes()),
            },
        });
        (archive, manifest, files)
    }

    fn setup_instance(dir: &Path) -> UpdaterConfig {
        let root = dir.join("instance");
        fs::create_dir_all(root.join("private")).unwrap();
        fs::create_dir_all(root.join("source")).unwrap();
        fs::create_dir_all(root.join("data/postgres")).unwrap();
        fs::create_dir_all(root.join("data/storage")).unwrap();
        fs::create_dir_all(root.join("www/releases/bootstrap/assets")).unwrap();
        fs::write(
            root.join("private/selfhost.env"),
            format!(
                "SUPABASE_PUBLIC_URL='https://cms.luminovia.org/backend'\nSUPABASE_PUBLISHABLE_KEY='{KEY}'\nPORTAL_APP_ORIGIN='https://cms.luminovia.org'\n"
            ),
        )
        .unwrap();
        fs::write(
            root.join("www/releases/bootstrap/index.html"),
            "old release",
        )
        .unwrap();
        #[cfg(unix)]
        {
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
            fs::set_permissions(root.join("private"), fs::Permissions::from_mode(0o700)).unwrap();
            std::os::unix::fs::symlink("releases/bootstrap", root.join("www/current")).unwrap();
        }
        UpdaterConfig::from_root(&root).unwrap()
    }

    fn install_runtime_files(cfg: &UpdaterConfig, files: &BTreeMap<String, Vec<u8>>) {
        for (name, bytes) in files {
            if name.starts_with("site/") {
                continue;
            }
            let dst = cfg.source_dir.join(name);
            fs::create_dir_all(dst.parent().unwrap()).unwrap();
            fs::write(&dst, bytes).unwrap();
            #[cfg(unix)]
            if config::is_native_binary_path(name) {
                fs::set_permissions(&dst, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    enum FakeCall {
        Compose(String, Vec<String>),
        Sql(String),
        Health(bool),
        Verifier(Vec<String>),
    }

    type DownloadManifestFn = Box<dyn FnMut(&str, &Path) -> OrchestratorResult<()>>;
    type DownloadArchiveFn = Box<dyn FnMut(&str, &Path, &str, u64) -> OrchestratorResult<()>>;
    type ComposeFn =
        Box<dyn FnMut(ComposeKind, &[&str], Option<&Path>) -> OrchestratorResult<Vec<u8>>>;
    type CommandFn = Box<dyn FnMut(&str, &[&str], Option<&[u8]>) -> OrchestratorResult<Vec<u8>>>;

    struct FakeDriver {
        now: Timestamp,
        reboot: bool,
        busy: bool,
        lock_path: PathBuf,
        root_uid: u32,
        free_bytes: u64,
        compose_profile: ComposeProfile,
        main_commits: VecDeque<OrchestratorResult<String>>,
        releases: BTreeMap<String, OrchestratorResult<Option<ReleaseCandidate>>>,
        download_manifest_fn: Option<DownloadManifestFn>,
        download_archive_fn: Option<DownloadArchiveFn>,
        compose_fn: Option<ComposeFn>,
        pull_results: VecDeque<OrchestratorResult<()>>,
        sql_results: VecDeque<OrchestratorResult<String>>,
        command_fn: Option<CommandFn>,
        fail_upload_preflight: bool,
        fail_health_once: bool,
        fail_public_health: bool,
        health_error: Option<UpdateFailure>,
        guard_path: Option<PathBuf>,
        web_paused: bool,
        unpause_calls: usize,
        calls: Vec<FakeCall>,
        sql_queries: Vec<(String, String, String)>,
        #[cfg(not(unix))]
        mem_symlink: RefCell<Option<String>>,
    }

    impl FakeDriver {
        fn new(dir: &Path) -> Self {
            #[cfg(unix)]
            let uid = rustix::process::geteuid().as_raw();
            #[cfg(not(unix))]
            let uid = 0u32;
            Self {
                now: "2026-12-17T12:00:00Z".parse().unwrap(),
                reboot: false,
                busy: false,
                lock_path: dir.join("maintenance.lock"),
                root_uid: uid,
                free_bytes: 64 * 1024 * 1024 * 1024,
                compose_profile: ComposeProfile::default(),
                main_commits: VecDeque::new(),
                releases: BTreeMap::new(),
                download_manifest_fn: None,
                download_archive_fn: None,
                compose_fn: None,
                pull_results: VecDeque::new(),
                sql_results: VecDeque::new(),
                command_fn: None,
                fail_upload_preflight: false,
                fail_health_once: false,
                fail_public_health: false,
                health_error: None,
                guard_path: Some(PathBuf::from("/guard")),
                web_paused: false,
                unpause_calls: 0,
                calls: Vec::new(),
                sql_queries: Vec::new(),
                #[cfg(not(unix))]
                mem_symlink: RefCell::new(Some("releases/bootstrap".to_owned())),
            }
        }
    }

    impl HostDriver for FakeDriver {
        fn preflight_uploads<'a>(
            &'a self,
            _origin: &'a str,
        ) -> BoxFuture<'a, OrchestratorResult<()>> {
            let fail = self.fail_upload_preflight;
            Box::pin(async move {
                if fail {
                    return Err(UpdateFailure::new("upload_scanner_unavailable"));
                }
                Ok(())
            })
        }
        fn now_utc(&self) -> Timestamp {
            self.now
        }

        fn reboot_pending(&self) -> bool {
            self.reboot
        }

        fn maintenance_lock_path(&self) -> &Path {
            &self.lock_path
        }

        fn expected_root_uid(&self) -> u32 {
            self.root_uid
        }

        fn disk_free_bytes(&self, _path: &Path) -> OrchestratorResult<u64> {
            Ok(self.free_bytes)
        }

        fn os_updates_busy(&mut self) -> BoxFuture<'_, OrchestratorResult<bool>> {
            Box::pin(async move { Ok(self.busy) })
        }

        fn fetch_main_commit(&mut self) -> BoxFuture<'_, OrchestratorResult<String>> {
            Box::pin(async move {
                self.main_commits
                    .pop_front()
                    .unwrap_or_else(|| Ok(COMMIT.to_owned()))
            })
        }

        fn fetch_release_for_commit<'a>(
            &'a mut self,
            commit: &'a str,
            _require_prerelease: bool,
        ) -> BoxFuture<'a, OrchestratorResult<Option<ReleaseCandidate>>> {
            Box::pin(async move {
                if let Some(res) = self.releases.get(commit) {
                    res.clone()
                } else {
                    Ok(None)
                }
            })
        }

        fn download_manifest<'a>(
            &'a mut self,
            url: &'a str,
            dest: &'a Path,
        ) -> BoxFuture<'a, OrchestratorResult<()>> {
            Box::pin(async move {
                if let Some(ref mut f) = self.download_manifest_fn {
                    f(url, dest)
                } else {
                    Err(UpdateFailure::new("release_download_failed"))
                }
            })
        }

        fn download_archive<'a>(
            &'a mut self,
            url: &'a str,
            dest: &'a Path,
            expected_sha256: &'a str,
            max_bytes: u64,
        ) -> BoxFuture<'a, OrchestratorResult<()>> {
            Box::pin(async move {
                if let Some(ref mut f) = self.download_archive_fn {
                    f(url, dest, expected_sha256, max_bytes)
                } else {
                    Err(UpdateFailure::new("release_download_failed"))
                }
            })
        }

        fn compose<'a>(
            &'a mut self,
            kind: ComposeKind,
            arguments: &'a [&'a str],
            tree: Option<&'a Path>,
            _base_database: bool,
        ) -> BoxFuture<'a, OrchestratorResult<Vec<u8>>> {
            Box::pin(async move {
                let kind_str = match kind {
                    ComposeKind::Backend => "backend",
                    ComposeKind::Web => "web",
                };
                self.calls.push(FakeCall::Compose(
                    kind_str.to_owned(),
                    arguments.iter().map(|s| (*s).to_owned()).collect(),
                ));
                if let Some(ref mut f) = self.compose_fn {
                    f(kind, arguments, tree)
                } else if arguments == ["config", "--format", "json"] {
                    match kind {
                        ComposeKind::Backend => Ok(serde_json::to_vec(&json!({
                            "services": {
                                "db": {
                                    "image": format!("supabase/postgres:17.12.0@sha256:{}", "c".repeat(64)),
                                }
                            }
                        }))
                        .unwrap()),
                        ComposeKind::Web => Ok(br#"{"services":{}}"#.to_vec()),
                    }
                } else {
                    Ok(b"{}".to_vec())
                }
            })
        }

        fn pull_runtime_images<'a>(
            &'a mut self,
            _tree: &'a Path,
        ) -> BoxFuture<'a, OrchestratorResult<()>> {
            Box::pin(async move {
                self.calls.push(FakeCall::Compose(
                    "backend".to_owned(),
                    vec!["pull".to_owned(), "--quiet".to_owned()],
                ));
                self.pull_results.pop_front().unwrap_or(Ok(()))
            })
        }

        fn sql<'a>(
            &'a mut self,
            source: &'a str,
            database: &'a str,
            user: &'a str,
        ) -> BoxFuture<'a, OrchestratorResult<String>> {
            Box::pin(async move {
                self.calls.push(FakeCall::Sql(source.to_owned()));
                self.sql_queries
                    .push((source.to_owned(), database.to_owned(), user.to_owned()));
                self.sql_results
                    .pop_front()
                    .unwrap_or_else(|| Ok(String::new()))
            })
        }

        fn command<'a>(
            &'a mut self,
            program: &'a str,
            args: &'a [&'a str],
            stdin_data: Option<&'a [u8]>,
            _timeout_secs: u64,
            _error_code: &'static str,
        ) -> BoxFuture<'a, OrchestratorResult<Vec<u8>>> {
            Box::pin(async move {
                if let Some(ref mut f) = self.command_fn {
                    f(program, args, stdin_data)
                } else if args.first().copied() == Some("--postgres-preflight-plan") {
                    Ok(b"postgres-preflight-v1\n".to_vec())
                } else if args.first().copied() == Some("--postgres-preflight") {
                    let req: Value = stdin_data
                        .and_then(|raw| serde_json::from_slice(raw).ok())
                        .unwrap_or(Value::Null);
                    let image = req
                        .get("image")
                        .and_then(Value::as_str)
                        .unwrap_or("postgres");
                    Ok(serde_json::to_vec(&json!({
                        "status": "passed",
                        "candidateImage": image,
                    }))
                    .unwrap())
                } else {
                    Ok(Vec::new())
                }
            })
        }

        fn health<'a>(
            &'a mut self,
            _env: &'a BTreeMap<String, String>,
            _expected_index: Option<&'a [u8]>,
            private_api: bool,
        ) -> BoxFuture<'a, OrchestratorResult<()>> {
            Box::pin(async move {
                self.calls.push(FakeCall::Health(private_api));
                if let Some(err) = self.health_error.take() {
                    return Err(err);
                }
                if self.fail_public_health && !private_api {
                    return Err(UpdateFailure::new("public_api_health_failed"));
                }
                if self.fail_health_once {
                    self.fail_health_once = false;
                    return Err(UpdateFailure::new("static_release_health_failed"));
                }
                Ok(())
            })
        }

        fn verify_database_guard(&self, _expected_sha256: &str) -> OrchestratorResult<PathBuf> {
            self.guard_path
                .clone()
                .ok_or_else(|| UpdateFailure::new("unsafe_native_database_guard"))
        }

        fn configure_compose_profile(&mut self, profile: ComposeProfile) {
            self.compose_profile = profile;
        }

        fn unpause_web_if_paused<'a>(&'a mut self) -> BoxFuture<'a, OrchestratorResult<bool>> {
            Box::pin(async move {
                self.unpause_calls += 1;
                if self.web_paused {
                    self.web_paused = false;
                    Ok(true)
                } else {
                    Ok(false)
                }
            })
        }

        fn run_candidate_verifier<'a>(
            &'a mut self,
            tree: &'a Path,
            args: &'a [&'a str],
            stdin_data: Option<&'a [u8]>,
            error_code: &'static str,
        ) -> BoxFuture<'a, OrchestratorResult<Vec<u8>>> {
            Box::pin(async move {
                let verifier = verify_candidate_verifier(tree, self.expected_root_uid())?;
                let prog = verifier.to_string_lossy().into_owned();
                self.calls.push(FakeCall::Verifier(
                    args.iter().map(|s| (*s).to_owned()).collect(),
                ));
                self.command(&prog, args, stdin_data, 25, error_code).await
            })
        }

        #[cfg(not(unix))]
        fn promote_symlink(&mut self, www_dir: &Path, target: &str) -> OrchestratorResult<()> {
            tarball::validate_release_symlink_target(target)?;
            let link = www_dir.join("current");
            if let Ok(meta) = fs::symlink_metadata(&link)
                && !meta.file_type().is_symlink()
            {
                return Err(UpdateFailure::new("static_current_must_be_release_symlink"));
            }
            *self.mem_symlink.borrow_mut() = Some(target.to_owned());
            Ok(())
        }

        #[cfg(not(unix))]
        fn read_current_symlink(&self, _www_dir: &Path) -> OrchestratorResult<Option<String>> {
            Ok(self.mem_symlink.borrow().clone())
        }
    }

    fn make_fake_controller(dir: &Path, cfg: UpdaterConfig) -> UpdateController<FakeDriver> {
        let mut ctrl = UpdateController::new(cfg, FakeDriver::new(dir)).unwrap();
        ctrl.queries_override = Some(test_queries());
        ctrl.override_pending = Some(Vec::new());
        ctrl.override_runtime_change = Some((false, false, Vec::new()));
        ctrl.override_database_bytes = Some(1024 * 1024);
        ctrl.override_collations = Some(Vec::new());
        ctrl.override_backup_result = Some(Ok(dir.join("instance/private/update-backups/fixture")));
        ctrl.override_checkpoint_result = Some(Ok("a".repeat(32)));
        ctrl
    }

    fn make_candidate(commit: &str, prerelease: bool) -> ReleaseCandidate {
        let tag = format!("{CMS_RELEASE_PREFIX}{commit}");
        ReleaseCandidate {
            commit: commit.to_owned(),
            tag_name: tag.clone(),
            prerelease,
            manifest_asset: crate::updater_bin::github::ReleaseAsset {
                browser_download_url: format!(
                    "https://github.com/{REPOSITORY}/releases/download/{tag}/{RELEASE_ASSET_MANIFEST}"
                ),
                size: Some(512),
            },
            archive_asset: crate::updater_bin::github::ReleaseAsset {
                browser_download_url: format!(
                    "https://github.com/{REPOSITORY}/releases/download/{tag}/{RELEASE_ASSET_ARCHIVE}"
                ),
                size: Some(1024),
            },
        }
    }

    #[tokio::test]
    async fn checkpoint_owner_requires_pin_and_rejects_downgrade() {
        let tmp = TempDir::new().unwrap();
        let cfg = setup_instance(tmp.path());
        let mut ctrl = make_fake_controller(tmp.path(), cfg);
        assert_eq!(ctrl.checkpoint_owner(&BTreeMap::new()).await.unwrap(), None);

        ctrl.state.insert(
            "checkpointOwner".to_owned(),
            Value::String("runtime-checkpoint-v3".to_owned()),
        );
        let env_with_pin =
            BTreeMap::from([("PORTAL_RUST_CHECKPOINT_SHA256".to_owned(), "a".repeat(64))]);
        assert_eq!(
            ctrl.checkpoint_owner(&env_with_pin).await.unwrap_err().code,
            "unknown_checkpoint_owner"
        );

        ctrl.state.insert(
            "checkpointOwner".to_owned(),
            Value::String("runtime-checkpoint-v2".to_owned()),
        );
        assert!(ctrl.checkpoint_owner(&BTreeMap::new()).await.is_err());

        ctrl.driver.guard_path = Some(PathBuf::from("/guard"));
        ctrl.driver.command_fn = Some(Box::new(|_prog, args, _| {
            if args == ["--runtime-checkpoint-version"] {
                Ok(b"old".to_vec())
            } else {
                Ok(b"update-backup-v1\n".to_vec())
            }
        }));
        assert_eq!(
            ctrl.checkpoint_owner(&env_with_pin).await.unwrap_err().code,
            "native_checkpoint_program_required"
        );

        ctrl.driver.command_fn = Some(Box::new(|_prog, args, _| {
            if args == ["--runtime-checkpoint-version"] {
                Ok(b"runtime-checkpoint-v2\n".to_vec())
            } else {
                Ok(b"bad".to_vec())
            }
        }));
        assert_eq!(
            ctrl.checkpoint_owner(&env_with_pin).await.unwrap_err().code,
            "native_update_backup_program_required"
        );

        ctrl.driver.command_fn = Some(Box::new(|_prog, args, _| {
            if args == ["--runtime-checkpoint-version"] {
                Ok(b"runtime-checkpoint-v2\n".to_vec())
            } else {
                Ok(b"update-backup-v1\n".to_vec())
            }
        }));
        assert_eq!(
            ctrl.checkpoint_owner(&env_with_pin).await.unwrap(),
            Some("a".repeat(64))
        );
    }

    #[tokio::test]
    async fn native_backup_and_checkpoint_receipts_validate_strictly() {
        let tmp = TempDir::new().unwrap();
        let cfg = setup_instance(tmp.path());
        let mut ctrl = UpdateController::new(cfg, FakeDriver::new(tmp.path())).unwrap();
        ctrl.checkpoint_pin = Some("a".repeat(64));
        ctrl.driver.guard_path = Some(PathBuf::from("/guard"));
        let dir_name = format!("20260810T121212Z-{}-12345678", &OLD[..12]);
        let valid = json!({"directory": dir_name, "commit": OLD, "status": "complete"});
        let valid_bytes = serde_json::to_vec(&valid).unwrap();
        ctrl.driver.command_fn = Some(Box::new(move |_, args, data| {
            assert_eq!(args, ["--update-backup"]);
            let req: Value = serde_json::from_slice(data.unwrap()).unwrap();
            assert_eq!(req["commit"], OLD);
            assert_eq!(req["no_edge"], false);
            Ok(valid_bytes.clone())
        }));
        let out_dir = ctrl.backup(OLD).await.unwrap();
        assert_eq!(
            out_dir,
            ctrl.config
                .private_dir
                .join("update-backups")
                .join(&dir_name)
        );

        for bad in [
            json!({"directory": dir_name, "commit": "c".repeat(40), "status": "complete"}),
            json!({"directory": format!("../{dir_name}"), "commit": OLD, "status": "complete"}),
            json!({"directory": dir_name, "commit": OLD, "status": "partial"}),
        ] {
            let b = serde_json::to_vec(&bad).unwrap();
            ctrl.driver.command_fn = Some(Box::new(move |_, _, _| Ok(b.clone())));
            assert_eq!(
                ctrl.backup(OLD).await.unwrap_err().code,
                "invalid_native_backup_receipt"
            );
        }

        // Checkpoint step validation
        let tok = "a".repeat(32);
        let cp_ok = serde_json::to_vec(&json!({"id": tok, "status": "complete"})).unwrap();
        ctrl.driver.command_fn = Some(Box::new(move |_, _, _| Ok(cp_ok.clone())));
        assert_eq!(
            ctrl.checkpoint_step("capture", "complete", None)
                .await
                .unwrap(),
            tok
        );

        let cp_mismatch =
            serde_json::to_vec(&json!({"id": "b".repeat(32), "status": "released"})).unwrap();
        ctrl.driver.command_fn = Some(Box::new(move |_, _, _| Ok(cp_mismatch.clone())));
        assert_eq!(
            ctrl.checkpoint_step("release", "released", Some(&tok))
                .await
                .unwrap_err()
                .code,
            "invalid_native_checkpoint_receipt"
        );
    }

    #[tokio::test]
    async fn conditional_restore_forbids_public_unblocked_and_requires_health() {
        let tmp = TempDir::new().unwrap();
        let cfg = setup_instance(tmp.path());
        let mut ctrl = UpdateController::new(cfg, FakeDriver::new(tmp.path())).unwrap();
        ctrl.checkpoint_pin = Some("a".repeat(64));
        ctrl.driver.guard_path = Some(PathBuf::from("/guard"));
        let env = BTreeMap::new();
        let cp_id = "b".repeat(32);

        assert_eq!(
            ctrl.restore_checkpoint(&cp_id, true, &env)
                .await
                .unwrap_err()
                .code,
            "automatic_data_restore_forbidden_after_public_unblock"
        );

        let trace = Rc::new(RefCell::new(Vec::new()));
        let trace_c = trace.clone();
        ctrl.driver.compose_fn = Some(Box::new(move |kind, args, _| {
            let label = match kind {
                ComposeKind::Backend => "backend",
                ComposeKind::Web => "web",
            };
            trace_c
                .borrow_mut()
                .push(format!("{label}:{}", args.join(",")));
            Ok(b"{}".to_vec())
        }));
        let cp_c = cp_id.clone();
        let trace_cmd = trace.clone();
        ctrl.driver.command_fn = Some(Box::new(move |_, args, data| {
            if args == ["--runtime-checkpoint"] {
                let req: Value = serde_json::from_slice(data.unwrap()).unwrap();
                let action = req["action"].as_str().unwrap().to_owned();
                trace_cmd.borrow_mut().push(action.clone());
                let status = if action == "restore" {
                    "data_restored_pending_health"
                } else {
                    "restored"
                };
                return Ok(serde_json::to_vec(&json!({"id": cp_c, "status": status})).unwrap());
            }
            Ok(Vec::new())
        }));

        // Unhealthy private health fails before confirm
        ctrl.driver.fail_health_once = true;
        assert_eq!(
            ctrl.restore_checkpoint(&cp_id, false, &env)
                .await
                .unwrap_err()
                .code,
            "old_runtime_private_health_failed"
        );
        assert!(!trace.borrow().contains(&"confirm".to_owned()));

        // Healthy private health completes confirm
        trace.borrow_mut().clear();
        ctrl.restore_checkpoint(&cp_id, false, &env).await.unwrap();
        assert_eq!(trace.borrow().last().map(String::as_str), Some("confirm"));
    }

    #[test]
    fn manifest_validation_and_public_build_checks() {
        let tmp = TempDir::new().unwrap();
        let (_archive, mut manifest, _) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());

        let env = verify_public_build(&cfg, &manifest).unwrap();
        assert_eq!(
            env.get("SUPABASE_PUBLIC_URL").map(String::as_str),
            Some("https://cms.luminovia.org/backend")
        );

        manifest["publicBuild"]["publishableKeySha256"] = json!("f".repeat(64));
        assert_eq!(
            verify_public_build(&cfg, &manifest).unwrap_err().code,
            "release_public_configuration_mismatch"
        );

        let mut bad_major = manifest.clone();
        bad_major["runtime"]["postgresMajor"] = json!(18);
        assert_eq!(
            validate_manifest(&bad_major).unwrap_err().code,
            "postgres_major_requires_manual_migration"
        );

        let mut clam = manifest.clone();
        clam["runtime"]["images"]
            .as_array_mut()
            .unwrap()
            .push(json!({"service": "clamav", "image": format!("clamav/clamav@sha256:{}", "1".repeat(64))}));
        assert_eq!(
            validate_manifest(&clam).unwrap_err().code,
            "retired_runtime_service"
        );

        for bad_path in [
            "site/.env",
            "deploy/hostinger/private/key",
            "/absolute",
            "site/../key",
            "site\\private",
        ] {
            let mut m = manifest.clone();
            m["files"][0]["path"] = json!(bad_path);
            assert_eq!(
                validate_manifest(&m).unwrap_err().code,
                "unsafe_release_path"
            );
        }
    }

    #[test]
    fn compatibility_collations_validates_complete_inventory() {
        let clean = r#"["postgres",true,false,null,"current"]"#;
        let changed = r#"["cms",true,false,"previous",null]"#;
        assert_eq!(
            compatibility_collations(clean).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(
            compatibility_collations(&format!("{clean}\n{changed}")).unwrap(),
            vec!["cms".to_owned()]
        );
        for bad in [
            "",
            changed,
            &format!("{clean}\n{clean}"),
            "[]",
            "{}",
            &clean.replace("true", "1"),
            &format!("{clean}\n{}", changed.replace("cms", "host=elsewhere")),
        ] {
            assert!(
                compatibility_collations(bad).is_err(),
                "expected err for {bad}"
            );
        }
    }

    #[tokio::test]
    async fn collation_approval_and_recheck_enforces_explicit_allowlist() {
        let tmp = TempDir::new().unwrap();
        let cfg = setup_instance(tmp.path());
        let mut ctrl = make_fake_controller(tmp.path(), cfg);
        let runtime = json!({
            "runtime": {
                "collationReindexApproved": true,
                "collationDatabases": ["postgres"],
            }
        });
        for bad in ["postgres://remote", "host=elsewhere", "wrong", "db\n"] {
            ctrl.override_collations = Some(vec![bad.to_owned()]);
            let mut m = runtime.clone();
            if bad != "wrong" {
                m["runtime"]["collationDatabases"] = json!(["postgres", bad]);
            }
            assert_eq!(
                ctrl.collation_guard(&m).await.unwrap_err().code,
                "collation_rebuild_requires_operator_review"
            );
            assert!(ctrl.driver.sql_queries.is_empty());
        }

        // Approved reindex with confirmed clean recheck
        let queries = test_queries();
        let inv_sql = queries.probes.lines().nth(1).unwrap().to_owned();
        let _ = inv_sql;
        ctrl.override_collations = None;
        ctrl.driver.sql_results = VecDeque::from([
            Ok(r#"["postgres",true,false,"old","new"]"#.to_owned()),
            Ok(String::new()),
            Ok(String::new()),
            Ok(r#"["postgres",true,false,"new","new"]"#.to_owned()),
        ]);
        ctrl.collation_guard(&runtime).await.unwrap();
        assert_eq!(ctrl.driver.sql_queries.len(), 4);
        assert_eq!(ctrl.driver.sql_queries[1].1, "postgres");
        assert_eq!(ctrl.driver.sql_queries[1].2, "supabase_admin");
        assert!(
            ctrl.driver.sql_queries[1]
                .0
                .contains("DATABASE \"postgres\"")
        );
        assert!(
            ctrl.driver.sql_queries[2]
                .0
                .contains("REFRESH COLLATION VERSION")
        );

        // Still dirty after reindex -> collation_rebuild_not_confirmed
        ctrl.driver.sql_queries.clear();
        ctrl.driver.sql_results = VecDeque::from([
            Ok(r#"["postgres",true,false,"old","new"]"#.to_owned()),
            Ok(String::new()),
            Ok(String::new()),
            Ok(r#"["postgres",true,false,"old","new"]"#.to_owned()),
        ]);
        assert_eq!(
            ctrl.collation_guard(&runtime).await.unwrap_err().code,
            "collation_rebuild_not_confirmed"
        );
    }

    #[tokio::test]
    async fn candidate_uses_single_poll_for_current_and_failed_and_handles_missing_release() {
        let tmp = TempDir::new().unwrap();
        let cfg = setup_instance(tmp.path());
        let mut ctrl = make_fake_controller(tmp.path(), cfg);

        ctrl.state.insert("currentCommit".to_owned(), json!(COMMIT));
        assert_eq!(
            ctrl.candidate().await.unwrap(),
            json!({"status": "current", "commit": COMMIT})
        );

        ctrl.state.clear();
        ctrl.state.insert("failedCommit".to_owned(), json!(COMMIT));
        assert_eq!(
            ctrl.candidate().await.unwrap(),
            json!({"status": "failed_release_suppressed", "commit": COMMIT})
        );

        ctrl.state.clear();
        assert_eq!(
            ctrl.candidate().await.unwrap(),
            json!({"status": "waiting_for_main_release", "commit": COMMIT})
        );

        ctrl.driver
            .releases
            .insert(COMMIT.to_owned(), Ok(Some(make_candidate(COMMIT, false))));
        assert_eq!(ctrl.candidate().await.unwrap()["status"], "candidate");
    }

    #[cfg(unix)]
    #[test]
    fn installed_release_reports_only_verified_evidence_and_refuses_tampering() {
        let tmp = TempDir::new().unwrap();
        let cfg = setup_instance(tmp.path());

        // Initially uninitialized (no private/updates/updater.lock)
        assert_eq!(
            installed_release(&cfg.root).unwrap_err().code,
            "installation_not_initialized"
        );

        // Initialize valid installation
        config::ensure_private_directory(&cfg.control_dir).unwrap();
        atomic_json(
            &cfg.state_file,
            &json!({
                "currentCommit": OLD,
                "failedCommit": COMMIT,
                "status": "failed",
                "lastBackup": "private fixture path",
            }),
        )
        .unwrap();
        let lock_path = cfg.lock_file.clone();
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&lock_path)
            .unwrap();
        fs::rename(
            cfg.www_dir.join("releases/bootstrap"),
            cfg.www_dir.join("releases").join(OLD),
        )
        .unwrap();
        tarball::atomic_swap_symlink(&cfg.www_dir.join("current"), &format!("releases/{OLD}"))
            .unwrap();

        let state_before = fs::read(&cfg.state_file).unwrap();
        let res = installed_release(&cfg.root).unwrap();
        assert_eq!(
            res,
            json!({
                "status": "installed",
                "version": format!("cms-dev-{OLD}"),
                "commit": OLD,
            })
        );
        assert_eq!(fs::read(&cfg.state_file).unwrap(), state_before);

        // Held exclusive lock -> installation_update_running
        let held = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock_path)
            .unwrap();
        flock(&held, FlockOperation::LockExclusive).unwrap();
        assert_eq!(
            installed_release(&cfg.root).unwrap_err().code,
            "installation_update_running"
        );
        drop(held);

        // Maintenance active -> installation_maintenance_active
        fs::write(cfg.maintenance_flag.clone(), "maint").unwrap();
        assert_eq!(
            installed_release(&cfg.root).unwrap_err().code,
            "installation_maintenance_active"
        );
        fs::remove_file(&cfg.maintenance_flag).unwrap();

        // manualRecoveryRequired -> installation_recovery_required
        atomic_json(
            &cfg.state_file,
            &json!({"currentCommit": OLD, "manualRecoveryRequired": true}),
        )
        .unwrap();
        assert_eq!(
            installed_release(&cfg.root).unwrap_err().code,
            "installation_recovery_required"
        );

        // Uppercase SHA -> installation_state_invalid
        atomic_json(
            &cfg.state_file,
            &json!({"currentCommit": OLD.to_uppercase()}),
        )
        .unwrap();
        assert_eq!(
            installed_release(&cfg.root).unwrap_err().code,
            "installation_state_invalid"
        );

        // Non-private state.json -> installation_evidence_not_private
        atomic_json(&cfg.state_file, &json!({"currentCommit": OLD})).unwrap();
        fs::set_permissions(&cfg.state_file, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            installed_release(&cfg.root).unwrap_err().code,
            "installation_evidence_not_private"
        );
        fs::set_permissions(&cfg.state_file, fs::Permissions::from_mode(0o600)).unwrap();

        // Symlinked state.json -> installation_evidence_unavailable
        let other = cfg.control_dir.join("other.json");
        fs::rename(&cfg.state_file, &other).unwrap();
        std::os::unix::fs::symlink(&other, &cfg.state_file).unwrap();
        assert_eq!(
            installed_release(&cfg.root).unwrap_err().code,
            "installation_evidence_unavailable"
        );
    }

    #[tokio::test]
    async fn activation_inventory_and_forged_ownership_checks() {
        let relay = "scripts/mail-relay.py".to_owned();
        let edge = "supabase/functions/files/index.ts".to_owned();
        let files = vec![relay.clone(), edge.clone()];
        let valid = json!({"delivery": [relay], "edge": [edge], "plan": "activation-v1 full 1 0"});
        let wire = serde_json::to_vec(&valid).unwrap();
        let (mode, ctrl, rec, _) = activation_inventory(&wire, &files).unwrap();
        assert_eq!((mode.as_str(), ctrl, rec), ("full", true, false));

        for bad in [
            serde_json::to_vec(&json!({"delivery": [relay], "edge": [], "plan": "activation-v1 full 1 0"})).unwrap(),
            serde_json::to_vec(&json!({"delivery": [edge], "edge": [edge], "plan": "activation-v1 full 1 0"})).unwrap(),
            serde_json::to_vec(&json!({"delivery": [relay], "edge": [edge, edge], "plan": "activation-v1 full 1 0"})).unwrap(),
            serde_json::to_vec(&json!({"delivery": [relay], "edge": ["../private/key"], "plan": "activation-v1 full 1 0"})).unwrap(),
            serde_json::to_vec(&json!({"delivery": [relay], "edge": [edge], "plan": "activation-v1 full 1 0\n"})).unwrap(),
            serde_json::to_vec(&json!({"delivery": [relay], "edge": [edge], "extra": true, "plan": "activation-v1 full 1 0"})).unwrap(),
            b"activation-v1 full 1 0\n".to_vec(),
        ] {
            assert_eq!(
                activation_inventory(&bad, &files).unwrap_err().code,
                "invalid_native_activation_plan"
            );
        }

        let tmp = TempDir::new().unwrap();
        let cfg = setup_instance(tmp.path());
        let mut ctrl_obj = make_fake_controller(tmp.path(), cfg);
        ctrl_obj.storage_only = true;
        ctrl_obj.no_edge = true;
        let excluded = "scripts/mail-relay.py".to_owned();
        let kept = "supabase/functions/accounts/index.ts".to_owned();
        let mf = json!({
            "files": [
                {"path": kept, "size": 0, "sha256": "0".repeat(64)},
                {"path": excluded, "size": 0, "sha256": "0".repeat(64)},
            ]
        });
        let omitted = BTreeSet::from([excluded]);
        let (facts, _) = compute_release_facts(
            &ctrl_obj.config,
            &ctrl_obj.state,
            &mf,
            &omitted,
            false,
            true,
        )
        .unwrap();
        assert_eq!(facts.files.get(&kept), Some(&false));
        assert!(!facts.files.contains_key("scripts/mail-relay.py"));

        ctrl_obj.override_activation_verifier = Some(
            br#"{"delivery":[],"edge":["supabase/functions/accounts/index.ts"],"plan":"activation-v1 full 0 0"}"#.to_vec(),
        );
        let plan = ctrl_obj
            .activation_plan(tmp.path(), &facts, false, false, false, true)
            .await
            .unwrap();
        assert_eq!(plan.mode, "full");
        assert!(!plan.controller_changed);
        assert!(!plan.recreate_web);
        assert_eq!(plan.runtime_files, vec![kept.clone()]);

        // Duplicate history in state rejected
        ctrl_obj
            .state
            .insert("installedRuntimeFiles".to_owned(), json!([kept, kept]));
        assert_eq!(
            compute_release_facts(
                &ctrl_obj.config,
                &ctrl_obj.state,
                &mf,
                &omitted,
                false,
                true
            )
            .unwrap_err()
            .code,
            "invalid_installed_runtime_inventory"
        );
    }

    #[tokio::test]
    async fn registry_pull_outage_backs_off_then_installs_after_deadline() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, _) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        let mut ctrl = make_fake_controller(tmp.path(), cfg);

        atomic_json(&ctrl.config.state_file, &json!({"bootstrapApproved": true})).unwrap();
        ctrl.driver
            .releases
            .insert(COMMIT.to_owned(), Ok(Some(make_candidate(COMMIT, false))));
        let mf_str = serde_json::to_string(&manifest).unwrap();
        ctrl.driver.download_manifest_fn = Some(Box::new(move |_, dest| {
            fs::write(dest, &mf_str).unwrap();
            Ok(())
        }));
        let arc_src = archive.clone();
        ctrl.driver.download_archive_fn = Some(Box::new(move |_, dest, _, _| {
            fs::copy(&arc_src, dest).unwrap();
            Ok(())
        }));
        ctrl.driver.pull_results = VecDeque::from([
            Err(UpdateFailure::runtime_image_pull(
                "runtime_image_pull_failed",
            )),
            Ok(()),
        ]);

        let first = ctrl.once(None, None, false, None).await.unwrap();
        assert_eq!(first["status"], "waiting_for_network_retry");
        let st = load_state(&ctrl.config.state_file).unwrap();
        assert!(st.get("failedCommit").is_none() || st["failedCommit"].is_null());
        assert_eq!(st["lastTransientFailureCode"], "runtime_image_pull_failed");
        assert_eq!(st["networkRetryAttempts"], 1);
        assert!(!ctrl.config.maintenance_flag.exists());

        // Second poll before deadline returns waiting without calling pull
        let calls_before = ctrl.driver.calls.len();
        let second = ctrl.once(None, None, false, None).await.unwrap();
        assert_eq!(second["status"], "waiting_for_network_retry");
        assert_eq!(ctrl.driver.calls.len(), calls_before);

        // Advance past deadline -> installs
        let mut expired = load_state(&ctrl.config.state_file).unwrap();
        expired.insert(
            "nextNetworkRetryAt".to_owned(),
            json!("2000-01-01T00:00:00Z"),
        );
        save_state(&ctrl.config.state_file, &expired).unwrap();
        let third = ctrl.once(None, None, false, None).await.unwrap();
        assert_eq!(third["status"], "updated");
        let st_final = load_state(&ctrl.config.state_file).unwrap();
        assert_eq!(st_final["currentCommit"], COMMIT);
        assert_eq!(st_final["networkRetryAttempts"], 0);
        assert!(st_final["nextNetworkRetryAt"].is_null());
    }

    #[tokio::test]
    async fn post_mutation_pull_error_never_becomes_network_retry() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, _) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        let mut ctrl = make_fake_controller(tmp.path(), cfg);

        atomic_json(&ctrl.config.state_file, &json!({"bootstrapApproved": true})).unwrap();
        ctrl.driver
            .releases
            .insert(COMMIT.to_owned(), Ok(Some(make_candidate(COMMIT, false))));
        let mf_str = serde_json::to_string(&manifest).unwrap();
        ctrl.driver.download_manifest_fn = Some(Box::new(move |_, dest| {
            fs::write(dest, &mf_str).unwrap();
            Ok(())
        }));
        let arc_src = archive.clone();
        ctrl.driver.download_archive_fn = Some(Box::new(move |_, dest, _, _| {
            fs::copy(&arc_src, dest).unwrap();
            Ok(())
        }));
        ctrl.driver.guard_path = Some(PathBuf::from("/guard"));
        ctrl.checkpoint_pin = Some("a".repeat(64));
        ctrl.driver.health_error = Some(UpdateFailure::runtime_image_pull(
            "runtime_image_pull_failed",
        ));

        let err = ctrl.once(None, None, false, None).await.unwrap_err();
        assert!(!err.is_runtime_image_pull);
        let st = load_state(&ctrl.config.state_file).unwrap();
        assert_eq!(st["failedCommit"], COMMIT);
        assert!(!state_bool(&st, "manualRecoveryRequired"));
    }

    #[tokio::test]
    async fn transient_github_and_download_failures_back_off_then_recover() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, _) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        let mut ctrl = make_fake_controller(tmp.path(), cfg);
        atomic_json(&ctrl.config.state_file, &json!({"bootstrapApproved": true})).unwrap();

        // GitHub outage
        ctrl.driver
            .main_commits
            .push_back(Err(UpdateFailure::new("github_request_failed")));
        let r1 = ctrl.once(None, None, false, None).await.unwrap();
        assert_eq!(r1["status"], "waiting_for_network_retry");
        assert!(ctrl.driver.calls.is_empty());

        // Download failure
        let mut st = load_state(&ctrl.config.state_file).unwrap();
        st.insert(
            "nextNetworkRetryAt".to_owned(),
            json!("2000-01-01T00:00:00Z"),
        );
        save_state(&ctrl.config.state_file, &st).unwrap();
        ctrl.driver
            .releases
            .insert(COMMIT.to_owned(), Ok(Some(make_candidate(COMMIT, false))));
        let r2 = ctrl.once(None, None, false, None).await.unwrap();
        assert_eq!(r2["status"], "waiting_for_network_retry");

        // Recover after deadline
        let mut st2 = load_state(&ctrl.config.state_file).unwrap();
        st2.insert(
            "nextNetworkRetryAt".to_owned(),
            json!("2000-01-01T00:00:00Z"),
        );
        save_state(&ctrl.config.state_file, &st2).unwrap();
        let mf_str = serde_json::to_string(&manifest).unwrap();
        ctrl.driver.download_manifest_fn = Some(Box::new(move |_, dest| {
            fs::write(dest, &mf_str).unwrap();
            Ok(())
        }));
        let arc_src = archive.clone();
        ctrl.driver.download_archive_fn = Some(Box::new(move |_, dest, _, _| {
            fs::copy(&arc_src, dest).unwrap();
            Ok(())
        }));
        let r3 = ctrl.once(None, None, false, None).await.unwrap();
        assert_eq!(r3["status"], "updated");
        let st_final = load_state(&ctrl.config.state_file).unwrap();
        assert_eq!(st_final["currentCommit"], COMMIT);
        assert_eq!(st_final["networkRetryAttempts"], 0);
    }

    #[tokio::test]
    async fn site_and_controller_only_update_skips_container_and_backup_mutation() {
        let tmp = TempDir::new().unwrap();
        let extra = BTreeMap::from([(
            config::CONTROLLER.to_owned(),
            b"\x7fELF reviewed new native updater\n".to_vec(),
        )]);
        let (archive, manifest, files) = fixture(tmp.path(), Some(extra));
        let cfg = setup_instance(tmp.path());
        install_runtime_files(&cfg, &files);
        let installed_controller = cfg.source_dir.join(config::CONTROLLER);
        fs::write(&installed_controller, b"\x7fELF previous updater\n").unwrap();
        #[cfg(unix)]
        fs::set_permissions(&installed_controller, fs::Permissions::from_mode(0o700)).unwrap();
        let orig_env = fs::read(&cfg.selfhost_env_file).unwrap();

        let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());
        ctrl.state.insert("currentCommit".to_owned(), json!(OLD));
        ctrl.state
            .insert("lastBackup".to_owned(), json!("previous-private-backup"));

        let res = ctrl.apply(&archive, &manifest, None).await.unwrap();
        assert_eq!(res["mode"], "site_controller");
        assert_eq!(
            fs::read(&installed_controller).unwrap(),
            files[config::CONTROLLER]
        );
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(&installed_controller)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
        assert_eq!(fs::read(&cfg.selfhost_env_file).unwrap(), orig_env);
        assert!(
            ctrl.driver
                .calls
                .iter()
                .all(|c| !matches!(c, FakeCall::Compose(_, _)))
        );
        assert!(!cfg.maintenance_flag.exists());
        let st = load_state(&cfg.state_file).unwrap();
        assert_eq!(st["lastUpdateMode"], "site_controller");
        assert_eq!(st["backupCreatedForCurrentUpdate"], false);
        assert_eq!(st["lastBackup"], "previous-private-backup");
    }

    #[tokio::test]
    async fn site_only_health_failure_rolls_back_without_touching_controller() {
        let tmp = TempDir::new().unwrap();
        let extra = BTreeMap::from([(
            config::CONTROLLER.to_owned(),
            b"\x7fELF new native controller\n".to_vec(),
        )]);
        let (archive, manifest, files) = fixture(tmp.path(), Some(extra));
        let cfg = setup_instance(tmp.path());
        install_runtime_files(&cfg, &files);
        let prev_ctrl = b"\x7fELF keep previous controller\n";
        let installed_controller = cfg.source_dir.join(config::CONTROLLER);
        fs::write(&installed_controller, prev_ctrl).unwrap();

        let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());
        ctrl.driver.fail_health_once = true;

        let err = ctrl.apply(&archive, &manifest, None).await.unwrap_err();
        assert_eq!(err.code, "static_release_health_failed");
        assert_eq!(
            ctrl.driver
                .read_current_symlink(&cfg.www_dir)
                .unwrap()
                .as_deref(),
            Some("releases/bootstrap")
        );
        assert_eq!(fs::read(&installed_controller).unwrap(), prev_ctrl);
        assert!(!cfg.maintenance_flag.exists());
        let st = load_state(&cfg.state_file).unwrap();
        assert_eq!(st["lastAttemptMode"], "site_controller");
        assert_eq!(st["manualRecoveryRequired"], false);
    }

    #[tokio::test]
    async fn missing_upload_directory_blocks_full_update_without_recreating_it() {
        let tmp = TempDir::new().unwrap();
        let cfg = setup_instance(tmp.path());
        let storage = cfg.root.join("data/storage");
        fs::remove_dir(&storage).unwrap();
        let mut ctrl = make_fake_controller(tmp.path(), cfg);
        let err = ctrl.preflight_space(tmp.path()).await.unwrap_err();
        assert_eq!(err.code, "storage_directory_unavailable");
        assert!(!storage.exists());
    }

    #[test]
    fn manifest_detects_missing_shared_and_damaged_release_files_before_switch() {
        let tmp = TempDir::new().unwrap();
        let (_, manifest, files) = fixture(
            tmp.path(),
            Some(BTreeMap::from([
                ("site/assets/nested/chunk.js".into(), b"nested".to_vec()),
                ("site/workbox-123.js".into(), b"worker".to_vec()),
            ])),
        );
        let expected = expected_files_from_manifest(&manifest).unwrap();
        let cfg = setup_instance(tmp.path());
        let ctrl = make_fake_controller(tmp.path(), cfg.clone());
        let stage = tmp.path().join("stage");
        for (name, data) in files {
            if name.starts_with("site/") {
                let path = stage.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, data).unwrap();
            }
        }
        let old = cfg.www_dir.join("assets/old.js");
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, b"old client").unwrap();
        let release = ctrl.prepare_site(&stage, COMMIT, &expected).unwrap();
        let check = || verify_site_before_promotion(&cfg.www_dir, &release, &expected);
        check().unwrap();
        assert_eq!(
            fs::read(cfg.www_dir.join("workbox-123.js")).unwrap(),
            b"worker"
        );
        fs::remove_file(cfg.www_dir.join("assets/nested/chunk.js")).unwrap();
        assert_eq!(check().unwrap_err().code, "immutable_asset_collision");
        ctrl.prepare_site(&stage, COMMIT, &expected).unwrap();
        check().unwrap();
        fs::write(release.join("assets/nested/chunk.js"), b"broken").unwrap();
        assert_eq!(check().unwrap_err().code, "release_file_mismatch");
        assert_eq!(fs::read(old).unwrap(), b"old client");
        assert_eq!(
            ctrl.driver
                .read_current_symlink(&cfg.www_dir)
                .unwrap()
                .as_deref(),
            Some("releases/bootstrap")
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shared_asset_directory_cannot_redirect_into_private_storage() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, files) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        install_runtime_files(&cfg, &files);
        let private = tmp.path().join("uploads");
        fs::create_dir(&private).unwrap();
        std::os::unix::fs::symlink(&private, cfg.www_dir.join("assets")).unwrap();
        let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());
        let err = ctrl.apply(&archive, &manifest, None).await.unwrap_err();
        assert_eq!(err.code, "immutable_asset_collision");
        assert!(fs::read_dir(private).unwrap().next().is_none());
        assert_eq!(
            fs::read_link(cfg.www_dir.join("current")).unwrap(),
            Path::new("releases/bootstrap")
        );
    }

    #[tokio::test]
    async fn corrupt_shared_asset_blocks_promotion() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, files) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        install_runtime_files(&cfg, &files);
        let shared = cfg.www_dir.join("assets/app-abc123.js");
        fs::create_dir_all(shared.parent().unwrap()).unwrap();
        fs::write(&shared, b"older incompatible bytes").unwrap();

        let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());
        let err = ctrl.apply(&archive, &manifest, None).await.unwrap_err();
        assert_eq!(err.code, "immutable_asset_collision");
        assert_eq!(fs::read(&shared).unwrap(), b"older incompatible bytes");
        assert_eq!(
            ctrl.driver
                .read_current_symlink(&cfg.www_dir)
                .unwrap()
                .as_deref(),
            Some("releases/bootstrap")
        );
    }

    #[tokio::test]
    async fn changed_missing_removed_runtime_and_pending_sql_require_full_update() {
        for reason in ["changed", "missing", "removed", "pending"] {
            let tmp = TempDir::new().unwrap();
            let (archive, manifest, files) = fixture(tmp.path(), None);
            let cfg = setup_instance(tmp.path());
            install_runtime_files(&cfg, &files);
            let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());
            match reason {
                "changed" => {
                    fs::write(
                        cfg.source_dir.join("deploy/hostinger/Caddyfile"),
                        b"old Caddy configuration",
                    )
                    .unwrap();
                }
                "missing" => {
                    fs::remove_file(cfg.source_dir.join("deploy/hostinger/selfhost/compose.yml"))
                        .unwrap();
                }
                "removed" => {
                    ctrl.state.insert(
                        "installedRuntimeFiles".to_owned(),
                        json!(["supabase/functions/legacy/index.ts"]),
                    );
                }
                _ => {
                    let item = &manifest["migrations"][0];
                    let path = item["path"].as_str().unwrap();
                    ctrl.override_pending = Some(vec![PendingMigration {
                        version: item["version"].as_str().unwrap().to_owned(),
                        name: "add_example".to_owned(),
                        source: String::from_utf8(files[path].clone()).unwrap(),
                    }]);
                }
            }
            let res = ctrl.apply(&archive, &manifest, None).await.unwrap();
            assert_eq!(res["mode"], "full", "reason={reason}");
            assert!(ctrl.driver.calls.iter().any(|c| {
                matches!(c, FakeCall::Compose(k, args) if k == "backend" && args.first().map(String::as_str) == Some("stop"))
            }));
            if reason == "changed" {
                assert!(ctrl.driver.calls.iter().any(|c| {
                    matches!(c, FakeCall::Compose(k, args) if k == "web" && args.contains(&"--force-recreate".to_owned()))
                }));
            }
        }
    }

    #[tokio::test]
    async fn bootstrap_approval_and_main_advanced_and_maintenance_guards() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, _) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());

        // Not initialized without bootstrapApproved
        assert_eq!(
            ctrl.once(None, None, false, None).await.unwrap()["status"],
            "not_initialized"
        );

        // Maintenance marker blocks automatic install
        fs::write(&cfg.maintenance_flag, "operator maintenance").unwrap();
        assert_eq!(
            ctrl.once(None, None, false, None).await.unwrap()["status"],
            "maintenance_already_active"
        );
        fs::remove_file(&cfg.maintenance_flag).unwrap();

        // Main advances during download -> state untouched
        atomic_json(&cfg.state_file, &json!({"bootstrapApproved": true})).unwrap();
        ctrl.driver
            .releases
            .insert(COMMIT.to_owned(), Ok(Some(make_candidate(COMMIT, false))));
        let mf_str = serde_json::to_string(&manifest).unwrap();
        ctrl.driver.download_manifest_fn = Some(Box::new(move |_, dest| {
            fs::write(dest, &mf_str).unwrap();
            Ok(())
        }));
        let arc_src = archive.clone();
        ctrl.driver.download_archive_fn = Some(Box::new(move |_, dest, _, _| {
            fs::copy(&arc_src, dest).unwrap();
            Ok(())
        }));
        ctrl.driver.main_commits = VecDeque::from([Ok(COMMIT.to_owned()), Ok(OLD.to_owned())]);
        let before_bytes = fs::read(&cfg.state_file).unwrap();
        let adv = ctrl.once(None, None, false, None).await.unwrap();
        assert_eq!(
            adv,
            json!({"status": "main_advanced_during_download", "commit": OLD})
        );
        assert_eq!(fs::read(&cfg.state_file).unwrap(), before_bytes);

        // Normal bootstrap succeeds and clears bootstrapApproved
        ctrl.driver.main_commits.clear();
        let ok = ctrl.once(None, None, false, None).await.unwrap();
        assert_eq!(ok["status"], "updated");
        let st = load_state(&cfg.state_file).unwrap();
        assert_eq!(st["bootstrapApproved"], false);
        assert_eq!(st["currentCommit"], COMMIT);
    }

    #[tokio::test]
    async fn runtime_failure_restores_checkpoint_and_records_recovery_map() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, _) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        let old_caddy = cfg.source_dir.join("deploy/hostinger/Caddyfile");
        fs::create_dir_all(old_caddy.parent().unwrap()).unwrap();
        fs::write(&old_caddy, b"old recoverable configuration").unwrap();

        let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());
        let backup_dir = cfg.private_dir.join("update-backups/fixture");
        ctrl.override_backup_result = Some(Ok(backup_dir.clone()));
        ctrl.override_runtime_change = Some((true, true, vec!["db".to_owned()]));
        ctrl.driver.fail_health_once = true;

        assert!(ctrl.apply(&archive, &manifest, None).await.is_err());
        assert!(!cfg.maintenance_flag.exists());
        let st = load_state(&cfg.state_file).unwrap();
        assert_eq!(st["manualRecoveryRequired"], false);
        assert_eq!(st["automaticRollbackCompleted"], true);
        assert_eq!(
            fs::read(backup_dir.join("runtime-before/deploy/hostinger/Caddyfile")).unwrap(),
            b"old recoverable configuration"
        );
        let rec: Value = serde_json::from_slice(
            &fs::read(backup_dir.join("runtime-original-map.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(rec["files"]["deploy/hostinger/Caddyfile"], true);
        assert_eq!(rec["files"]["deploy/hostinger/compose.yml"], false);
        assert_eq!(
            fs::read(&old_caddy).unwrap(),
            b"old recoverable configuration"
        );
    }

    #[tokio::test]
    async fn no_database_rollback_after_public_unblock() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, _) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());
        ctrl.override_runtime_change = Some((true, true, vec!["db".to_owned()]));
        ctrl.driver.fail_public_health = true;

        let err = ctrl.apply(&archive, &manifest, None).await.unwrap_err();
        assert_eq!(err.code, "public_api_health_failed");
        assert!(cfg.maintenance_flag.exists());
        let st = load_state(&cfg.state_file).unwrap();
        assert_eq!(st["manualRecoveryRequired"], true);
        assert_eq!(st["forwardRetryAvailable"], true);
        assert_eq!(st["automaticRollbackCompleted"], false);
    }

    #[tokio::test]
    async fn forward_retry_requires_exact_failed_commit_prerelease_and_no_pending_migrations() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, files) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        install_runtime_files(&cfg, &files);
        let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());

        let mf_path = tmp.path().join("manifest.json");
        let mut alt = manifest.clone();
        alt["commit"] = json!("c".repeat(40));
        fs::write(&mf_path, serde_json::to_vec(&alt).unwrap()).unwrap();

        atomic_json(
            &cfg.state_file,
            &json!({
                "currentCommit": OLD,
                "failedCommit": COMMIT,
                "manualRecoveryRequired": true,
                "forwardRetryAvailable": true,
            }),
        )
        .unwrap();
        fs::write(&cfg.maintenance_flag, "Operator recovery required.\n").unwrap();

        // Without local package -> operator_recovery_required
        assert_eq!(
            ctrl.once(None, None, true, None).await.unwrap()["status"],
            "operator_recovery_required"
        );

        // Wrong commit -> reviewed_retry_requires_exact_failed_commit
        assert_eq!(
            ctrl.once(Some(&archive), Some(&mf_path), true, None)
                .await
                .unwrap_err()
                .code,
            "reviewed_retry_requires_exact_failed_commit"
        );

        // Missing prerelease release -> forward_recovery_requires_published_failed_release
        fs::write(&mf_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(
            ctrl.once(Some(&archive), Some(&mf_path), true, None)
                .await
                .unwrap_err()
                .code,
            "forward_recovery_requires_published_failed_release"
        );

        // Pending migrations during recovery -> forward_recovery_requires_applied_migrations
        ctrl.driver
            .releases
            .insert(COMMIT.to_owned(), Ok(Some(make_candidate(COMMIT, true))));
        let mf_str = serde_json::to_string(&manifest).unwrap();
        ctrl.driver.download_manifest_fn = Some(Box::new(move |_, dest| {
            fs::write(dest, &mf_str).unwrap();
            Ok(())
        }));
        ctrl.override_pending = Some(vec![PendingMigration {
            version: "20261116120000".to_owned(),
            name: "add_example".to_owned(),
            source: "x".to_owned(),
        }]);
        assert_eq!(
            ctrl.once(Some(&archive), Some(&mf_path), true, None)
                .await
                .unwrap_err()
                .code,
            "forward_recovery_requires_applied_migrations"
        );

        // Clean recovery succeeds and clears maintenance + manualRecoveryRequired
        ctrl.override_pending = Some(Vec::new());
        let res = ctrl
            .once(Some(&archive), Some(&mf_path), true, None)
            .await
            .unwrap();
        assert_eq!(
            res,
            json!({"status": "updated", "commit": COMMIT, "mode": "full"})
        );
        assert!(!cfg.maintenance_flag.exists());
        assert_eq!(ctrl.state["manualRecoveryRequired"], false);
    }

    #[tokio::test]
    async fn checkpoint_resume_failure_reconciles_services_before_unblocking() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, files) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        install_runtime_files(&cfg, &files);
        fs::write(
            cfg.source_dir.join("deploy/hostinger/selfhost/compose.yml"),
            b"older backend config",
        )
        .unwrap();

        let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());
        ctrl.override_checkpoint_result = Some(Err(UpdateFailure::new(
            "recovery_original_services_resume_failed",
        )));

        let err = ctrl.apply(&archive, &manifest, None).await.unwrap_err();
        assert_eq!(err.code, "recovery_original_services_resume_failed");
        assert!(!cfg.maintenance_flag.exists());
        let st = load_state(&cfg.state_file).unwrap();
        assert_eq!(st["manualRecoveryRequired"], false);
        assert!(ctrl.driver.calls.contains(&FakeCall::Health(true)));
    }

    #[tokio::test]
    async fn reboot_flock_and_apt_guards_block_before_mutation() {
        let tmp = TempDir::new().unwrap();
        let cfg = setup_instance(tmp.path());

        let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());
        ctrl.driver.reboot = true;
        assert_eq!(
            ctrl.once(None, None, false, None).await.unwrap()["status"],
            "operating_system_reboot_pending"
        );
        assert_eq!(
            ctrl.once(None, None, true, None).await.unwrap()["status"],
            "operating_system_reboot_pending"
        );
        assert!(ctrl.driver.calls.is_empty());

        ctrl.driver.reboot = false;
        ctrl.driver.busy = true;
        assert_eq!(
            ctrl.once(None, None, false, None).await.unwrap()["status"],
            "operating_system_security_update_running"
        );

        ctrl.driver.busy = false;
        config::ensure_private_directory(&cfg.control_dir).unwrap();
        let held = acquire_updater_lock(&cfg.lock_file).unwrap().unwrap();
        assert_eq!(
            ctrl.once(None, None, false, None).await.unwrap()["status"],
            "another_update_running"
        );
        drop(held);
    }

    #[tokio::test]
    async fn partial_writer_stop_failure_restarts_existing_runtime() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, _) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());
        ctrl.override_runtime_change = Some((true, true, vec!["db".to_owned()]));
        ctrl.driver.compose_fn = Some(Box::new(|_, args, _| {
            if args.first().copied() == Some("stop") {
                return Err(UpdateFailure::new("partial_writer_stop_failed"));
            }
            if args == ["config", "--format", "json"] {
                return Ok(br#"{"services":{"db":{}}}"#.to_vec());
            }
            Ok(b"{}".to_vec())
        }));

        let err = ctrl.apply(&archive, &manifest, None).await.unwrap_err();
        assert_eq!(err.code, "partial_writer_stop_failed");
        assert!(!cfg.maintenance_flag.exists());
        let st = load_state(&cfg.state_file).unwrap();
        assert_eq!(st["manualRecoveryRequired"], false);
        assert!(ctrl.driver.calls.iter().any(|c| {
            matches!(c, FakeCall::Compose(k, args) if k == "backend" && args.first().map(String::as_str) == Some("up") && args.contains(&"auth".to_owned()))
        }));
    }

    #[tokio::test]
    async fn cli_dispatch_validates_modes_and_delegates_package_release() {
        assert_eq!(run(&[OsString::from("--help")]).await, ExitCode::SUCCESS);
        assert_eq!(
            run(&[OsString::from("--installed"), OsString::from("--once")]).await,
            ExitCode::from(2)
        );
        assert_eq!(
            run(&[OsString::from("--package-release")]).await,
            ExitCode::FAILURE
        );
        assert!(
            parse_cli(&[
                OsString::from("--plan-migrations"),
                OsString::from("--package"),
                OsString::from("a.tar.gz"),
                OsString::from("--manifest"),
                OsString::from("a.json"),
                OsString::from("--history-file"),
                OsString::from("h.json"),
            ])
            .is_err()
        );
        assert!(
            parse_cli(&[
                OsString::from("--once"),
                OsString::from("--plan-ttl-seconds"),
                OsString::from("600"),
            ])
            .is_err()
        );
    }

    fn schema5_env_text() -> String {
        let mut lines = vec![
            "SUPABASE_PUBLIC_URL='https://cms.luminovia.org/backend'".to_owned(),
            format!("SUPABASE_PUBLISHABLE_KEY='{KEY}'"),
            "PORTAL_APP_ORIGIN='https://cms.luminovia.org'".to_owned(),
            "PORTAL_RUST_STORAGE_ONLY=1".to_owned(),
            "PORTAL_RUST_NATIVE_ONLY=1".to_owned(),
            "PORTAL_RUST_NOTICE_DELIVERY=1".to_owned(),
            "PORTAL_RUST_WEBHOOK_DELIVERY=1".to_owned(),
            "PORTAL_RUST_PUSH_DELIVERY=1".to_owned(),
            "PORTAL_RUST_MAIL_WORKER=1".to_owned(),
            "PORTAL_RUST_WEBHOOK_WORKER=1".to_owned(),
        ];
        for flag in gateway::NATIVE_ONLY_INGRESS_FLAGS {
            lines.push(format!("{flag}=1"));
        }
        lines.join("\n") + "\n"
    }

    fn schema5_fixture(
        dir: &Path,
        extra: Option<BTreeMap<String, Vec<u8>>>,
    ) -> (PathBuf, Value, BTreeMap<String, Vec<u8>>) {
        let verifier_bytes = b"\x7fELF_SCHEMA5_VERIFIER\n".to_vec();
        let updater_bytes = b"\x7fELF_SCHEMA5_UPDATER\n".to_vec();
        let api_bytes = b"\x7fELF_SCHEMA5_API\n".to_vec();
        let compose_native = b"services:\n  api-gw: {}\n".to_vec();
        let mail_admin = b"services:\n  auth: {}\n".to_vec();
        let manifest_dir = crate::backend_root();
        let real_license = fs::read_to_string(manifest_dir.join("src/assets/LICENSE-DejaVu.txt"))
            .unwrap()
            .replace("\r\n", "\n")
            .into_bytes();
        let web_img = format!("caddy:2-alpine@sha256:{}", "b".repeat(64));
        let db_img = format!("supabase/postgres:17.12.0@sha256:{}", "c".repeat(64));

        let mut files = BTreeMap::from([
            (
                "site/index.html".to_owned(),
                b"<html>schema 5 CMS release</html>".to_vec(),
            ),
            (
                "site/assets/app-abc123.js".to_owned(),
                b"console.log('immutable public code')".to_vec(),
            ),
            (
                "deploy/hostinger/compose.yml".to_owned(),
                format!("services:\n  web:\n    image: {web_img}\n").into_bytes(),
            ),
            (
                "deploy/hostinger/Caddyfile".to_owned(),
                b"{$PORTAL_DOMAIN} { respond 200 }\n".to_vec(),
            ),
            (
                "deploy/hostinger/selfhost/compose.yml".to_owned(),
                format!("services:\n  db:\n    image: {db_img}\n").into_bytes(),
            ),
            (
                "deploy/hostinger/selfhost/compose.native.yml".to_owned(),
                compose_native,
            ),
            (
                "deploy/hostinger/finance/native-mail-admin.yml".to_owned(),
                mail_admin,
            ),
            (
                "deploy/hostinger/selfhost/caddy/Caddyfile".to_owned(),
                b":8000 { respond 404 }\n".to_vec(),
            ),
            (
                format!("{}LICENSE-DejaVu.txt", gateway::PDF_NOTICES_PREFIX),
                real_license,
            ),
            (
                format!("{}README.md", gateway::PDF_NOTICES_PREFIX),
                b"DejaVu font notice\n".to_vec(),
            ),
            (VERIFIER_REL_PATH.to_owned(), verifier_bytes.clone()),
            (config::CONTROLLER.to_owned(), updater_bytes.clone()),
            (
                "deploy/hostinger/rust/luminovia-api".to_owned(),
                api_bytes.clone(),
            ),
        ]);
        if let Some(ext) = extra {
            files.extend(ext);
        }
        let build_json = serde_json::to_vec(&json!({
            "schemaVersion": 5,
            "composeOwner": "native-compose-v1",
            "relayOwner": "native-relay-v1",
            "functionOwner": "native-functions-v1",
            "deliveryOwner": "native-delivery-v1",
            "retirementPlan": "native-delivery-v1",
            "ingress": "native-ingress-v1",
            "storageBaseline": "storage-d9d0bed6-v1",
            "scheduleOwner": "native-schedules-v2",
            "binaries": [
                {
                    "path": "deploy/hostinger/rust/luminovia-api",
                    "size": api_bytes.len() as u64,
                    "sha256": sha_hex(&api_bytes),
                },
                {
                    "path": VERIFIER_REL_PATH,
                    "size": verifier_bytes.len() as u64,
                    "sha256": sha_hex(&verifier_bytes),
                },
                {
                    "path": config::CONTROLLER,
                    "size": updater_bytes.len() as u64,
                    "sha256": sha_hex(&updater_bytes),
                },
            ],
        }))
        .unwrap();
        files.insert("deploy/hostinger/rust/build.json".to_owned(), build_json);

        let archive = dir.join("schema5-release.tar.gz");
        let tgz = build_targz(&files);
        fs::write(&archive, &tgz).unwrap();
        let archive_sha = sha_hex(&tgz);
        let manifest_files: Vec<Value> = files
            .iter()
            .map(|(p, data)| {
                json!({
                    "path": p,
                    "size": data.len() as u64,
                    "sha256": sha_hex(data),
                })
            })
            .collect();
        let manifest = json!({
            "schemaVersion": 1,
            "repository": REPOSITORY,
            "branch": BRANCH,
            "commit": COMMIT,
            "archiveSha256": archive_sha,
            "files": manifest_files,
            "migrations": [],
            "installedMigrationPrefix": {
                "count": KVM_PREFIX_COUNT,
                "through": KVM_PREFIX_THROUGH,
                "sha256": KVM_PREFIX_SHA256,
            },
            "runtime": {
                "postgresMajor": 17,
                "reviewed": true,
                "images": [{
                    "service": "db",
                    "image": format!("supabase/postgres:17.12.0@sha256:{}", "c".repeat(64)),
                }],
            },
            "publicBuild": {
                "apiUrl": "https://cms.luminovia.org/backend",
                "publishableKeySha256": sha_hex(KEY.as_bytes()),
            },
        });
        (archive, manifest, files)
    }

    fn schema5_verifier_responder(
        files: &BTreeMap<String, Vec<u8>>,
        activation_capture: Option<Rc<RefCell<Option<Value>>>>,
    ) -> CommandFn {
        let compose_native = files["deploy/hostinger/selfhost/compose.native.yml"].clone();
        let mail_admin = files["deploy/hostinger/finance/native-mail-admin.yml"].clone();
        Box::new(move |_prog, args, stdin_data| match args.first().copied() {
            Some("--verify-storage-routes") => Ok(b"native-ingress-v1\n".to_vec()),
            Some("--verify-native-compose") => Ok(format!(
                "native-compose-v1 {} {}\n",
                sha_hex(&compose_native),
                sha_hex(&mail_admin)
            )
            .into_bytes()),
            Some("--emit-storage-history") => Ok(test_probe_queries::history(785).into_bytes()),
            Some("--verify-storage-history") => Ok(b"storage-d9d0bed6-v1\n".to_vec()),
            Some("--edge-retirement") => {
                let flags: Vec<String> = serde_json::from_slice(stdin_data.unwrap()).unwrap();
                let mut map = BTreeMap::new();
                for flag in flags {
                    let mut vals: Vec<String> = match flag.as_str() {
                        "delivery" => gateway::LEGACY_DELIVERY_FILES
                            .iter()
                            .map(|s| (*s).to_owned())
                            .collect(),
                        "relay" => gateway::LEGACY_RELAY_INPUTS
                            .iter()
                            .map(|s| (*s).to_owned())
                            .collect(),
                        other => luminovia_domain::edge_inputs::GROUPS
                            .iter()
                            .find(|(g, _)| *g == other)
                            .map(|(_, paths)| paths.iter().map(|s| (*s).to_owned()).collect())
                            .unwrap_or_default(),
                    };
                    vals.sort();
                    map.insert(flag, vals);
                }
                Ok(serde_json::to_vec(&map).unwrap())
            }
            Some("--plan-runtime-images") => Ok(b"runtime-images-v1 0 0 \n".to_vec()),
            Some("--plan-activation-v2") => {
                let facts: Value = serde_json::from_slice(stdin_data.unwrap()).unwrap();
                if let Some(ref slot) = activation_capture {
                    *slot.borrow_mut() = Some(facts.clone());
                }
                let file_entries = facts["files"].as_array().unwrap();
                let mut controller_changed = false;
                let mut runtime_changed = false;
                let mut recreate_web = false;
                let mut incoming = BTreeSet::new();
                for pair in file_entries {
                    let p = pair[0].as_str().unwrap();
                    let ok = pair[1].as_bool().unwrap();
                    if p == config::CONTROLLER {
                        controller_changed = !ok;
                    } else {
                        incoming.insert(p.to_owned());
                        if !ok {
                            runtime_changed = true;
                            if p == "deploy/hostinger/Caddyfile" {
                                recreate_web = true;
                            }
                        }
                    }
                }
                let previous: BTreeSet<String> = facts["previous"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().to_owned())
                    .collect();
                let removed = !previous.is_subset(&incoming);
                if previous.contains("deploy/hostinger/Caddyfile")
                    && !incoming.contains("deploy/hostinger/Caddyfile")
                {
                    recreate_web = true;
                }
                let deferred_hit = facts["deferred"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p[1].as_bool() == Some(true));
                let full = facts["recovering"].as_bool().unwrap()
                    || facts["images_changed"].as_bool().unwrap()
                    || !facts["site_installed"].as_bool().unwrap()
                    || runtime_changed
                    || removed
                    || deferred_hit;
                let mode = if full { "full" } else { "site_controller" };
                let runtime_vec: Vec<String> = incoming.into_iter().collect();
                let inv = owned_runtime_paths(&runtime_vec);
                Ok(serde_json::to_vec(&json!({
                    "delivery": inv.delivery,
                    "edge": inv.edge,
                    "plan": format!(
                        "activation-v1 {mode} {} {}",
                        u8::from(controller_changed),
                        u8::from(recreate_web)
                    ),
                }))
                .unwrap())
            }
            Some("--emit-database-probes") => Ok(test_probe_queries::probes().into_bytes()),
            Some("--check-database-collations") => Ok(b"[]".to_vec()),
            Some("--postgres-preflight-plan") => Ok(b"postgres-preflight-v1\n".to_vec()),
            _ => Ok(Vec::new()),
        })
    }

    #[test]
    fn host_switches_and_controller_derive_storage_only_and_no_edge_from_config() {
        let tmp = TempDir::new().unwrap();
        let cfg = setup_instance(tmp.path());

        let ctrl_default = UpdateController::new(cfg.clone(), FakeDriver::new(tmp.path())).unwrap();
        assert!(!ctrl_default.storage_only);
        assert!(!ctrl_default.no_edge);
        assert!(!ctrl_default.driver.compose_profile.no_edge);

        fs::write(&cfg.selfhost_env_file, schema5_env_text()).unwrap();
        let ctrl_s5 = UpdateController::new(cfg.clone(), FakeDriver::new(tmp.path())).unwrap();
        assert!(ctrl_s5.storage_only);
        assert!(ctrl_s5.no_edge);
        assert!(ctrl_s5.host_switches.all_edge_handlers_native);
        assert!(ctrl_s5.driver.compose_profile.no_edge);
        assert!(ctrl_s5.driver.compose_profile.all_edge_handlers_native);

        // Concise Schema 5 host env (only PORTAL_RUST_STORAGE_ONLY=1 & PORTAL_RUST_NO_EDGE=1)
        fs::write(
            &cfg.selfhost_env_file,
            format!(
                "SUPABASE_PUBLIC_URL='https://cms.luminovia.org/backend'\n\
                 SUPABASE_PUBLISHABLE_KEY='{KEY}'\n\
                 PORTAL_APP_ORIGIN='https://cms.luminovia.org'\n\
                 PORTAL_RUST_STORAGE_ONLY=1\n\
                 PORTAL_RUST_NO_EDGE=1\n"
            ),
        )
        .unwrap();
        fs::write(
            cfg.private_dir.join("web.env"),
            "PORTAL_RUST_STORAGE_ONLY=1\nPORTAL_RUST_NO_EDGE=1\n",
        )
        .unwrap();
        let ctrl_concise = UpdateController::new(cfg.clone(), FakeDriver::new(tmp.path())).unwrap();
        assert!(ctrl_concise.storage_only);
        assert!(ctrl_concise.no_edge);
        assert!(ctrl_concise.host_switches.all_edge_handlers_native);

        // Mismatched web.env must fail closed.
        fs::write(
            cfg.private_dir.join("web.env"),
            "PORTAL_RUST_STORAGE_ONLY=1\nPORTAL_RUST_NO_EDGE=0\n",
        )
        .unwrap();
        assert_eq!(
            UpdateController::new(cfg.clone(), FakeDriver::new(tmp.path()))
                .err()
                .map(|e| e.code),
            Some("native_only_configuration_mismatch")
        );
        fs::remove_file(cfg.private_dir.join("web.env")).unwrap();

        // NO_EDGE without STORAGE_ONLY must fail closed.
        fs::write(
            &cfg.selfhost_env_file,
            "PORTAL_RUST_STORAGE_ONLY=0\nPORTAL_RUST_NO_EDGE=1\n",
        )
        .unwrap();
        assert_eq!(
            HostSwitches::from_config(&cfg).unwrap_err().code,
            "native_only_configuration_mismatch"
        );

        // Explicit 0 on an ingress flag disables all_edge_handlers_native.
        fs::write(
            &cfg.selfhost_env_file,
            "PORTAL_RUST_STORAGE_ONLY=1\nPORTAL_RUST_NO_EDGE=1\nPORTAL_RUST_INVITE_INGRESS=0\n",
        )
        .unwrap();
        let partial = HostSwitches::from_config(&cfg).unwrap();
        assert!(partial.storage_only && partial.no_edge);
        assert!(!partial.all_edge_handlers_native);
    }

    #[tokio::test]
    async fn native_upload_failure_stops_before_staging_or_maintenance() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, _) = schema5_fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        fs::write(&cfg.selfhost_env_file, schema5_env_text()).unwrap();
        fs::write(cfg.private_dir.join("web.env"), schema5_env_text()).unwrap();
        let mut driver = FakeDriver::new(tmp.path());
        driver.fail_upload_preflight = true;
        let mut ctrl = UpdateController::new(cfg.clone(), driver).unwrap();
        let error = ctrl.apply(&archive, &manifest, None).await.unwrap_err();
        assert_eq!(error.code, "upload_scanner_unavailable");
        assert!(!cfg.maintenance_flag.exists());
        assert!(ctrl.driver.calls.is_empty());
    }

    #[tokio::test]
    async fn schema5_unattended_site_controller_self_replaces_luminovia_updater_via_plan_activation_v2()
     {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, files) = schema5_fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        fs::write(&cfg.selfhost_env_file, schema5_env_text()).unwrap();
        fs::write(cfg.private_dir.join("web.env"), schema5_env_text()).unwrap();
        install_runtime_files(&cfg, &files);

        // Simulate an older installed luminovia-updater binary so controller updates in site_controller mode.
        let installed_controller = cfg.source_dir.join(config::CONTROLLER);
        fs::write(&installed_controller, b"\x7fELF_OLD_UPDATER\n").unwrap();

        let runtime_installed: Vec<String> = files
            .keys()
            .filter(|k| !k.starts_with("site/") && k.as_str() != config::CONTROLLER)
            .cloned()
            .collect();
        atomic_json(
            &cfg.state_file,
            &json!({
                "currentCommit": OLD,
                "installedRuntimeFiles": runtime_installed,
            }),
        )
        .unwrap();

        let mut ctrl = UpdateController::new(cfg.clone(), FakeDriver::new(tmp.path())).unwrap();
        assert!(ctrl.storage_only && ctrl.no_edge);
        ctrl.driver
            .releases
            .insert(COMMIT.to_owned(), Ok(Some(make_candidate(COMMIT, false))));
        let mf_str = serde_json::to_string(&manifest).unwrap();
        ctrl.driver.download_manifest_fn = Some(Box::new(move |_, dest| {
            fs::write(dest, &mf_str).unwrap();
            Ok(())
        }));
        let arc_src = archive.clone();
        ctrl.driver.download_archive_fn = Some(Box::new(move |_, dest, _, _| {
            fs::copy(&arc_src, dest).unwrap();
            Ok(())
        }));
        ctrl.driver.sql_results.push_back(Ok(
            r#"{"version":"20261213161000","statements":["SELECT 1;"]}"#.to_owned(),
        ));

        let activation_capture = Rc::new(RefCell::new(None));
        ctrl.driver.command_fn = Some(schema5_verifier_responder(
            &files,
            Some(activation_capture.clone()),
        ));

        let res = ctrl.once(None, None, false, None).await.unwrap();
        assert_eq!(
            res,
            json!({"status": "updated", "commit": COMMIT, "mode": "site_controller"})
        );
        assert_eq!(
            fs::read(&installed_controller).unwrap(),
            files[config::CONTROLLER]
        );
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(&installed_controller)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
        let captured = activation_capture.borrow().clone().unwrap();
        assert_eq!(captured["recovering"], false);
        assert_eq!(captured["images_changed"], false);
        assert_eq!(captured["site_installed"], true);
        assert!(ctrl.driver.calls.iter().any(|c| {
            matches!(c, FakeCall::Verifier(args) if args.as_slice() == ["--plan-activation-v2"])
        }));
        assert!(ctrl.driver.calls.iter().any(|c| {
            matches!(c, FakeCall::Verifier(args) if args.as_slice() == ["--verify-storage-routes"])
        }));
        assert!(ctrl.driver.calls.iter().any(|c| {
            matches!(c, FakeCall::Verifier(args) if args.as_slice() == ["--plan-runtime-images"])
        }));
        assert!(ctrl.driver.calls.iter().all(|c| {
            !matches!(c, FakeCall::Compose(kind, args) if kind == "backend" && args.first().map(String::as_str) == Some("stop"))
        }));

        let st = load_state(&cfg.state_file).unwrap();
        assert_eq!(st["nativeComposeOwner"], "native-compose-v1");
        assert_eq!(st["nativeRelayOwner"], "native-relay-v1");
        assert_eq!(st["nativeFunctionOwner"], "native-functions-v1");
        assert_eq!(st["lastChangedImageServices"], json!([]));
        assert!(
            !st["installedRuntimeFiles"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v.as_str() == Some(config::CONTROLLER))
        );
    }

    #[tokio::test]
    async fn schema5_full_update_runs_database_probes_collations_monitor_unit_and_0755_binaries() {
        let tmp = TempDir::new().unwrap();
        let monitor_unit_bytes = b"[Unit]\nDescription=Monitor\n".to_vec();
        let extra = BTreeMap::from([(config::MONITOR_SERVICE.to_owned(), monitor_unit_bytes)]);
        let (archive, manifest, files) = schema5_fixture(tmp.path(), Some(extra));
        let cfg = setup_instance(tmp.path());
        fs::write(&cfg.selfhost_env_file, schema5_env_text()).unwrap();
        fs::write(cfg.private_dir.join("web.env"), schema5_env_text()).unwrap();
        install_runtime_files(&cfg, &files);

        // Simulate old Caddyfile, old luminovia-api, old deployment_monitor.py, and old mail-relay.py.
        fs::write(
            cfg.source_dir.join("deploy/hostinger/Caddyfile"),
            b"old caddyfile\n",
        )
        .unwrap();
        fs::write(
            cfg.source_dir.join("deploy/hostinger/rust/luminovia-api"),
            b"old api\n",
        )
        .unwrap();
        let old_monitor = b"old python monitor\n";
        let old_relay = b"old relay\n";
        let monitor_path = cfg.source_dir.join(config::MONITOR_SCRIPT);
        let relay_path = cfg.source_dir.join("scripts/mail-relay.py");
        fs::create_dir_all(monitor_path.parent().unwrap()).unwrap();
        fs::create_dir_all(relay_path.parent().unwrap()).unwrap();
        fs::write(&monitor_path, old_monitor).unwrap();
        fs::write(&relay_path, old_relay).unwrap();

        let mut prev_files: Vec<String> = files
            .keys()
            .filter(|k| !k.starts_with("site/") && k.as_str() != config::CONTROLLER)
            .cloned()
            .collect();
        prev_files.push(config::MONITOR_SCRIPT.to_owned());
        prev_files.push("scripts/mail-relay.py".to_owned());
        prev_files.sort();
        let backup_dir = cfg.private_dir.join("update-backups/schema5-full");
        atomic_json(
            &cfg.state_file,
            &json!({
                "currentCommit": OLD,
                "installedRuntimeFiles": prev_files,
                "installedDeliveryHashes": {
                    "scripts/mail-relay.py": sha_hex(old_relay),
                },
            }),
        )
        .unwrap();

        let mut ctrl = UpdateController::new(cfg.clone(), FakeDriver::new(tmp.path())).unwrap();
        ctrl.override_backup_result = Some(Ok(backup_dir.clone()));
        ctrl.override_checkpoint_result = Some(Ok("e".repeat(32)));
        ctrl.driver.sql_results = VecDeque::from([
            Ok(r#"{"version":"20261213161000","statements":["SELECT 1;"]}"#.to_owned()),
            Ok("2097152".to_owned()),
            Ok("2097152".to_owned()),
            Ok(r#"["postgres",true,false,"2.40","2.40"]"#.to_owned()),
        ]);

        let base_responder = schema5_verifier_responder(&files, None);
        let monitor_override = Rc::new(RefCell::new(base_responder));
        ctrl.driver.command_fn = Some(Box::new(move |prog, args, stdin| {
            if prog == "/usr/bin/systemctl" {
                return Ok(b"LoadState=loaded\nNeedDaemonReload=no\nExecStart={ path=/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance ; argv[]=/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --deployment-monitor --once }\n".to_vec());
            }
            if args.first().copied() == Some("--verify-monitor-unit") {
                return Ok(b"native-monitor-unit-v1\n".to_vec());
            }
            (monitor_override.borrow_mut())(prog, args, stdin)
        }));

        // Adjust MONITOR_LAUNCHER_HASH match only if monitor bytes match the pinned hash,
        // or test retirement with the actual pinned hash bytes:
        // Note: monitor_unit_verified runs cleanly regardless, and let's verify monitor unit WAS checked.
        let mut custom_manifest = manifest.clone();
        custom_manifest["runtime"]["collationReindexApproved"] = json!(true);

        let res = ctrl.apply(&archive, &custom_manifest, None).await.unwrap();
        assert_eq!(res["mode"], "full");
        assert!(ctrl.database_probes.is_none());
        assert!(ctrl.verification_stage.is_none());
        assert!(ctrl.driver.calls.iter().any(|c| {
            matches!(c, FakeCall::Verifier(args) if args.as_slice() == ["--verify-monitor-unit"])
        }));
        assert!(ctrl.driver.calls.iter().any(|c| {
            matches!(c, FakeCall::Verifier(args) if args.as_slice() == ["--emit-database-probes"])
        }));
        assert!(ctrl.driver.calls.iter().any(|c| {
            matches!(c, FakeCall::Verifier(args) if args.as_slice() == ["--check-database-collations"])
        }));
        assert!(ctrl.driver.calls.iter().any(|c| {
            matches!(c, FakeCall::Compose(k, args) if k == "web" && args.contains(&"--force-recreate".to_owned()))
        }));
        assert!(!relay_path.exists());
        assert_eq!(
            fs::read(cfg.source_dir.join("deploy/hostinger/rust/luminovia-api")).unwrap(),
            files["deploy/hostinger/rust/luminovia-api"]
        );
        #[cfg(unix)]
        {
            assert_eq!(
                fs::metadata(cfg.source_dir.join("deploy/hostinger/rust/luminovia-api"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o755
            );
            assert_eq!(
                fs::metadata(cfg.source_dir.join("deploy/hostinger/Caddyfile"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o644
            );
        }
    }

    #[tokio::test]
    async fn schema5_fails_closed_on_tampered_verifier_downgrade_or_migrations() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, files) = schema5_fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());

        // 1. Schema 5 bundle on non-storage host fails before mutation.
        {
            let mut ctrl = UpdateController::new(cfg.clone(), FakeDriver::new(tmp.path())).unwrap();
            let err = ctrl.apply(&archive, &manifest, None).await.unwrap_err();
            assert_eq!(err.code, "native_function_handoff_required");
        }

        // Enable Schema 5 switches on host.
        fs::write(&cfg.selfhost_env_file, schema5_env_text()).unwrap();
        fs::write(cfg.private_dir.join("web.env"), schema5_env_text()).unwrap();

        // 2. Tampered verifier binary fails invalid_storage_verifier.
        {
            let extra =
                BTreeMap::from([(VERIFIER_REL_PATH.to_owned(), b"tampered verifier".to_vec())]);
            let bad_dir = TempDir::new().unwrap();
            let (bad_arch, bad_mf, _) = schema5_fixture(bad_dir.path(), Some(extra));
            let mut ctrl = UpdateController::new(cfg.clone(), FakeDriver::new(tmp.path())).unwrap();
            let err = ctrl.apply(&bad_arch, &bad_mf, None).await.unwrap_err();
            assert_eq!(err.code, "invalid_storage_verifier");
        }

        // 3. Migrations in manifest rejected in storage_only mode.
        {
            let mig_dir = TempDir::new().unwrap();
            let mut with_mig_mf = manifest.clone();
            let sql_bytes = b"BEG\x49N;\nCOMMIT;\n";
            let sql_path = "supabase/migrations/20261214000000_forbidden.sql";
            let mut mig_files = files.clone();
            mig_files.insert(sql_path.to_owned(), sql_bytes.to_vec());
            let bad_arch = mig_dir.path().join("mig.tar.gz");
            let tgz = build_targz(&mig_files);
            fs::write(&bad_arch, &tgz).unwrap();
            with_mig_mf["archiveSha256"] = json!(sha_hex(&tgz));
            with_mig_mf["files"]
                .as_array_mut()
                .unwrap()
                .push(json!({"path": sql_path, "size": sql_bytes.len() as u64, "sha256": sha_hex(sql_bytes)}));
            with_mig_mf["migrations"] = json!([{"version": "20261214000000", "path": sql_path, "sha256": sha_hex(sql_bytes)}]);
            let mut ctrl = UpdateController::new(cfg.clone(), FakeDriver::new(tmp.path())).unwrap();
            let err = ctrl.apply(&bad_arch, &with_mig_mf, None).await.unwrap_err();
            assert_eq!(err.code, "storage_only_requires_migration_free_release");
        }

        // 4. Reviewed migration plan rejected in storage_only mode.
        {
            let plan_file = tmp.path().join("plan.json");
            fs::write(&plan_file, "{}").unwrap();
            let mut ctrl = UpdateController::new(cfg.clone(), FakeDriver::new(tmp.path())).unwrap();
            ctrl.reviewed_global_lock_held = true;
            let err = ctrl
                .apply(&archive, &manifest, Some(&plan_file))
                .await
                .unwrap_err();
            assert_eq!(err.code, "storage_only_disallows_migration_plan");
        }

        // 5. Downgrade from recorded nativeComposeOwner fails native_compose_downgrade.
        {
            let mut files_v4 = files.clone();
            files_v4.insert(
                "deploy/hostinger/rust/build.json".to_owned(),
                serde_json::to_vec(&json!({
                    "schemaVersion": 4,
                    "relayOwner": "native-relay-v1",
                    "functionOwner": "native-functions-v1",
                    "deliveryOwner": "native-delivery-v1",
                }))
                .unwrap(),
            );
            let d4 = TempDir::new().unwrap();
            let v4_arch = d4.path().join("v4.tar.gz");
            let tgz = build_targz(&files_v4);
            fs::write(&v4_arch, &tgz).unwrap();
            let mut v4_mf = manifest.clone();
            v4_mf["archiveSha256"] = json!(sha_hex(&tgz));
            v4_mf["files"] = json!(
                files_v4
                    .iter()
                    .map(|(p, data)| json!({"path": p, "size": data.len() as u64, "sha256": sha_hex(data)}))
                    .collect::<Vec<_>>()
            );
            let mut ctrl = UpdateController::new(cfg.clone(), FakeDriver::new(tmp.path())).unwrap();
            ctrl.state.insert(
                "nativeComposeOwner".to_owned(),
                Value::String("native-compose-v1".to_owned()),
            );
            let err = ctrl.apply(&v4_arch, &v4_mf, None).await.unwrap_err();
            assert_eq!(err.code, "native_compose_downgrade");
        }

        // 6. Tampered --emit-database-probes output fails unverified_database_probes.
        {
            install_runtime_files(&cfg, &files);
            fs::write(
                cfg.source_dir.join("deploy/hostinger/Caddyfile"),
                b"stale\n",
            )
            .unwrap();
            let mut ctrl = UpdateController::new(cfg.clone(), FakeDriver::new(tmp.path())).unwrap();
            ctrl.driver.sql_results.push_back(Ok(
                r#"{"version":"20261213161000","statements":["SELECT 1;"]}"#.to_owned(),
            ));
            let base_responder = RefCell::new(schema5_verifier_responder(&files, None));
            ctrl.driver.command_fn = Some(Box::new(move |prog, args, stdin| {
                if args.first().copied() == Some("--emit-database-probes") {
                    return Ok(
                        b"SELECT pg_database_size(current_database());\nSELECT 1;\n".to_vec()
                    );
                }
                (base_responder.borrow_mut())(prog, args, stdin)
            }));
            let err = ctrl.apply(&archive, &manifest, None).await.unwrap_err();
            assert_eq!(err.code, "unverified_database_probes");
        }

        // 7. Inconsistent --plan-activation-v2 (claims site_controller when Caddyfile changed) rejected.
        {
            install_runtime_files(&cfg, &files);
            fs::write(
                cfg.source_dir.join("deploy/hostinger/Caddyfile"),
                b"stale\n",
            )
            .unwrap();
            let mut ctrl = UpdateController::new(cfg.clone(), FakeDriver::new(tmp.path())).unwrap();
            ctrl.driver.sql_results.push_back(Ok(
                r#"{"version":"20261213161000","statements":["SELECT 1;"]}"#.to_owned(),
            ));
            let runtime_vec: Vec<String> = files
                .keys()
                .filter(|k| !k.starts_with("site/") && k.as_str() != config::CONTROLLER)
                .cloned()
                .collect();
            let inv = owned_runtime_paths(&runtime_vec);
            let bad_plan = serde_json::to_vec(&json!({
                "delivery": inv.delivery,
                "edge": inv.edge,
                "plan": "activation-v1 site_controller 0 0",
            }))
            .unwrap();
            let base_responder = RefCell::new(schema5_verifier_responder(&files, None));
            ctrl.driver.command_fn = Some(Box::new(move |prog, args, stdin| {
                if args.first().copied() == Some("--plan-activation-v2") {
                    return Ok(bad_plan.clone());
                }
                (base_responder.borrow_mut())(prog, args, stdin)
            }));
            let err = ctrl.apply(&archive, &manifest, None).await.unwrap_err();
            assert_eq!(err.code, "inconsistent_native_activation_plan");
        }
    }

    #[test]
    fn native_unit_list_completeness_order_and_timeouts() {
        let seq = native_quiesce_sequence();
        let names: Vec<&str> = seq.iter().map(|(u, _)| *u).collect();
        let unique: BTreeSet<&str> = names.iter().copied().collect();
        assert_eq!(unique.len(), names.len(), "duplicate unit in quiesce list");

        for required in [
            "luminovia-finance.service",
            "luminovia-worker@entry.service",
            "luminovia-worker@files.service",
            "luminovia-worker@identity.service",
            "luminovia-worker@integration.service",
            "luminovia-worker@launch.service",
            "luminovia-worker@mail.service",
            "luminovia-worker@platform.service",
            "luminovia-worker@removal.service",
            "luminovia-worker@webhook.service",
            "luminovia-notices.service",
            "luminovia-push.service",
            "luminovia-webhook.service",
            "luminovia-website-enquiry.service",
            "luminovia-invite-http.service",
            "luminovia-deletions-http.service",
            "luminovia-maintenance.timer",
            "luminovia-alerts.timer",
            "luminovia-publication.timer",
            "luminovia-auth-events.timer",
            "luminovia-health-canary.timer",
            "luminovia-maintenance.service",
            "luminovia-alerts.service",
            "luminovia-publication.service",
            "luminovia-auth-events.service",
            "luminovia-health-canary.service",
            "luminovia-branding-proxy.socket",
            "luminovia-deletions-proxy.socket",
            "luminovia-documents-proxy.socket",
            "luminovia-finance-proxy.socket",
            "luminovia-integration-proxy.socket",
            "luminovia-invite-proxy.socket",
            "luminovia-login-proxy.socket",
            "luminovia-lti-proxy.socket",
            "luminovia-website-proxy.socket",
        ] {
            assert!(unique.contains(required), "missing unit: {required}");
        }

        // Retired notice/push timers must never reappear.
        assert!(!unique.contains("luminovia-notices.timer"));
        assert!(!unique.contains("luminovia-push.timer"));

        // Oneshot services are stopped if active, never force-started directly.
        for (unit, restart_after) in &seq {
            if NATIVE_ONESHOT_SERVICES.contains(unit) {
                assert!(!restart_after, "oneshot should not auto-start: {unit}");
            } else {
                assert!(*restart_after, "daemon/timer/socket should restart: {unit}");
            }
        }

        // Timers stop before oneshots, sockets stop before dependents, dependents stop before core.
        let pos = |u: &str| names.iter().position(|x| *x == u).unwrap();
        assert!(pos("luminovia-maintenance.timer") < pos("luminovia-maintenance.service"));
        assert!(pos("luminovia-health-canary.timer") < pos("luminovia-health-canary.service"));
        assert!(pos("luminovia-login-proxy.socket") < pos("luminovia-worker@entry.service"));
        assert!(pos("luminovia-notices.service") < pos("luminovia-worker@mail.service"));
        assert!(pos("luminovia-push.service") < pos("luminovia-worker@mail.service"));
        assert!(pos("luminovia-webhook.service") < pos("luminovia-worker@webhook.service"));
        assert!(pos("luminovia-website-enquiry.service") < pos("luminovia-worker@entry.service"));
        assert!(pos("luminovia-deletions-http.service") < pos("luminovia-worker@removal.service"));
        assert!(pos("luminovia-invite-http.service") < pos("luminovia-finance.service"));

        // Stop timeouts must cover systemd TimeoutStopSec headroom.
        assert!(native_unit_stop_timeout_secs("luminovia-notices.service") >= 270);
        assert!(native_unit_stop_timeout_secs("luminovia-push.service") >= 270);
        assert_eq!(
            native_unit_stop_timeout_secs("luminovia-worker@files.service"),
            255
        );
        assert_eq!(
            native_unit_stop_timeout_secs("luminovia-worker@platform.service"),
            90
        );
        assert_eq!(
            native_unit_stop_timeout_secs("luminovia-finance.service"),
            90
        );
        assert_eq!(
            native_unit_stop_timeout_secs("luminovia-website-enquiry.service"),
            60
        );
        assert_eq!(
            native_unit_stop_timeout_secs("luminovia-worker@launch.service"),
            45
        );
        assert_eq!(
            native_unit_stop_timeout_secs("luminovia-health-canary.service"),
            45
        );
        assert!(native_unit_stop_timeout_secs("luminovia-webhook.service") >= 65);
        assert!(native_unit_stop_timeout_secs("luminovia-invite-http.service") >= 78);
        assert!(native_unit_stop_timeout_secs("luminovia-deletions-http.service") >= 55);
        assert!(native_unit_stop_timeout_secs("luminovia-worker@entry.service") >= 18);
    }

    #[test]
    fn finance_service_dropin_sync_preserves_proxy_trust_and_memory_limit() {
        let tmp = TempDir::new().unwrap();
        let etc_systemd = tmp.path().join("etc-systemd");
        let run_systemd = tmp.path().join("run-systemd");
        fs::create_dir_all(&etc_systemd).unwrap();
        fs::create_dir_all(&run_systemd).unwrap();

        let written = sync_finance_service_dropin_at(&etc_systemd, &run_systemd).unwrap();
        assert_eq!(
            written,
            etc_systemd.join("luminovia-finance.service.d/luminovia-runtime.conf")
        );
        let body = fs::read_to_string(&written).unwrap();
        assert!(body.contains("Environment=PORTAL_RATE_LIMIT_TRUST_PROXY=1"));
        assert!(body.contains("MemoryMax=512M"));
        assert_eq!(
            sync_finance_service_dropin_at(&etc_systemd, &run_systemd).unwrap(),
            written
        );
        assert!(!run_systemd.join("luminovia-finance.service.d").exists());

        #[cfg(unix)]
        {
            let link_root = tmp.path().join("symlink-etc");
            fs::create_dir_all(&link_root).unwrap();
            std::os::unix::fs::symlink(&run_systemd, link_root.join("luminovia-finance.service.d"))
                .unwrap();
            assert_eq!(
                sync_finance_service_dropin_at(&link_root, &run_systemd)
                    .unwrap_err()
                    .code,
                "finance_dropin_sync_failed"
            );
        }
    }

    #[tokio::test]
    async fn native_units_quiesce_restart_and_rollback_in_dependency_order() {
        let tmp = TempDir::new().unwrap();
        let cfg = setup_instance(tmp.path());
        fs::write(&cfg.selfhost_env_file, schema5_env_text()).unwrap();
        fs::write(cfg.private_dir.join("web.env"), schema5_env_text()).unwrap();
        let mut ctrl = make_fake_controller(tmp.path(), cfg);

        let active_units: BTreeSet<&'static str> = BTreeSet::from([
            "luminovia-maintenance.timer",
            "luminovia-maintenance.service",
            "luminovia-login-proxy.socket",
            "luminovia-notices.service",
            "luminovia-finance.service",
            "luminovia-worker@entry.service",
            "luminovia-worker@mail.service",
        ]);
        let ops = Rc::new(RefCell::new(Vec::<String>::new()));
        let ops_c = ops.clone();
        ctrl.driver.command_fn = Some(Box::new(move |prog, args, _| {
            assert_eq!(prog, "/usr/bin/systemctl");
            match args {
                ["show", unit, "--property=ActiveState", "--value"] => {
                    if active_units.contains(*unit) {
                        Ok(b"active\n".to_vec())
                    } else {
                        Ok(b"inactive\n".to_vec())
                    }
                }
                ["stop", unit] => {
                    ops_c.borrow_mut().push(format!("stop:{unit}"));
                    Ok(Vec::new())
                }
                ["daemon-reload"] => {
                    ops_c.borrow_mut().push("daemon-reload".to_owned());
                    Ok(Vec::new())
                }
                ["start", unit] => {
                    ops_c.borrow_mut().push(format!("start:{unit}"));
                    Ok(Vec::new())
                }
                _ => Ok(Vec::new()),
            }
        }));

        let env = BTreeMap::new();
        ctrl.quiesce_native_units(&env).await.unwrap();
        assert_eq!(
            *ops.borrow(),
            vec![
                "stop:luminovia-maintenance.timer",
                "stop:luminovia-maintenance.service",
                "stop:luminovia-login-proxy.socket",
                "stop:luminovia-notices.service",
                "stop:luminovia-finance.service",
                "stop:luminovia-worker@entry.service",
                "stop:luminovia-worker@mail.service",
            ]
        );
        // Oneshot service is omitted from restart list.
        assert!(
            !ctrl
                .stopped_native_units
                .contains(&"luminovia-maintenance.service")
        );

        ops.borrow_mut().clear();
        ctrl.restart_native_units(true, false).await.unwrap();
        assert_eq!(
            *ops.borrow(),
            vec![
                "daemon-reload",
                "start:luminovia-worker@mail.service",
                "start:luminovia-worker@entry.service",
                "start:luminovia-finance.service",
                "start:luminovia-notices.service",
                "start:luminovia-login-proxy.socket",
            ]
        );
        assert_eq!(
            ctrl.stopped_native_units,
            vec!["luminovia-maintenance.timer"]
        );

        ops.borrow_mut().clear();
        ctrl.restart_native_units(false, true).await.unwrap();
        assert_eq!(*ops.borrow(), vec!["start:luminovia-maintenance.timer"]);
        assert!(ctrl.stopped_native_units.is_empty());
    }

    #[tokio::test]
    async fn removal_auth_detached_before_stop_and_recreated_after_start_and_rollback() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, _) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        fs::write(
            &cfg.selfhost_env_file,
            format!(
                "SUPABASE_PUBLIC_URL='https://cms.luminovia.org/backend'\n\
                 SUPABASE_PUBLISHABLE_KEY='{KEY}'\n\
                 PORTAL_APP_ORIGIN='https://cms.luminovia.org'\n\
                 PORTAL_RUST_REMOVAL_ACCOUNT=1\n"
            ),
        )
        .unwrap();
        let mut ctrl = make_fake_controller(tmp.path(), cfg);
        assert!(ctrl.removal_accounts);
        assert!(ctrl.driver.compose_profile.removal_accounts);

        ctrl.override_runtime_change = Some((true, false, vec!["auth".to_owned()]));
        let res = ctrl.apply(&archive, &manifest, None).await.unwrap();
        assert_eq!(res["mode"], "full");

        let backend_calls: Vec<&[String]> = ctrl
            .driver
            .calls
            .iter()
            .filter_map(|c| match c {
                FakeCall::Compose(k, args) if k == "backend" => Some(args.as_slice()),
                _ => None,
            })
            .collect();
        let detach_idx = backend_calls
            .iter()
            .position(|a| {
                a.iter()
                    .map(String::as_str)
                    .eq(["rm", "--force", "--stop", "removal-auth"])
            })
            .expect("removal-auth detach call missing");
        let stop_idx = backend_calls
            .iter()
            .position(|a| a.first().map(String::as_str) == Some("stop"))
            .expect("writers stop call missing");
        let start_writers_idx = backend_calls
            .iter()
            .position(|a| {
                a.first().map(String::as_str) == Some("up") && a.iter().any(|s| s == "auth")
            })
            .expect("writers start call missing");
        let start_removal_idx = backend_calls
            .iter()
            .position(|a| {
                a.iter().map(String::as_str).eq([
                    "up",
                    "-d",
                    "--wait",
                    "--force-recreate",
                    "--no-deps",
                    "removal-auth",
                ])
            })
            .expect("removal-auth recreate call missing");
        assert!(detach_idx < stop_idx);
        assert!(start_writers_idx < start_removal_idx);

        // Rollback via restore_checkpoint must also detach and recreate removal-auth.
        ctrl.driver.calls.clear();
        ctrl.checkpoint_pin = Some("a".repeat(64));
        ctrl.driver.guard_path = Some(PathBuf::from("/guard"));
        let cp_id = "b".repeat(32);
        let cp_c = cp_id.clone();
        ctrl.driver.command_fn = Some(Box::new(move |_, args, data| {
            if args == ["--runtime-checkpoint"] {
                let req: Value = serde_json::from_slice(data.unwrap()).unwrap();
                let status = if req["action"] == "restore" {
                    "data_restored_pending_health"
                } else {
                    "restored"
                };
                return Ok(serde_json::to_vec(&json!({"id": cp_c, "status": status})).unwrap());
            }
            Ok(Vec::new())
        }));
        ctrl.restore_checkpoint(&cp_id, false, &BTreeMap::new())
            .await
            .unwrap();
        let rb_calls: Vec<&[String]> = ctrl
            .driver
            .calls
            .iter()
            .filter_map(|c| match c {
                FakeCall::Compose(k, args) if k == "backend" => Some(args.as_slice()),
                _ => None,
            })
            .collect();
        let rb_detach = rb_calls
            .iter()
            .position(|a| {
                a.iter()
                    .map(String::as_str)
                    .eq(["rm", "--force", "--stop", "removal-auth"])
            })
            .expect("rollback removal-auth detach missing");
        let rb_stop = rb_calls
            .iter()
            .position(|a| a.first().map(String::as_str) == Some("stop"))
            .expect("rollback stop missing");
        let rb_up_writers = rb_calls
            .iter()
            .position(|a| {
                a.first().map(String::as_str) == Some("up") && a.iter().any(|s| s == "auth")
            })
            .expect("rollback writers up missing");
        let rb_up_removal = rb_calls
            .iter()
            .position(|a| {
                a.iter().map(String::as_str).eq([
                    "up",
                    "-d",
                    "--wait",
                    "--force-recreate",
                    "--no-deps",
                    "removal-auth",
                ])
            })
            .expect("rollback removal-auth up missing");
        assert!(rb_detach < rb_stop);
        assert!(rb_up_writers < rb_up_removal);
    }

    #[test]
    fn update_backup_v1_validator_accepts_valid_and_rejects_tampered_or_missing() {
        let tmp = TempDir::new().unwrap();
        let dir_name = format!("20261225T120000Z-{}-1234abcd", &OLD[..12]);
        let backup_dir = tmp.path().join(&dir_name);
        config::ensure_private_directory(&backup_dir).unwrap();

        let mut artifacts = Map::new();
        for (name, bytes) in [
            ("database.dump", b"PGDMP-fixture-db".as_slice()),
            ("roles.sql", b"-- roles\nCREATE ROLE test;\n".as_slice()),
            ("storage.tar", b"ustar-fixture-storage-archive".as_slice()),
        ] {
            tarball::atomic_write_file(&backup_dir.join(name), bytes, 0o600).unwrap();
            artifacts.insert(
                name.to_owned(),
                json!({
                    "sha256": sha_hex(bytes),
                    "size": bytes.len() as u64,
                }),
            );
        }
        let manifest = json!({
            "format": "luminovia-automatic-update-backup-v1",
            "status": "complete",
            "commit": OLD,
            "createdAt": "2026-12-25T12:00:00Z",
            "quiescence": "backend writer services stopped",
            "offSite": false,
            "configurationSecretsIncluded": false,
            "artifacts": Value::Object(artifacts),
        });
        atomic_json(&backup_dir.join("manifest.json"), &manifest).unwrap();

        assert_eq!(
            validate_update_backup_dir(&backup_dir, Some(OLD)).unwrap(),
            manifest
        );
        assert!(validate_update_backup_dir(&backup_dir, None).is_ok());
        assert_eq!(
            validate_update_backup_dir(&backup_dir, Some(COMMIT))
                .unwrap_err()
                .code,
            "invalid_update_backup_manifest"
        );

        // Wrong format, status, quiescence, offSite, secrets, extra artifact, missing artifact, bad timestamp
        for mutate in [
            Box::new(|v: &mut Value| v["format"] = json!("luminovia-development-backup-v1"))
                as Box<dyn FnOnce(&mut Value)>,
            Box::new(|v: &mut Value| v["status"] = json!("partial")),
            Box::new(|v: &mut Value| v["quiescence"] = json!("running")),
            Box::new(|v: &mut Value| v["offSite"] = json!(true)),
            Box::new(|v: &mut Value| v["configurationSecretsIncluded"] = json!(true)),
            Box::new(|v: &mut Value| v["createdAt"] = json!("not-a-timestamp")),
            Box::new(|v: &mut Value| {
                v["artifacts"].as_object_mut().unwrap().remove("roles.sql");
            }),
            Box::new(|v: &mut Value| {
                v["artifacts"]["extra.bin"] = json!({"sha256": "a".repeat(64), "size": 1});
            }),
            Box::new(|v: &mut Value| v["artifacts"]["database.dump"]["size"] = json!(0)),
            Box::new(|v: &mut Value| {
                v["artifacts"]["database.dump"]["sha256"] = json!("A".repeat(64))
            }),
            Box::new(|v: &mut Value| {
                v["artifacts"]["database.dump"]["extra"] = json!(true);
            }),
        ] {
            let mut tampered = manifest.clone();
            mutate(&mut tampered);
            assert!(
                validate_update_backup_manifest(&tampered, Some(&dir_name), Some(OLD)).is_err()
            );
        }

        // Tampered artifact bytes on disk
        let orig_db = fs::read(backup_dir.join("database.dump")).unwrap();
        tarball::atomic_write_file(
            &backup_dir.join("database.dump"),
            b"CORRUPTED-BYTES!",
            0o600,
        )
        .unwrap();
        assert_eq!(
            validate_update_backup_dir(&backup_dir, Some(OLD))
                .unwrap_err()
                .code,
            "invalid_update_backup_artifact"
        );
        tarball::atomic_write_file(&backup_dir.join("database.dump"), &orig_db, 0o600).unwrap();

        // Missing artifact file on disk
        fs::remove_file(backup_dir.join("storage.tar")).unwrap();
        assert_eq!(
            validate_update_backup_dir(&backup_dir, Some(OLD))
                .unwrap_err()
                .code,
            "invalid_update_backup_artifact"
        );
        tarball::atomic_write_file(
            &backup_dir.join("storage.tar"),
            b"ustar-fixture-storage-archive",
            0o600,
        )
        .unwrap();

        // Loose permissions rejected on Unix
        #[cfg(unix)]
        {
            fs::set_permissions(
                backup_dir.join("database.dump"),
                fs::Permissions::from_mode(0o644),
            )
            .unwrap();
            assert_eq!(
                validate_update_backup_dir(&backup_dir, Some(OLD))
                    .unwrap_err()
                    .code,
                "invalid_update_backup_artifact"
            );
        }
    }

    #[tokio::test]
    async fn cancel_signal_and_unfence_cleanup_flag_behavior() {
        let cancel = CancelSignal::new();
        assert!(!cancel.is_cancelled());
        let waiter = {
            let c = cancel.clone();
            tokio::spawn(async move {
                c.cancelled().await;
            })
        };
        cancel.trigger();
        assert!(cancel.is_cancelled());
        waiter.await.unwrap();
        // Calling cancelled() after trigger returns immediately.
        cancel.cancelled().await;

        let tmp = TempDir::new().unwrap();
        let www = tmp.path().join("www");
        assert!(!unfence_if_update_in_progress(&www).unwrap());

        gateway::fence_gateway(&www, FenceReason::UpdateInProgress).unwrap();
        assert!(unfence_if_update_in_progress(&www).unwrap());
        assert!(!gateway::maintenance_marker_path(&www).exists());

        gateway::fence_gateway(&www, FenceReason::OperatorRecoveryRequired).unwrap();
        assert_eq!(
            unfence_if_update_in_progress(&www).unwrap_err().code,
            "unsafe_maintenance_marker"
        );
        assert!(gateway::maintenance_marker_path(&www).exists());

        fs::write(
            gateway::maintenance_marker_path(&www),
            "operator custom maintenance\n",
        )
        .unwrap();
        assert_eq!(
            unfence_if_update_in_progress(&www).unwrap_err().code,
            "unsafe_maintenance_marker"
        );
        assert!(gateway::maintenance_marker_path(&www).exists());
    }

    #[tokio::test]
    async fn cancellation_before_mutation_unpauses_web_resumes_and_clears_maintenance() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, _) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());
        ctrl.override_runtime_change = Some((true, false, vec!["auth".to_owned()]));
        ctrl.driver.web_paused = true;

        let cancel_trigger = ctrl.cancel_signal.clone();
        ctrl.driver.compose_fn = Some(Box::new(move |kind, args, _| {
            if kind == ComposeKind::Backend && args.first().copied() == Some("stop") {
                cancel_trigger.trigger();
            }
            if args == ["config", "--format", "json"] {
                return Ok(serde_json::to_vec(&json!({
                    "services": {
                        "db": {
                            "image": format!("supabase/postgres:17.12.0@sha256:{}", "c".repeat(64)),
                        }
                    }
                }))
                .unwrap());
            }
            Ok(b"{}".to_vec())
        }));

        let err = ctrl.apply(&archive, &manifest, None).await.unwrap_err();
        assert_eq!(err.code, "update_cancelled");
        assert!(!ctrl.driver.web_paused, "web container must be unpaused");
        assert_eq!(ctrl.driver.unpause_calls, 1);
        assert!(
            !cfg.maintenance_flag.exists(),
            "update-in-progress marker must be cleared on safe cancellation"
        );
        let st = load_state(&cfg.state_file).unwrap();
        assert_eq!(st["status"], "cancelled");
        assert_eq!(st["failureCode"], "update_cancelled");
        assert_eq!(st["manualRecoveryRequired"], false);
        assert!(st.get("failedCommit").is_none() || st["failedCommit"].is_null());
    }

    #[tokio::test]
    async fn cancellation_after_mutation_unpauses_web_and_keeps_recovery_fence() {
        let tmp = TempDir::new().unwrap();
        let (archive, manifest, _) = fixture(tmp.path(), None);
        let cfg = setup_instance(tmp.path());
        let mut ctrl = make_fake_controller(tmp.path(), cfg.clone());
        ctrl.override_runtime_change = Some((true, false, vec!["auth".to_owned()]));
        ctrl.driver.web_paused = true;

        let cancel_trigger = ctrl.cancel_signal.clone();
        ctrl.driver.compose_fn = Some(Box::new(move |kind, args, _| {
            if kind == ComposeKind::Backend && args == ["up", "-d", "--wait", "db", "mailpit"] {
                cancel_trigger.trigger();
            }
            if args == ["config", "--format", "json"] {
                return Ok(serde_json::to_vec(&json!({
                    "services": {
                        "db": {
                            "image": format!("supabase/postgres:17.12.0@sha256:{}", "c".repeat(64)),
                        }
                    }
                }))
                .unwrap());
            }
            Ok(b"{}".to_vec())
        }));

        let err = ctrl.apply(&archive, &manifest, None).await.unwrap_err();
        assert_eq!(err.code, "update_cancelled");
        assert!(!ctrl.driver.web_paused, "web container must be unpaused");
        assert_eq!(ctrl.driver.unpause_calls, 1);
        assert_eq!(
            gateway::gateway_fence_state(&cfg.www_dir).unwrap(),
            gateway::FenceState::FencedRecovery
        );
        let st = load_state(&cfg.state_file).unwrap();
        assert_eq!(st["status"], "failed");
        assert_eq!(st["failureCode"], "update_cancelled");
        assert_eq!(st["manualRecoveryRequired"], true);
        assert_eq!(st["failedCommit"], COMMIT);
    }
}
