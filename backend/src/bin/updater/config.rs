#![allow(dead_code)]

use reqwest::Url;
use std::{
    collections::BTreeMap,
    fmt,
    fs::{self, DirBuilder, OpenOptions},
    io::Read,
    path::{Component, Path, PathBuf},
    time::Duration,
};

#[cfg(unix)]
use rustix::fs::statvfs;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

pub(crate) const REPOSITORY: &str = "Luminovia-Training-Consulting/Luminovia-Management-Tool";
pub(crate) const BRANCH: &str = "main";
pub(crate) const CMS_RELEASE_PREFIX: &str = "cms-dev-";
pub(crate) const GITHUB_API_BASE: &str =
    "https://api.github.com/repos/Luminovia-Training-Consulting/Luminovia-Management-Tool";
pub(crate) const GITHUB_WEB_BASE: &str = "https://github.com";
pub(crate) const GITHUB_USER_AGENT: &str = "Luminovia-Development-Updater/1";
pub(crate) const GITHUB_API_VERSION: &str = "2026-03-10";
pub(crate) const GITHUB_ACCEPT: &str = "application/vnd.github+json";

pub(crate) const ALLOWED_REDIRECT_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "release-assets.githubusercontent.com",
    "objects.githubusercontent.com",
];

pub(crate) const DB_CONTAINER: &str = "luminovia-supabase-db-1";
pub(crate) const WRITERS: &[&str] = &["auth", "rest", "realtime", "storage", "api-gw", "functions"];

pub(crate) const DEFAULT_ROOT: &str = "/opt/luminovia-portal";
pub(crate) const REBOOT_PENDING_PATH: &str = "/run/luminovia-reboot-pending";
pub(crate) const MAINTENANCE_LOCK_PATH: &str = "/run/lock/luminovia-maintenance.lock";
pub(crate) const REVIEWED_ROOT_UID: u32 = 0;
pub(crate) const REVIEWED_PLAN_FORMAT: &str = "luminovia-reviewed-migration-plan-v1";
pub(crate) const REVIEWED_PLAN_MAX_TTL_SECS: u64 = 7200;

pub(crate) const CAPTURE_PLAN: &str = "deploy/hostinger/backups/database-queries.json";
pub(crate) const CONTROLLER: &str = "deploy/hostinger/updates/updater.py";
pub(crate) const MONITOR_SCRIPT: &str = "deploy/hostinger/maintenance/deployment_monitor.py";
pub(crate) const MONITOR_SERVICE: &str =
    "deploy/hostinger/maintenance/luminovia-deployment-monitor.service";
pub(crate) const MONITOR_LAUNCHER_HASH: &str =
    "93c1adfd6b26b41faeeba123454dbd332bf6b78653ef75857a514e98bd066a66";
pub(crate) const OLD_SUMMARY: &str = "deploy/hostinger/backups/database-summary.sql";
pub(crate) const OLD_SUMMARY_HASH: &str =
    "3d61275808ecf0a67d10887f7a1435aa75603a4c8f0e597728b8966c31ba109b";

pub(crate) const DATABASE_PROBES_SHA256: &str =
    "c51a919c05470702089d193dbbe8c450810d1f6002eea536d0faf88abc4a055d";
pub(crate) const SCHEDULE_QUERY_SHA256: &str =
    "c3022275025ec656c57c6943bd4cdebfe8e2462781a12e32cb10876253e55319";
pub(crate) const STORAGE_HISTORY_QUERY_SHA256: &str =
    "f9a603ae3c4789f6b0a55fc871d821553ba909c0949c865e4207b2a9263266cd";
pub(crate) const UPDATER_PLAN_SHA256: &str =
    "fbf2126c0a74fa0189446d086bbca6af72c23570c610b7944345b3d3abe0ca41";

pub(crate) const KVM_PREFIX_COUNT: u64 = 784;
pub(crate) const KVM_PREFIX_THROUGH: &str = "20261213161000";
pub(crate) const KVM_PREFIX_SHA256: &str =
    "c2024add8f4ad4d00782487dba8aa62aadd6a9ec53df74dedc50f05004b71110";

pub(crate) const RELEASE_ASSET_ARCHIVE: &str = "cms-release.tar.gz";
pub(crate) const RELEASE_ASSET_MANIFEST: &str = "cms-release.json";
pub(crate) const REQUIRED_RELEASE_CONFIGS: &[&str] = &[
    "deploy/hostinger/compose.yml",
    "deploy/hostinger/selfhost/compose.yml",
    "deploy/hostinger/Caddyfile",
];

// Size, path, and timeout limits matching deploy/hostinger/updates/updater.py.
pub(crate) const MAX_ARCHIVE: u64 = 64 * 1024 * 1024;
pub(crate) const MAX_UNPACKED: u64 = 512 * 1024 * 1024;
pub(crate) const MAX_FILE: u64 = 64 * 1024 * 1024;
pub(crate) const MAX_RELEASE_PATH: usize = 250;
pub(crate) const MAX_MANIFEST_FILES: usize = 4096;
pub(crate) const MAX_MANIFEST_DOWNLOAD_BYTES: u64 = 4 * 1024 * 1024;
pub(crate) const MAX_GITHUB_API_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
pub(crate) const MAX_ENV_FILE_BYTES: u64 = 1024 * 1024;
pub(crate) const MIN_FREE: u64 = 2 * 1024 * 1024 * 1024;

pub(crate) const MIGRATION_LOCK_TIMEOUT_MS: u64 = 5_000;
pub(crate) const MIGRATION_STATEMENT_TIMEOUT_MS: u64 = 180_000;
pub(crate) const MIGRATION_TRANSACTION_TIMEOUT_MS: u64 = 240_000;
pub(crate) const MIGRATION_BATCH_TIMEOUT_SECONDS: u64 = 900;

pub(crate) const GITHUB_API_TIMEOUT_SECS: u64 = 20;
pub(crate) const RELEASE_DOWNLOAD_TIMEOUT_SECS: u64 = 60;
pub(crate) const COMMAND_TIMEOUT_SECS: u64 = 300;
pub(crate) const COMPOSE_TIMEOUT_SECS: u64 = 600;
pub(crate) const MAX_REDIRECTS: usize = 10;

pub(crate) const EDGE_RUNTIME: &[&str] = &[
    "deploy/hostinger/selfhost/runtime/edge-runtime.d.ts",
    "deploy/hostinger/selfhost/runtime/index.ts",
    "deploy/hostinger/selfhost/runtime/memory-pressure.ts",
    "deploy/hostinger/selfhost/runtime/safe-log.ts",
    "deploy/hostinger/selfhost/runtime/worker-dispatch.mjs",
    "deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc",
    "supabase/functions/_shared/deno.lock",
    "supabase/functions/course-documents/deno.lock",
];

// SHA-256 of sorted ASCII paths, LF-separated without a trailing newline.
pub(crate) const EDGE_GROUP_DIGESTS: &[(&str, &str)] = &[
    (
        "all_edge_handlers_native",
        "62b6f72b36af4d7fc1173c8c56d1dc1a05b239df5470c041a198893ef1706b9a",
    ),
    (
        "branding",
        "abfde9427edf364db0e5b14ae44d3cd855ff4ea5717fe57e8be198bc12348e57",
    ),
    (
        "direct_accounts",
        "d56398fa3d7c43cc989c56609ce56eb938d34a0707a1fe34538a95790425fb3b",
    ),
    (
        "documents",
        "ac1a23301b20aecdc2c71aee8e9b23d2c8ada6190cfb607b52e1f75334a06554",
    ),
    (
        "integration",
        "6c0c11c6b7db0ade3e287a4520a9e26da1101b7deab001d4abff95c0a9cdb4bd",
    ),
    (
        "invite",
        "1a3b74e6cb6270aaa10d9fefb2d6d0bccf7689ac09c528fa4a6684663c7f38a7",
    ),
    (
        "login",
        "7d0d2ac1e4b529a0a49ae479bc05365796e9438d42aae4a5f3896a1f8b7d6c8d",
    ),
    (
        "lti",
        "2fd6aac6f417d94a12b79a255e014bd1a88593aea3876dbed09c344f458d6cf7",
    ),
    (
        "lti_full",
        "bba9fe5334bb671e3cffb9fb64b6737bdb825f154ced758f7ccf85ee27052bf8",
    ),
    (
        "mail_admin",
        "f5db10fe9457ea057170b719c9a45b01b0355989683d492802a0c1392b53015d",
    ),
    (
        "no_edge",
        "ca5f423335ffc4e1a5ea0c3d34e476edea2a898bd1646b5ac90ac7fa8b59cc5f",
    ),
    (
        "portal",
        "3f9e4a9f22b585d6b474b4ad1e43ed204e84841927a758be81d7789f59732ae2",
    ),
    (
        "website",
        "d30eefafb50c3dcc80c98887d20be46b75eb05589493cca76447fbc09a26f950",
    ),
];

pub(crate) const RETIRED_DATABASE_HELPERS: &[(&str, &str)] = &[
    (
        "deploy/hostinger/maintenance/pg_preflight.py",
        "e6e7b7ff3b1eb939fdbffd069ed1e77ed5a983dbf390abc5a453803b7548cfcd",
    ),
    (
        "deploy/hostinger/finance/native-database.py",
        "1d418244f20fd794186ddc79e4bbf297ce12c190fe18d8f8e286b1acca8d7262",
    ),
];

pub(crate) const NATIVE_COMPOSE_RETIREMENTS: &[(&str, &str)] = &[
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

pub(crate) const RETIRED_EDGE_MODULES: &[&str] = &[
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

pub(crate) const PDF_NOTICES: &str = "deploy/hostinger/licenses/DejaVu/";
pub(crate) const PDF_LICENSE_HASH: &str =
    "7a083b136e64d064794c3419751e5c7dd10d2f64c108fe5ba161eae5e5958a93";
pub(crate) const LEGACY_DELIVERY_ENTRYPOINTS: &[&str] = &[
    "deploy/hostinger/notification-mail/worker.py",
    "deploy/hostinger/notification-push/worker.mjs",
    "deploy/hostinger/company-course-webhook/worker.mjs",
];
pub(crate) const LEGACY_RELAY_INPUTS: &[&str] = &[
    "scripts/mail-relay.py",
    "deploy/hostinger/selfhost/migrate-mail-relay-env.mjs",
];

/// Stable, non-sensitive operator reason code matching `UpdateError` in `updater.py`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpdaterError(&'static str);

impl UpdaterError {
    pub(crate) const fn new(code: &'static str) -> Self {
        Self(code)
    }

    pub(crate) const fn code(&self) -> &'static str {
        self.0
    }
}

impl fmt::Display for UpdaterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for UpdaterError {}

impl From<&'static str> for UpdaterError {
    fn from(code: &'static str) -> Self {
        Self(code)
    }
}

/// Instance configuration and derived filesystem/network boundaries for the updater.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpdaterConfig {
    pub(crate) root: PathBuf,
    pub(crate) private_dir: PathBuf,
    pub(crate) control_dir: PathBuf,
    pub(crate) downloads_dir: PathBuf,
    pub(crate) source_dir: PathBuf,
    pub(crate) www_dir: PathBuf,
    pub(crate) state_file: PathBuf,
    pub(crate) lock_file: PathBuf,
    pub(crate) maintenance_flag: PathBuf,
    pub(crate) postgres_data_dir: PathBuf,
    pub(crate) selfhost_env_file: PathBuf,
    pub(crate) web_env_file: PathBuf,
    pub(crate) api_base_url: String,
    pub(crate) github_web_base_url: String,
    pub(crate) api_timeout: Duration,
    pub(crate) download_timeout: Duration,
}

impl UpdaterConfig {
    /// Build a configuration rooted at `DEFAULT_ROOT`.
    pub(crate) fn default_root() -> Result<Self, UpdaterError> {
        Self::from_root(Path::new(DEFAULT_ROOT))
    }

    /// Derive all instance paths from an explicit installation root.
    pub(crate) fn from_root(root: &Path) -> Result<Self, UpdaterError> {
        if root.as_os_str().is_empty()
            || root.to_string_lossy().contains('\0')
            || root
                .components()
                .any(|component| matches!(component, Component::ParentDir))
        {
            return Err(UpdaterError::new("invalid_updater_root"));
        }
        let abs_root =
            std::path::absolute(root).map_err(|_| UpdaterError::new("invalid_updater_root"))?;
        if abs_root
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        {
            return Err(UpdaterError::new("invalid_updater_root"));
        }

        let private_dir = abs_root.join("private");
        let control_dir = private_dir.join("updates");
        let downloads_dir = control_dir.join("downloads");
        let source_dir = abs_root.join("source");
        let www_dir = abs_root.join("www");
        let state_file = control_dir.join("state.json");
        let lock_file = control_dir.join("updater.lock");
        let maintenance_flag = www_dir.join("maintenance.enabled");
        let postgres_data_dir = abs_root.join("data").join("postgres");
        let selfhost_env_file = private_dir.join("selfhost.env");
        let web_env_file = private_dir.join("web.env");

        Ok(Self {
            root: abs_root,
            private_dir,
            control_dir,
            downloads_dir,
            source_dir,
            www_dir,
            state_file,
            lock_file,
            maintenance_flag,
            postgres_data_dir,
            selfhost_env_file,
            web_env_file,
            api_base_url: GITHUB_API_BASE.to_owned(),
            github_web_base_url: GITHUB_WEB_BASE.to_owned(),
            api_timeout: Duration::from_secs(GITHUB_API_TIMEOUT_SECS),
            download_timeout: Duration::from_secs(RELEASE_DOWNLOAD_TIMEOUT_SECS),
        })
    }

    /// Ensure the private control/downloads directories exist with strict ownership/mode checks.
    pub(crate) fn ensure_private_directory(&self, path: &Path) -> Result<(), UpdaterError> {
        ensure_private_directory(path)
    }

    /// Verify available free bytes on the filesystem containing `path`.
    pub(crate) fn check_disk_space(
        &self,
        path: &Path,
        required_bytes: u64,
        reason: &'static str,
    ) -> Result<u64, UpdaterError> {
        require_free_disk(path, required_bytes, reason)
    }

    /// Verify sufficient disk headroom before downloading a release archive.
    pub(crate) fn ensure_download_disk_headroom(&self) -> Result<u64, UpdaterError> {
        let required = MAX_ARCHIVE
            .checked_add(MIN_FREE)
            .ok_or_else(|| UpdaterError::new("insufficient_free_disk_for_release_download"))?;
        self.check_disk_space(
            &self.root,
            required,
            "insufficient_free_disk_for_release_download",
        )
    }

    /// Verify sufficient disk headroom on PGDATA before executing database migrations.
    pub(crate) fn ensure_migration_disk_headroom(
        &self,
        database_bytes: u64,
    ) -> Result<u64, UpdaterError> {
        let meta = fs::symlink_metadata(&self.postgres_data_dir)
            .map_err(|_| UpdaterError::new("unexpected_migration_data_directory"))?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(UpdaterError::new("unexpected_migration_data_directory"));
        }
        let required = MIN_FREE
            .checked_add(database_bytes)
            .ok_or_else(|| UpdaterError::new("insufficient_database_migration_headroom"))?;
        self.check_disk_space(
            &self.postgres_data_dir,
            required,
            "insufficient_database_migration_headroom",
        )
    }

    /// Read and validate `private/selfhost.env` as inert key-value data.
    pub(crate) fn read_selfhost_env(
        &self,
        unique_prefixes: &[&str],
    ) -> Result<BTreeMap<String, String>, UpdaterError> {
        read_environment_file(&self.selfhost_env_file, unique_prefixes)
    }

    /// Read and validate `private/web.env` as inert key-value data.
    pub(crate) fn read_web_env(
        &self,
        unique_prefixes: &[&str],
    ) -> Result<BTreeMap<String, String>, UpdaterError> {
        read_environment_file(&self.web_env_file, unique_prefixes)
    }
}

/// Return `true` when `s` is a lowercase 40-character hexadecimal Git SHA-1.
pub(crate) fn is_sha40(s: &str) -> bool {
    is_lower_hex(s, 40)
}

/// Return `true` when `s` is a lowercase 64-character hexadecimal SHA-256 digest.
pub(crate) fn is_sha256_hex(s: &str) -> bool {
    is_lower_hex(s, 64)
}

fn is_lower_hex(s: &str, expected_len: usize) -> bool {
    s.len() == expected_len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Validate a Docker image reference pinned by immutable `@sha256:<64-hex>` digest.
pub(crate) fn is_pinned_image(s: &str) -> bool {
    let Some((repo, digest)) = s.split_once("@sha256:") else {
        return false;
    };
    if !is_sha256_hex(digest) || repo.is_empty() || !repo.is_ascii() {
        return false;
    }
    let (name, tag) = match repo.rsplit_once(':') {
        Some((name, tag)) => (name, Some(tag)),
        None => (repo, None),
    };
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'/' | b'_' | b'-'))
    {
        return false;
    }
    tag.is_none_or(|t| {
        !t.is_empty()
            && t.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    })
}

/// Validate a Compose service identifier (`[a-z][a-z0-9-]*`).
pub(crate) fn is_valid_service_name(s: &str) -> bool {
    let mut bytes = s.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Validate a 14-digit timestamp migration version (`[0-9]{14}`).
pub(crate) fn is_valid_migration_version(s: &str) -> bool {
    s.len() == 14 && s.bytes().all(|b| b.is_ascii_digit())
}

/// Validate a lowercase snake-case migration name (`[a-z0-9_]+`).
pub(crate) fn is_valid_migration_name(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Verify that `tag` equals `cms-dev-<40-hex-commit>`.
pub(crate) fn is_valid_release_tag(tag: &str, commit: &str) -> bool {
    is_sha40(commit)
        && tag
            .strip_prefix(CMS_RELEASE_PREFIX)
            .is_some_and(|rest| rest == commit)
}

/// Lookup the reviewed expected digest for a native edge group name.
pub(crate) fn edge_group_digest(group: &str) -> Option<&'static str> {
    EDGE_GROUP_DIGESTS
        .iter()
        .find(|(name, _)| *name == group)
        .map(|(_, digest)| *digest)
}

/// Limit archive member paths to the known app tree; reject private paths and traversal.
pub(crate) fn allowed_release_path(name: &str) -> bool {
    let site = name.starts_with("site/");
    if !(site
        || name == "scripts/mail-relay.py"
        || name.starts_with("supabase/functions/")
        || name.starts_with("supabase/migrations/")
        || name.starts_with("deploy/hostinger/"))
    {
        return false;
    }
    if name.len() > MAX_RELEASE_PATH * 3
        || name.chars().count() > MAX_RELEASE_PATH
        || name.encode_utf16().count() > MAX_RELEASE_PATH
    {
        return false;
    }
    if name.bytes().any(|b| b == b'\\' || b == 0) {
        return false;
    }
    name.split('/').all(|part| {
        !matches!(
            part,
            "" | "." | ".." | "private" | ".local" | ".git" | "node_modules"
        ) && (!part.starts_with(".env") || (!site && part == ".env.example"))
    })
}

/// Validate that a `www/current` symlink target stays within `releases/<commit>`.
pub(crate) fn validate_previous_release_target(target: &str) -> Result<(), UpdaterError> {
    if target.is_empty()
        || target.starts_with('/')
        || target.contains(['\\', '\0'])
        || target
            .split('/')
            .any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(UpdaterError::new("unsafe_previous_release_target"));
    }
    let Some(commit) = target.strip_prefix("releases/") else {
        return Err(UpdaterError::new("unsafe_previous_release_target"));
    };
    if commit.contains('/') || !is_sha40(commit) {
        return Err(UpdaterError::new("unsafe_previous_release_target"));
    }
    Ok(())
}

/// Check that every existing ancestor directory of `path` is not a symlink.
pub(crate) fn has_no_symlink_ancestors(path: &Path) -> bool {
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

/// Enforce `0700` on a private target directory and reject symlinks at that target.
pub(crate) fn ensure_private_directory(path: &Path) -> Result<(), UpdaterError> {
    #[cfg(unix)]
    {
        let mut builder = DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder
            .create(path)
            .map_err(|_| UpdaterError::new("unsafe_private_directory"))?;
        let meta = fs::symlink_metadata(path)
            .map_err(|_| UpdaterError::new("unsafe_private_directory"))?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(UpdaterError::new("unsafe_private_directory"));
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|_| UpdaterError::new("unsafe_private_directory"))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        DirBuilder::new()
            .recursive(true)
            .create(path)
            .map_err(|_| UpdaterError::new("unsafe_private_directory"))?;
        let meta = fs::symlink_metadata(path)
            .map_err(|_| UpdaterError::new("unsafe_private_directory"))?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(UpdaterError::new("unsafe_private_directory"));
        }
        Ok(())
    }
}

/// Query free bytes available to non-privileged processes on the filesystem holding `path`.
#[cfg(unix)]
pub(crate) fn disk_free_bytes(path: &Path) -> Result<u64, UpdaterError> {
    let stats = statvfs(path).map_err(|_| UpdaterError::new("disk_space_check_failed"))?;
    Ok(u64::from(stats.f_bavail).saturating_mul(u64::from(stats.f_frsize)))
}

/// Fallback for non-Unix targets where POSIX `statvfs` is unavailable without unsafe FFI.
#[cfg(not(unix))]
pub(crate) fn disk_free_bytes(path: &Path) -> Result<u64, UpdaterError> {
    let _ = path;
    Err(UpdaterError::new("disk_space_check_unavailable"))
}

/// Verify `available >= required`, returning `reason` if insufficient.
pub(crate) fn validate_free_disk_bytes(
    available: u64,
    required: u64,
    reason: &'static str,
) -> Result<u64, UpdaterError> {
    if available < required {
        return Err(UpdaterError::new(reason));
    }
    Ok(available)
}

/// Check live filesystem free space against `required`.
pub(crate) fn require_free_disk(
    path: &Path,
    required: u64,
    reason: &'static str,
) -> Result<u64, UpdaterError> {
    let available = disk_free_bytes(path).map_err(|_| UpdaterError::new(reason))?;
    validate_free_disk_bytes(available, required, reason)
}

fn is_valid_env_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_uppercase()
        && bytes.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// Parse simple `KEY=VALUE` assignments as data without evaluating shell expressions.
pub(crate) fn parse_environment(
    raw: &str,
    unique_prefixes: &[&str],
) -> Result<BTreeMap<String, String>, UpdaterError> {
    let mut result = BTreeMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, raw_value)) = trimmed.split_once('=') else {
            return Err(UpdaterError::new("invalid_private_environment"));
        };
        if !is_valid_env_key(key) {
            return Err(UpdaterError::new("invalid_private_environment"));
        }
        if result.contains_key(key) && unique_prefixes.iter().any(|prefix| key.starts_with(prefix))
        {
            return Err(UpdaterError::new("duplicate_native_setting"));
        }
        let value_bytes = raw_value.as_bytes();
        let unquoted = if value_bytes.len() >= 2
            && value_bytes[0] == value_bytes[value_bytes.len() - 1]
            && matches!(value_bytes[0], b'"' | b'\'')
        {
            &raw_value[1..raw_value.len() - 1]
        } else {
            raw_value
        };
        if unquoted.chars().any(|ch| (ch as u32) < 32) {
            return Err(UpdaterError::new("invalid_private_environment"));
        }
        result.insert(key.to_owned(), unquoted.to_owned());
    }
    Ok(result)
}

/// Read and parse a private environment file safely without following symlinks.
pub(crate) fn read_environment_file(
    path: &Path,
    unique_prefixes: &[&str],
) -> Result<BTreeMap<String, String>, UpdaterError> {
    let meta =
        fs::symlink_metadata(path).map_err(|_| UpdaterError::new("invalid_private_environment"))?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_ENV_FILE_BYTES {
        return Err(UpdaterError::new("invalid_private_environment"));
    }

    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    opts.custom_flags(libc::O_NOFOLLOW);

    let file = opts
        .open(path)
        .map_err(|_| UpdaterError::new("invalid_private_environment"))?;
    let opened_meta = file
        .metadata()
        .map_err(|_| UpdaterError::new("invalid_private_environment"))?;
    if !opened_meta.is_file() || opened_meta.len() > MAX_ENV_FILE_BYTES {
        return Err(UpdaterError::new("invalid_private_environment"));
    }

    let mut contents = String::new();
    file.take(MAX_ENV_FILE_BYTES + 1)
        .read_to_string(&mut contents)
        .map_err(|_| UpdaterError::new("invalid_private_environment"))?;
    if contents.len() as u64 > MAX_ENV_FILE_BYTES {
        return Err(UpdaterError::new("invalid_private_environment"));
    }
    parse_environment(&contents, unique_prefixes)
}

/// Validate a URL against the strict HTTPS release allowlist (`SafeRedirect` parity).
pub(crate) fn validate_release_url(raw: &str) -> Result<Url, UpdaterError> {
    validate_url_with_hosts(raw, ALLOWED_REDIRECT_HOSTS, false)
}

/// Validate an exact GitHub release asset download URL for `tag_name` and `asset_name`.
pub(crate) fn validate_release_asset_url(
    raw: &str,
    tag_name: &str,
    asset_name: &str,
) -> Result<Url, UpdaterError> {
    let Some(commit) = tag_name.strip_prefix(CMS_RELEASE_PREFIX) else {
        return Err(UpdaterError::new("release_tag_identity_mismatch"));
    };
    if !is_sha40(commit) || asset_name.is_empty() || asset_name.contains(['/', '\\', '?']) {
        return Err(UpdaterError::new("missing_or_unsafe_release_asset"));
    }
    let expected =
        format!("{GITHUB_WEB_BASE}/{REPOSITORY}/releases/download/{tag_name}/{asset_name}");
    if raw != expected {
        return Err(UpdaterError::new("missing_or_unsafe_release_asset"));
    }
    validate_release_url(raw)
}

pub(crate) fn validate_url_with_hosts(
    raw: &str,
    allowed_hosts: &[&str],
    allow_loopback_http: bool,
) -> Result<Url, UpdaterError> {
    if raw.is_empty()
        || raw
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return Err(UpdaterError::new("unsafe_release_redirect"));
    }
    let parsed = Url::parse(raw).map_err(|_| UpdaterError::new("unsafe_release_redirect"))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(UpdaterError::new("unsafe_release_redirect"));
    }
    let Some(host) = parsed.host_str() else {
        return Err(UpdaterError::new("unsafe_release_redirect"));
    };
    match parsed.scheme() {
        "https" => {
            if !matches!(parsed.port(), None | Some(443)) {
                return Err(UpdaterError::new("unsafe_release_redirect"));
            }
        }
        "http" if allow_loopback_http && matches!(host, "127.0.0.1" | "localhost" | "[::1]") => {}
        _ => return Err(UpdaterError::new("unsafe_release_redirect")),
    }
    if !allowed_hosts
        .iter()
        .any(|allowed| host.eq_ignore_ascii_case(allowed))
    {
        return Err(UpdaterError::new("unsafe_release_redirect"));
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use tempfile::TempDir;

    #[test]
    fn constants_and_digests_are_well_formed() {
        assert_eq!(
            REPOSITORY,
            "Luminovia-Training-Consulting/Luminovia-Management-Tool"
        );
        assert_eq!(BRANCH, "main");
        assert_eq!(CMS_RELEASE_PREFIX, "cms-dev-");
        assert!(is_sha256_hex(MONITOR_LAUNCHER_HASH));
        assert!(is_sha256_hex(OLD_SUMMARY_HASH));
        assert!(is_sha256_hex(DATABASE_PROBES_SHA256));
        assert!(is_sha256_hex(SCHEDULE_QUERY_SHA256));
        assert!(is_sha256_hex(STORAGE_HISTORY_QUERY_SHA256));
        assert!(is_sha256_hex(UPDATER_PLAN_SHA256));
        assert!(is_sha256_hex(KVM_PREFIX_SHA256));
        assert!(is_sha256_hex(PDF_LICENSE_HASH));
        assert!(is_valid_migration_version(KVM_PREFIX_THROUGH));

        assert_eq!(EDGE_RUNTIME.len(), 8);
        assert_eq!(EDGE_GROUP_DIGESTS.len(), 13);
        let mut groups = BTreeSet::new();
        for (name, digest) in EDGE_GROUP_DIGESTS {
            assert!(groups.insert(*name), "duplicate edge group: {name}");
            assert!(is_sha256_hex(digest), "bad digest for {name}");
        }
        assert!(edge_group_digest("no_edge").is_some());
        assert!(edge_group_digest("unknown").is_none());

        assert_eq!(RETIRED_EDGE_MODULES.len(), 43);
        let retired_set: BTreeSet<_> = RETIRED_EDGE_MODULES.iter().copied().collect();
        assert_eq!(retired_set.len(), RETIRED_EDGE_MODULES.len());

        assert_eq!(NATIVE_COMPOSE_RETIREMENTS.len(), 4);
        for (path, digest) in NATIVE_COMPOSE_RETIREMENTS {
            assert!(allowed_release_path(path), "unallowed path: {path}");
            assert!(is_sha256_hex(digest), "bad digest for {path}");
        }

        assert_eq!(RETIRED_DATABASE_HELPERS.len(), 2);
        for (path, digest) in RETIRED_DATABASE_HELPERS {
            assert!(allowed_release_path(path), "unallowed path: {path}");
            assert!(is_sha256_hex(digest), "bad digest for {path}");
        }
    }

    #[test]
    fn updater_config_derives_expected_paths() {
        let temp = TempDir::new().unwrap();
        let cfg = UpdaterConfig::from_root(temp.path()).unwrap();
        assert!(cfg.root.is_absolute());
        assert_eq!(cfg.private_dir, cfg.root.join("private"));
        assert_eq!(cfg.control_dir, cfg.root.join("private").join("updates"));
        assert_eq!(
            cfg.downloads_dir,
            cfg.root.join("private").join("updates").join("downloads")
        );
        assert_eq!(cfg.source_dir, cfg.root.join("source"));
        assert_eq!(cfg.www_dir, cfg.root.join("www"));
        assert_eq!(cfg.state_file, cfg.control_dir.join("state.json"));
        assert_eq!(cfg.lock_file, cfg.control_dir.join("updater.lock"));
        assert_eq!(
            cfg.maintenance_flag,
            cfg.www_dir.join("maintenance.enabled")
        );
        assert_eq!(
            cfg.postgres_data_dir,
            cfg.root.join("data").join("postgres")
        );
        assert_eq!(cfg.api_base_url, GITHUB_API_BASE);
        assert_eq!(cfg.github_web_base_url, GITHUB_WEB_BASE);
        assert_eq!(
            cfg.api_timeout,
            Duration::from_secs(GITHUB_API_TIMEOUT_SECS)
        );
        assert_eq!(
            cfg.download_timeout,
            Duration::from_secs(RELEASE_DOWNLOAD_TIMEOUT_SECS)
        );

        assert_eq!(
            UpdaterConfig::from_root(Path::new("")).unwrap_err(),
            UpdaterError::new("invalid_updater_root")
        );
        assert_eq!(
            UpdaterConfig::from_root(Path::new("relative/../escape")).unwrap_err(),
            UpdaterError::new("invalid_updater_root")
        );
    }

    #[test]
    fn release_path_validation_matches_boundary_policy() {
        for ok in [
            "site/index.html",
            "deploy/hostinger/compose.yml",
            "deploy/hostinger/.env.example",
            "supabase/functions/files/index.ts",
            "supabase/migrations/20261213161000_example.sql",
            "scripts/mail-relay.py",
        ] {
            assert!(allowed_release_path(ok), "expected allowed: {ok}");
        }

        for bad in [
            "",
            "/site/index.html",
            "site/",
            "site//index.html",
            "site/./index.html",
            "site/../secret",
            "site/a\\b",
            "site/a\0b",
            "site/.env.example",
            "site/.env.production",
            "deploy/hostinger/.env",
            "deploy/hostinger/.env.local",
            "deploy/hostinger/.git/config",
            "deploy/hostinger/.local/state",
            "site/private/secret.txt",
            "site/node_modules/pkg/index.js",
            "scripts/mail-relay.py/extra",
            "scripts/other.py",
            "backend/src/main.rs",
        ] {
            assert!(!allowed_release_path(bad), "expected rejected: {bad}");
        }

        let exact = format!("site/{}", "甲".repeat(MAX_RELEASE_PATH - 5));
        assert!(allowed_release_path(&exact));
        let too_long = format!("site/{}", "😀".repeat((MAX_RELEASE_PATH - 5) / 2 + 1));
        assert!(!allowed_release_path(&too_long));
    }

    #[test]
    fn private_directory_and_disk_helpers_enforce_invariants() {
        let temp = TempDir::new().unwrap();
        let priv_dir = temp.path().join("private").join("updates");
        ensure_private_directory(&priv_dir).unwrap();
        assert!(priv_dir.is_dir());
        assert!(has_no_symlink_ancestors(&priv_dir));

        #[cfg(unix)]
        {
            let mode = fs::symlink_metadata(&priv_dir)
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o700);
            let free = disk_free_bytes(&priv_dir).unwrap();
            assert!(free > 0);
        }

        assert_eq!(
            validate_free_disk_bytes(100, 100, "insufficient_free_disk_for_release_download"),
            Ok(100)
        );
        assert_eq!(
            validate_free_disk_bytes(99, 100, "insufficient_free_disk_for_release_download"),
            Err(UpdaterError::new(
                "insufficient_free_disk_for_release_download"
            ))
        );
    }

    #[test]
    fn environment_parser_rejects_shell_syntax_control_chars_and_duplicates() {
        let parsed = parse_environment(
            "# comment\n\nPORTAL_RUST_RUNTIME=\"1\"\nSIMPLE='abc'\nRAW=plain=with=equals\n",
            &["PORTAL_RUST_CHECKPOINT_SHA256"],
        )
        .unwrap();
        assert_eq!(
            parsed.get("PORTAL_RUST_RUNTIME").map(String::as_str),
            Some("1")
        );
        assert_eq!(parsed.get("SIMPLE").map(String::as_str), Some("abc"));
        assert_eq!(
            parsed.get("RAW").map(String::as_str),
            Some("plain=with=equals")
        );

        for invalid in [
            "lower=1",
            "1BAD=1",
            "NO_EQUALS",
            "KEY=val\x07",
            "KEY=\"val\x1b\"",
        ] {
            assert_eq!(
                parse_environment(invalid, &[]),
                Err(UpdaterError::new("invalid_private_environment")),
                "input={invalid:?}"
            );
        }

        assert_eq!(
            parse_environment(
                "PORTAL_RUST_DB_GUARD_SHA256=aaa\nPORTAL_RUST_DB_GUARD_SHA256=bbb\n",
                &["PORTAL_RUST_DB_GUARD_SHA256"],
            ),
            Err(UpdaterError::new("duplicate_native_setting"))
        );

        let temp = TempDir::new().unwrap();
        let env_path = temp.path().join("selfhost.env");
        fs::write(&env_path, "PORTAL_RUST_RUNTIME=1\n").unwrap();
        let loaded = read_environment_file(&env_path, &[]).unwrap();
        assert_eq!(
            loaded.get("PORTAL_RUST_RUNTIME").map(String::as_str),
            Some("1")
        );
    }

    #[test]
    fn sha_image_and_url_validators_accept_valid_and_reject_malformed() {
        let sha = "a".repeat(40);
        let hash = "0".repeat(64);
        assert!(is_sha40(&sha));
        assert!(!is_sha40(&"A".repeat(40)));
        assert!(!is_sha40(&"a".repeat(39)));
        assert!(is_sha256_hex(&hash));
        assert!(!is_sha256_hex(&"G".repeat(64)));

        assert!(is_pinned_image(&format!(
            "supabase/gotrue:v2.170.0@sha256:{hash}"
        )));
        assert!(is_pinned_image(&format!("ghcr.io/org/app@sha256:{hash}")));
        assert!(!is_pinned_image("supabase/gotrue:v2.170.0"));
        assert!(!is_pinned_image(&format!(
            "localhost:5000/app:v1@sha256:{hash}"
        )));
        assert!(!is_pinned_image(&format!("app@sha256:{}", "A".repeat(64))));

        assert!(is_valid_service_name("api-gw"));
        assert!(!is_valid_service_name("1svc"));
        assert!(!is_valid_service_name("Api"));
        assert!(is_valid_migration_version("20261213161000"));
        assert!(!is_valid_migration_version("2026121316100"));
        assert!(is_valid_migration_name("initial_schema_v2"));
        assert!(!is_valid_migration_name("Bad-Name"));

        let tag = format!("{CMS_RELEASE_PREFIX}{sha}");
        assert!(is_valid_release_tag(&tag, &sha));
        assert!(!is_valid_release_tag(&tag, &"b".repeat(40)));
        assert!(validate_previous_release_target(&format!("releases/{sha}")).is_ok());
        assert!(validate_previous_release_target("/releases/abc").is_err());
        assert!(validate_previous_release_target("releases/../abc").is_err());

        assert!(
            validate_release_url(
                "https://objects.githubusercontent.com/github-production-release-asset/123"
            )
            .is_ok()
        );
        assert!(
            validate_release_url("https://release-assets.githubusercontent.com:443/asset").is_ok()
        );
        for bad_url in [
            "http://github.com/org/repo",
            "https://user@github.com/org/repo",
            "https://user:pass@github.com/org/repo",
            "https://github.com:8443/org/repo",
            "https://evil.example.com/cms-release.tar.gz",
            "https://api.github.com/\n",
        ] {
            assert_eq!(
                validate_release_url(bad_url),
                Err(UpdaterError::new("unsafe_release_redirect")),
                "url={bad_url:?}"
            );
        }

        let good_asset = format!(
            "https://github.com/{REPOSITORY}/releases/download/{tag}/{RELEASE_ASSET_ARCHIVE}"
        );
        assert!(validate_release_asset_url(&good_asset, &tag, RELEASE_ASSET_ARCHIVE).is_ok());
        assert!(
            validate_release_asset_url(
                "https://evil.example.com/cms-release.tar.gz",
                &tag,
                RELEASE_ASSET_ARCHIVE,
            )
            .is_err()
        );
    }
}
