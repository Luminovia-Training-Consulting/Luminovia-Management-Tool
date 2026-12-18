//! Build a verifiable CMS development release from one tracked commit.
//!
//! Pure-Rust replacement for `deploy/hostinger/updates/package.mjs`: validates
//! allowed UTF-16-bounded paths, exact file/migration hashes, public build
//! values, pinned images, credentials, and worker license/provenance contracts;
//! creates a deterministic `.tar.gz` archive over `flate2::write::GzEncoder` and
//! publishes the archive and manifest exclusively.

use super::config::{is_lower_hex as is_hex, is_native_binary_path, release_paths, sha256_hex};
use base64::{
    Engine as _,
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
};
use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
};

#[cfg(unix)]
use rustix::{
    fs::{AtFlags, Mode, OFlags, linkat, mkdirat, open, openat, statat, unlinkat},
    process::geteuid,
};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

// Shared module with sibling maintenance binaries; not all items are used here.
#[allow(dead_code)]
#[path = "../common/database_mounts.rs"]
mod database_mounts;
#[path = "../common/edge_inputs.rs"]
mod edge_inputs;
#[cfg(test)]
pub(super) fn edge_input_groups() -> &'static [(&'static str, &'static [&'static str])] {
    edge_inputs::GROUPS
}
// Shared module with sibling maintenance binaries; not all items are used here.
#[allow(dead_code)]
#[path = "../common/native_inputs.rs"]
mod native_inputs;
// Shared module with sibling maintenance binaries; not all items are used here.
#[allow(dead_code)]
#[path = "../common/retired_inputs.rs"]
mod retired_inputs;
#[path = "../common/storage_pin.rs"]
mod storage_pin;

const REPOSITORY: &str = "Luminovia-Training-Consulting/Luminovia-Management-Tool";
const BRANCH: &str = "main";
const API_URL: &str = "https://cms.luminovia.org/backend";
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 512 * 1024 * 1024;
const MAX_NATIVE_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
const PG_PROOF: &str = "deploy/hostinger/selfhost/postgres-candidate-proof.json";
const DATABASE_ROOT: &str = "deploy/hostinger/supabase/upstream/volumes/db/";
const COMPOSE_TOOL: &str = "scripts/revamp/migration-history";
const WEB_COMPOSE: &str = "deploy/hostinger/compose.yml";
const COMPOSE_FILE: &str = "deploy/hostinger/selfhost/compose.yml";
const RESET_PLAN_PATH: &str = "deploy/hostinger/reset-queries.json";
const RESET_PLAN_HASH: &str = "ee16124c62bc1dbcf6f3a5419565efe3af6ac1059ba21ceab8100336c51d55c2";
const PLAN_PATH: &str = "deploy/hostinger/backups/database-queries.json";
const PLAN_HASH: &str = "504bfdedcc30464ade763cb6e68768cdb36237bec30ccd08df810b806551f87f";
const RUST_TOOLCHAIN: &str = "1.100.1";
const RUST_TARGET: &str = "x86_64-unknown-linux-gnu";

const ARCHIVE_PATH: &str = "supabase/migration-history.gz";
const BASELINE_BUILD: &str = "d9d0bed6";
const ARCHIVE_SHA256: &str = "afdb96f29ec8011e1768913fc642983dc3828f56da44d0c51ce3254e98f48e3f";
const CHECKOUT_PAYLOAD_SHA256: &str =
    "d4d4ad2f3864f30503f37fcf3b2bb615d13424711d578f2344da18103c4fdea3";
const INVENTORY_SHA256: &str = "0fb36a6501960888456504782d5cae634b06ce7127e0a1099ab7e91bbe2c3f3b";
const CHECKOUT_MAX_GZIP: u64 = 4 * 1024 * 1024;
const CHECKOUT_MAX_PAYLOAD: usize = 10 * 1024 * 1024;
const MIGRATION_HEADER: &str = "luminovia-migrations-v1\nversion\tfilename\tsize\tsha256\n";
const MAX_MIGRATION_MANIFEST: usize = 2 * 1024 * 1024;
const MAX_BOOTSTRAP_SCRIPT_BYTES: u64 = 64 * 1024;
const HTTP_ECE_LICENSE_HASH: &str =
    "717363ac0c7f0883042868db171cfed1f4b423119249eac9bce5131291017ea8";

const CONTRACTS_ACCOUNTS_JSON: &str = include_str!("../../contracts/accounts.json");
const CONTRACTS_PORTAL_JSON: &str = include_str!("../../contracts/portal.json");

const BUILD_PUSH: &str = r#"
import {rolldown} from 'rolldown';
const bundle=await rolldown({input:'scripts/notification-push-worker.mjs',preserveEntrySignatures:'strict',platform:'node',external:id=>id.startsWith('node:'),plugins:[{name:'luminovia-no-proxy',resolveId(id){if(id==='https-proxy-agent')return '\0luminovia-no-proxy';},load(id){if(id==='\0luminovia-no-proxy')return 'export class HttpsProxyAgent { constructor() { throw new Error("Proxy support is disabled in the finite Luminovia worker"); } }';}}]});
try{const result=await bundle.generate({format:'esm',codeSplitting:false,comments:false,legalComments:'none'});if(result.output.length!==1||result.output[0].type!=='chunk')throw new Error('single_worker_chunk_required');const chunk=result.output[0];process.stdout.write(JSON.stringify({code:chunk.code,exports:chunk.exports,modules:Object.keys(chunk.modules),imports:chunk.imports,dynamicImports:chunk.dynamicImports}));}finally{await bundle.close();}
"#;

#[derive(Debug, Clone, Default)]
struct PublicConfig {
    api_url: Option<String>,
    publishable_key: Option<String>,
}

#[derive(Debug, Clone)]
struct ReleaseOptions {
    source_root: PathBuf,
    output_directory: PathBuf,
    commit: Option<String>,
    installed_baseline: Option<String>,
    public_config: PublicConfig,
    forbidden_values: Vec<String>,
    verify_git: bool,
    #[cfg(test)]
    hooks: Option<TestHooks>,
}

impl Default for ReleaseOptions {
    fn default() -> Self {
        Self {
            source_root: PathBuf::from("."),
            output_directory: PathBuf::new(),
            commit: None,
            installed_baseline: None,
            public_config: PublicConfig::default(),
            forbidden_values: Vec::new(),
            verify_git: true,
            #[cfg(test)]
            hooks: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct PublicBuild {
    api_url: String,
    publishable_key_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct ManifestFile {
    path: String,
    sha256: String,
    size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct ManifestMigration {
    version: String,
    path: String,
    sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct InstalledMigrationPrefix {
    count: u64,
    through: String,
    sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ReleaseManifest {
    schema_version: u64,
    repository: String,
    branch: String,
    commit: String,
    archive_sha256: String,
    site_entry: String,
    public_build: PublicBuild,
    files: Vec<ManifestFile>,
    migrations: Vec<ManifestMigration>,
    #[serde(skip_serializing_if = "Option::is_none")]
    installed_migration_prefix: Option<InstalledMigrationPrefix>,
    runtime: Value,
}

// Fields are asserted in unit tests while CLI `run_package` discards the value.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug)]
struct ReleaseResult {
    archive_path: PathBuf,
    manifest_path: PathBuf,
    manifest: ReleaseManifest,
}

#[derive(Debug, Clone, Default)]
struct Switches {
    storage_only: bool,
    lti_ingress: bool,
    lti_full_ingress: bool,
    documents_ingress: bool,
    uploads_ingress: bool,
    branding_ingress: bool,
    invite_ingress: bool,
    account_invites_ingress: bool,
    account_create_ingress: bool,
    entry_worker: bool,
    deletions_ingress: bool,
    removal_worker: bool,
    removal_account: bool,
    delivery_only: bool,
    no_edge: bool,
    native_compose: bool,
}

impl Switches {
    fn from_env() -> Result<(Self, bool), String> {
        let rust = env::var("PORTAL_RUST_PACKAGE").ok().as_deref() == Some("1");
        let storage_only = match env::var("PORTAL_RUST_STORAGE_ONLY").ok().as_deref() {
            None | Some("0") => false,
            Some("1") => true,
            Some(_) => return Err("Invalid PORTAL_RUST_STORAGE_ONLY value.".to_owned()),
        };
        let mut s = Self {
            storage_only,
            ..Self::default()
        };
        let flags: [(&str, &mut bool); 15] = [
            ("LTI_INGRESS", &mut s.lti_ingress),
            ("LTI_FULL_INGRESS", &mut s.lti_full_ingress),
            ("DOCUMENTS_INGRESS", &mut s.documents_ingress),
            ("UPLOADS_INGRESS", &mut s.uploads_ingress),
            ("BRANDING_INGRESS", &mut s.branding_ingress),
            ("INVITE_INGRESS", &mut s.invite_ingress),
            ("ACCOUNT_INVITES_INGRESS", &mut s.account_invites_ingress),
            ("ACCOUNT_CREATE_INGRESS", &mut s.account_create_ingress),
            ("ENTRY_WORKER", &mut s.entry_worker),
            ("DELETIONS_INGRESS", &mut s.deletions_ingress),
            ("REMOVAL_WORKER", &mut s.removal_worker),
            ("REMOVAL_ACCOUNT", &mut s.removal_account),
            ("DELIVERY_ONLY", &mut s.delivery_only),
            ("NO_EDGE", &mut s.no_edge),
            ("NATIVE_COMPOSE", &mut s.native_compose),
        ];
        for (suffix, slot) in flags {
            let name = format!("PORTAL_RUST_{suffix}");
            match env::var(&name).ok().as_deref() {
                None | Some("0") => *slot = false,
                Some("1") => *slot = true,
                Some(_) => return Err(format!("{name} must be 0 or 1.")),
            }
        }
        Ok((s, rust))
    }

    fn to_json(&self) -> Value {
        json!({
            "STORAGE_ONLY": self.storage_only,
            "LTI_INGRESS": self.lti_ingress,
            "LTI_FULL_INGRESS": self.lti_full_ingress,
            "DOCUMENTS_INGRESS": self.documents_ingress,
            "UPLOADS_INGRESS": self.uploads_ingress,
            "BRANDING_INGRESS": self.branding_ingress,
            "INVITE_INGRESS": self.invite_ingress,
            "ACCOUNT_INVITES_INGRESS": self.account_invites_ingress,
            "ACCOUNT_CREATE_INGRESS": self.account_create_ingress,
            "ENTRY_WORKER": self.entry_worker,
            "DELETIONS_INGRESS": self.deletions_ingress,
            "REMOVAL_WORKER": self.removal_worker,
            "REMOVAL_ACCOUNT": self.removal_account,
            "DELIVERY_ONLY": self.delivery_only,
            "NO_EDGE": self.no_edge,
            "NATIVE_COMPOSE": self.native_compose,
        })
    }

    fn validate_profile(&self, profile: &str, delivery_only: Option<bool>) -> Result<(), String> {
        let expected = match (
            self.storage_only,
            self.delivery_only,
            self.no_edge,
            self.native_compose,
        ) {
            (false, false, false, false) => "mixed",
            (true, _, false, false) if delivery_only == Some(self.delivery_only) => "storage-edge",
            (true, true, true, false) => "4",
            (true, true, true, true) => "5",
            _ => return Err("invalid native package switches".to_owned()),
        };
        if profile != expected {
            return Err("runtime profile disagrees with native package switches".to_owned());
        }
        for (enabled, ready, message) in [
            (
                self.lti_full_ingress,
                self.lti_ingress && self.storage_only,
                "Native LTI full ingress requires LTI ingress and storage-only mode.",
            ),
            (
                self.documents_ingress,
                self.storage_only,
                "Native documents ingress requires storage-only mode.",
            ),
            (
                self.branding_ingress,
                self.documents_ingress && self.uploads_ingress,
                "Native branding ingress requires documents and uploads.",
            ),
            (
                self.account_invites_ingress,
                self.invite_ingress && self.storage_only,
                "Native account invitation ingress requires invite ingress and storage-only mode.",
            ),
            (
                self.account_create_ingress,
                self.account_invites_ingress && self.entry_worker,
                "Native account creation ingress requires account invitation ingress and the entry worker.",
            ),
            (
                self.deletions_ingress,
                self.storage_only && self.removal_worker && self.removal_account,
                "Native deletions ingress requires storage-only mode, the removal worker and removal account support.",
            ),
        ] {
            if enabled && !ready {
                return Err(message.to_owned());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
type WorkerArtifactsHook = std::sync::Arc<
    dyn Fn(&Path, Option<&BTreeSet<String>>) -> Result<BTreeMap<String, Vec<u8>>, String>
        + Send
        + Sync,
>;
#[cfg(test)]
type BytesHook = std::sync::Arc<dyn Fn() -> Result<Vec<u8>, String> + Send + Sync>;
#[cfg(test)]
type StepHook = std::sync::Arc<dyn Fn() -> Result<(), String> + Send + Sync>;
#[cfg(test)]
type PathHook = std::sync::Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;
#[cfg(test)]
type PathHookRef<'a> = &'a dyn Fn(&Path) -> Result<(), String>;

#[cfg(test)]
#[derive(Clone, Default)]
struct TestHooks {
    worker_artifacts: Option<WorkerArtifactsHook>,
    capture_plan: Option<BytesHook>,
    reset_plan: Option<BytesHook>,
    after_output_stat: Option<StepHook>,
    after_stage_create: Option<StepHook>,
    before_archive_digest: Option<StepHook>,
    before_staged_manifest_write: Option<StepHook>,
    before_link_archive: Option<StepHook>,
    before_link_manifest: Option<StepHook>,
    after_output_sync: Option<StepHook>,
    on_worker_input_stat: Option<PathHook>,
}

#[cfg(test)]
impl std::fmt::Debug for TestHooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TestHooks").finish_non_exhaustive()
    }
}

/// CLI entry point mirroring `deploy/hostinger/updates/package.mjs`.
pub(super) fn run_package(args: &[OsString]) -> Result<(), String> {
    if !args.len().is_multiple_of(2) {
        return Err("Arguments require explicit values.".to_owned());
    }
    let mut commit: Option<String> = None;
    let mut output: Option<PathBuf> = None;
    let mut source_root: Option<PathBuf> = None;

    for [flag_os, val] in args.as_chunks::<2>().0 {
        let flag = flag_os
            .to_str()
            .ok_or_else(|| "Unknown or repeated release argument.".to_owned())?;
        match flag {
            "--commit" if commit.is_none() => {
                commit = Some(
                    val.to_str()
                        .ok_or("Expected an exact lowercase 40-character source commit.")?
                        .to_owned(),
                );
            }
            "--output" if output.is_none() => {
                output = Some(PathBuf::from(val));
            }
            "--source-root" if source_root.is_none() => {
                source_root = Some(PathBuf::from(val));
            }
            _ => return Err("Unknown or repeated release argument.".to_owned()),
        }
    }

    let output_directory =
        output.ok_or_else(|| "A release output directory is required.".to_owned())?;

    let installed_baseline = env::var("PORTAL_KVM_BASELINE")
        .ok()
        .filter(|s| !s.is_empty());

    let excluded = [
        "SUPABASE_SERVICE_ROLE_KEY",
        "SUPABASE_SECRET_KEY",
        "POSTGRES_PASSWORD",
        "JWT_SECRET",
        "SMTP_PASS",
        "PORTAL_NOTIFICATION_SMTP_PASSWORD",
        "PORTAL_NOTIFICATION_SERVICE_KEY",
        "PORTAL_PUSH_SERVICE_KEY",
        "PORTAL_PUSH_VAPID_PRIVATE_KEY",
    ]
    .into_iter()
    .filter_map(|key| env::var(key).ok().filter(|v| !v.is_empty()))
    .collect();

    let options = ReleaseOptions {
        source_root: source_root.unwrap_or_else(|| PathBuf::from(".")),
        output_directory,
        commit,
        installed_baseline,
        public_config: PublicConfig {
            api_url: env::var("VITE_SUPABASE_URL").ok(),
            publishable_key: env::var("VITE_SUPABASE_PUBLISHABLE_KEY").ok(),
        },
        forbidden_values: excluded,
        verify_git: true,
        #[cfg(test)]
        hooks: None,
    };

    create_release(options)?;
    println!(
        "Created immutable CMS release archive and hash manifest; no credential values printed."
    );
    Ok(())
}

#[cfg(all(unix, target_os = "linux", target_arch = "x86_64"))]
fn git_blob_oid(data: &[u8]) -> String {
    use sha1::Digest as _;
    let mut hasher = sha1::Sha1::new();
    hasher.update(format!("blob {}\0", data.len()).as_bytes());
    hasher.update(data);
    format!("{:x}", hasher.finalize())
}

fn random_hex(bytes_len: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes_len];
    getrandom::fill(&mut buf).map_err(|_| "Random entropy source unavailable.".to_owned())?;
    let mut out = String::with_capacity(bytes_len * 2);
    for b in buf {
        out.push_str(&format!("{b:02x}"));
    }
    Ok(out)
}

/// Limit archive paths to the fixed app allowlist with UTF-16 code-unit bounds.
fn safe_path_profile(name: &str, strict_native: bool) -> Result<(), String> {
    if name.is_empty()
        || name.len() > release_paths::MAX_PATH * 3
        || name.encode_utf16().count() > release_paths::MAX_PATH
        || name.contains('\\')
        || name.bytes().any(|b| b <= 32 || b == 127)
        || name.starts_with('/')
        || name.split('/').any(|part| {
            matches!(
                part,
                "" | "." | ".." | "private" | ".local" | ".git" | "node_modules"
            ) || part.starts_with(".env")
        })
    {
        return Err("Unsafe release path.".to_owned());
    }
    let in_allowlist = if strict_native {
        release_paths::allowed::<true>(name)
    } else {
        release_paths::allowed::<false>(name)
    };
    if !in_allowlist {
        return Err("Release path is outside the application allowlist.".to_owned());
    }
    Ok(())
}

fn safe_path(name: &str) -> Result<(), String> {
    safe_path_profile(name, false)
}

#[derive(Debug, Clone, Copy)]
struct FileMeta {
    size: u64,
    executable: bool,
}

fn is_executable_meta(meta: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        meta.mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

/// Verify no path component from `source_root` to `path` is a symbolic link
/// and require a regular file within `MAX_FILE_BYTES`.
fn plain_file(path: &Path, source_root: &Path) -> Result<FileMeta, String> {
    let rel = path
        .strip_prefix(source_root)
        .map_err(|_| "Source path escapes the checkout.".to_owned())?;
    let mut current = source_root.to_path_buf();
    for component in rel.components() {
        match component {
            Component::Normal(part) => {
                current.push(part);
                let meta = fs::symlink_metadata(&current)
                    .map_err(|e| format!("Invalid release file: {e}"))?;
                if meta.file_type().is_symlink() {
                    return Err("Release source contains a symbolic link.".to_owned());
                }
            }
            Component::CurDir => {}
            _ => return Err("Source path escapes the checkout.".to_owned()),
        }
    }
    let info = fs::symlink_metadata(path).map_err(|e| format!("Invalid release file: {e}"))?;
    if !info.is_file() || info.len() > MAX_FILE_BYTES {
        return Err("Invalid release file.".to_owned());
    }
    Ok(FileMeta {
        size: info.len(),
        executable: is_executable_meta(&info),
    })
}

/// Open a worker input once without following links or blocking on FIFOs,
/// read bounded bytes, and reject concurrent size or timestamp changes.
fn read_worker_input(
    path: &Path,
    #[cfg(test)] on_stat: Option<PathHookRef<'_>>,
) -> Result<Vec<u8>, String> {
    #[cfg(unix)]
    {
        let fd = open(
            path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|e| format!("Failed to open worker input: {e}"))?;
        let mut file = File::from(fd);
        let before = file
            .metadata()
            .map_err(|_| "Worker input must be a bounded regular file.".to_owned())?;
        if !before.is_file() || before.len() > MAX_FILE_BYTES {
            return Err("Worker input must be a bounded regular file.".to_owned());
        }
        #[cfg(test)]
        if let Some(hook) = on_stat {
            hook(path)?;
        }
        let size = before.len() as usize;
        let mut bytes = Vec::with_capacity(size);
        (&mut file)
            .take(before.len() + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Worker input changed while reading.".to_owned())?;
        let after = file
            .metadata()
            .map_err(|_| "Worker input changed while reading.".to_owned())?;
        if bytes.len() != size
            || after.len() != before.len()
            || after.mtime() != before.mtime()
            || after.mtime_nsec() != before.mtime_nsec()
            || after.ctime() != before.ctime()
            || after.ctime_nsec() != before.ctime_nsec()
        {
            return Err("Worker input changed while reading.".to_owned());
        }
        Ok(bytes)
    }
    #[cfg(not(unix))]
    {
        let meta = fs::symlink_metadata(path)
            .map_err(|_| "Worker input must be a bounded regular file.".to_owned())?;
        if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_FILE_BYTES {
            return Err("Worker input must be a bounded regular file.".to_owned());
        }
        let mut file = File::open(path).map_err(|_| "Failed to open worker input.".to_owned())?;
        let before = file
            .metadata()
            .map_err(|_| "Worker input must be a bounded regular file.".to_owned())?;
        if !before.is_file() || before.len() > MAX_FILE_BYTES {
            return Err("Worker input must be a bounded regular file.".to_owned());
        }
        #[cfg(test)]
        if let Some(hook) = on_stat {
            hook(path)?;
        }
        let size = before.len() as usize;
        let mut bytes = Vec::with_capacity(size);
        (&mut file)
            .take(before.len() + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Worker input changed while reading.".to_owned())?;
        let after = file
            .metadata()
            .map_err(|_| "Worker input changed while reading.".to_owned())?;
        if bytes.len() != size
            || after.len() != before.len()
            || after.modified().ok() != before.modified().ok()
        {
            return Err("Worker input changed while reading.".to_owned());
        }
        Ok(bytes)
    }
}

fn ensure_no_symlink_dir(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let mut current = root.to_path_buf();
    let root_meta = fs::symlink_metadata(&current)
        .map_err(|_| "Required release source directory is missing.".to_owned())?;
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err("Release source directory is a symbolic link.".to_owned());
    }
    if rel.is_empty() {
        return Ok(current);
    }
    for part in rel.trim_end_matches('/').split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err("Unsafe release path.".to_owned());
        }
        current.push(part);
        let meta = fs::symlink_metadata(&current)
            .map_err(|_| "Required release source directory is missing.".to_owned())?;
        if meta.file_type().is_symlink() {
            return Err("Release source directory is a symbolic link.".to_owned());
        }
        if !meta.is_dir() {
            return Err("Required release source directory is missing.".to_owned());
        }
    }
    Ok(current)
}

/// Collect only allowed files from an approved source tree and reject duplicates.
fn collect_tree(
    source_root: &Path,
    source_directory: &str,
    target_directory: &str,
    collected: &mut BTreeMap<String, PathBuf>,
) -> Result<(), String> {
    let directory = source_root.join(source_directory);
    let meta = match fs::symlink_metadata(&directory) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err("Required release source directory is missing.".to_owned());
        }
        Err(e) => return Err(format!("Invalid release directory: {e}")),
    };
    if meta.file_type().is_symlink() {
        return Err("Release source directory is a symbolic link.".to_owned());
    }
    if !meta.is_dir() {
        return Err("Required release source directory is missing.".to_owned());
    }

    fn visit(
        source_root: &Path,
        target_directory: &str,
        dir: &Path,
        suffix: &str,
        collected: &mut BTreeMap<String, PathBuf>,
    ) -> Result<(), String> {
        let mut items = fs::read_dir(dir)
            .map_err(|e| format!("Cannot read release directory: {e}"))?
            .collect::<io::Result<Vec<_>>>()
            .map_err(|e| format!("Cannot read release directory: {e}"))?;
        items.sort_by_key(|entry| entry.file_name());
        for entry in items {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "Unsafe release path.".to_owned())?;
            let path = entry.path();
            let info =
                fs::symlink_metadata(&path).map_err(|e| format!("Invalid release file: {e}"))?;
            if info.file_type().is_symlink() {
                return Err("Release source contains a symbolic link.".to_owned());
            }
            let next_suffix = if suffix.is_empty() {
                name
            } else {
                format!("{suffix}/{name}")
            };
            if info.is_dir() {
                visit(
                    source_root,
                    target_directory,
                    &path,
                    &next_suffix,
                    collected,
                )?;
            } else {
                let target = format!("{target_directory}/{next_suffix}");
                safe_path(&target)?;
                plain_file(&path, source_root)?;
                if collected.contains_key(&target) {
                    return Err("Duplicate release path.".to_owned());
                }
                collected.insert(target, path);
            }
        }
        Ok(())
    }

    visit(source_root, target_directory, &directory, "", collected)
}

/// Minify a valid JSON value substring while preserving exact object key order.
fn minify_json_slice(raw: &str) -> Result<String, String> {
    let mut out = String::with_capacity(raw.len());
    let mut in_string = false;
    let mut escaped = false;
    for ch in raw.chars() {
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else if ch == '"' {
            in_string = true;
            out.push(ch);
        } else if !ch.is_ascii_whitespace() {
            out.push(ch);
        }
    }
    if in_string {
        return Err("Invalid JSON string.".to_owned());
    }
    Ok(out)
}

/// Extract a top-level field's raw JSON value slice from a JSON object string,
/// minified while preserving exact key order.
fn extract_json_field_raw(raw: &str, target_key: &str) -> Result<Option<String>, String> {
    let bytes = raw.as_bytes();
    let mut i = 0;
    let skip_ws = |idx: &mut usize| {
        while *idx < bytes.len() && bytes[*idx].is_ascii_whitespace() {
            *idx += 1;
        }
    };
    let parse_string = |idx: &mut usize| -> Result<(usize, usize), String> {
        if *idx >= bytes.len() || bytes[*idx] != b'"' {
            return Err("Expected JSON string.".to_owned());
        }
        let start = *idx;
        *idx += 1;
        while *idx < bytes.len() {
            match bytes[*idx] {
                b'\\' => {
                    *idx += 2;
                }
                b'"' => {
                    *idx += 1;
                    return Ok((start, *idx));
                }
                _ => *idx += 1,
            }
        }
        Err("Unterminated JSON string.".to_owned())
    };
    let skip_value = |idx: &mut usize| -> Result<(usize, usize), String> {
        skip_ws(idx);
        let start = *idx;
        if *idx >= bytes.len() {
            return Err("Unexpected end of JSON.".to_owned());
        }
        match bytes[*idx] {
            b'"' => {
                parse_string(idx)?;
                Ok((start, *idx))
            }
            b'{' | b'[' => {
                let mut depth = 0usize;
                while *idx < bytes.len() {
                    match bytes[*idx] {
                        b'"' => {
                            parse_string(idx)?;
                        }
                        b'{' | b'[' => {
                            depth += 1;
                            *idx += 1;
                        }
                        b'}' | b']' => {
                            depth -= 1;
                            *idx += 1;
                            if depth == 0 {
                                return Ok((start, *idx));
                            }
                        }
                        _ => *idx += 1,
                    }
                }
                Err("Unterminated JSON container.".to_owned())
            }
            _ => {
                while *idx < bytes.len()
                    && !matches!(bytes[*idx], b',' | b'}' | b']')
                    && !bytes[*idx].is_ascii_whitespace()
                {
                    *idx += 1;
                }
                Ok((start, *idx))
            }
        }
    };

    skip_ws(&mut i);
    if i >= bytes.len() || bytes[i] != b'{' {
        return Err("Expected top-level JSON object.".to_owned());
    }
    i += 1;
    loop {
        skip_ws(&mut i);
        if i >= bytes.len() {
            return Err("Unterminated JSON object.".to_owned());
        }
        if bytes[i] == b'}' {
            return Ok(None);
        }
        let (ks, ke) = parse_string(&mut i)?;
        let key: String =
            serde_json::from_str(&raw[ks..ke]).map_err(|e| format!("Invalid JSON key: {e}"))?;
        skip_ws(&mut i);
        if i >= bytes.len() || bytes[i] != b':' {
            return Err("Expected ':' in JSON object.".to_owned());
        }
        i += 1;
        let (vs, ve) = skip_value(&mut i)?;
        if key == target_key {
            return Ok(Some(minify_json_slice(&raw[vs..ve])?));
        }
        skip_ws(&mut i);
        if i < bytes.len() && bytes[i] == b',' {
            i += 1;
        } else if i < bytes.len() && bytes[i] == b'}' {
            return Ok(None);
        } else {
            return Err("Expected ',' or '}' in JSON object.".to_owned());
        }
    }
}

/// Generate the exact Edge compatibility adapters from `backend/src/contracts/`.
fn compatibility_contracts() -> Result<BTreeMap<&'static str, String>, String> {
    let header =
        "// Generated from backend/src/contracts by luminovia-ops --validate-portal-registry.\n";
    let accounts_min = minify_json_slice(CONTRACTS_ACCOUNTS_JSON.trim())?;
    let methods = extract_json_field_raw(CONTRACTS_PORTAL_JSON, "portalHttpMethods")?
        .ok_or_else(|| "Missing portalHttpMethods.".to_owned())?;
    let put_targets = extract_json_field_raw(CONTRACTS_PORTAL_JSON, "portalHttpPutTargets")?
        .ok_or_else(|| "Missing portalHttpPutTargets.".to_owned())?;
    let put_versions = extract_json_field_raw(CONTRACTS_PORTAL_JSON, "portalHttpPutVersions")?
        .ok_or_else(|| "Missing portalHttpPutVersions.".to_owned())?;
    let actions = extract_json_field_raw(CONTRACTS_PORTAL_JSON, "portalHttpActions")?
        .ok_or_else(|| "Missing portalHttpActions.".to_owned())?;

    let openapi_ts = format!("{header}export const accountOpenApi = {accounts_min};\n");
    let portal_ts = format!(
        "{header}export type PortalHttpMethod = \"GET\" | \"PUT\" | \"PATCH\" | \"DELETE\";\n\
export type PortalHttpAction = {{\n  argument: string;\n  values: readonly (string | boolean)[];\n  target?: string;\n  version?: string;\n}};\n\n\
type PortalHttpWriteMethod = Exclude<PortalHttpMethod, \"GET\">;\n\
export const portalHttpMethods: Readonly<Record<string, PortalHttpMethod>> = {methods};\n\
export const portalHttpPutTargets: Readonly<Record<string, string>> = {put_targets};\n\
export const portalHttpPutVersions: Readonly<Record<string, string>> = {put_versions};\n\
export const portalHttpActions: Readonly<Record<string, Partial<Record<PortalHttpWriteMethod, PortalHttpAction>>>> = {actions};\n"
    );

    Ok(BTreeMap::from([
        ("supabase/functions/accounts/openapi.ts", openapi_ts),
        (
            "supabase/functions/_shared/portal-http-methods.ts",
            portal_ts,
        ),
    ]))
}

fn add_runtime_inputs(
    source_root: &Path,
    collected: &mut BTreeMap<String, PathBuf>,
    entries: &[(String, String, bool)],
) -> Result<(), String> {
    let mut pending = BTreeMap::new();
    for (file, input, optional) in entries {
        safe_path(file)?;
        let mail = file == "deploy/hostinger/notification-mail/worker.py"
            && input == "scripts/notification-mail-worker.py";
        let avatar =
            file == "supabase/functions/files/avatar.ts" && input == "src/lib/canonical-png.ts";
        let template = input
            .strip_prefix("supabase/templates/")
            .is_some_and(|rest| {
                rest.ends_with(".html")
                    && !rest.is_empty()
                    && rest[..rest.len() - 5]
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b == b'-')
                    && *file == format!("deploy/hostinger/mail-templates/{rest}")
            });
        if !mail && !avatar && !template {
            safe_path(input)?;
        }
        let source = source_root.join(input);
        if *optional {
            match fs::symlink_metadata(&source) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(format!("Invalid release file: {e}")),
                Ok(_) => {}
            }
        }
        plain_file(&source, source_root)?;
        if collected.contains_key(file) || pending.contains_key(file) {
            return Err("Duplicate release path.".to_owned());
        }
        pending.insert(file.clone(), source);
    }
    collected.extend(pending);
    Ok(())
}

fn collect_bootstrap_files(
    source_root: &Path,
    collected: &mut BTreeMap<String, PathBuf>,
    native_compose: bool,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    if collected.keys().any(|p| p.starts_with(DATABASE_ROOT)) {
        return Err("Unreviewed database bootstrap inventory.".to_owned());
    }
    let fail = || "Unreviewed database bootstrap inventory.".to_owned();
    let db_dir = ensure_no_symlink_dir(source_root, DATABASE_ROOT).map_err(|_| fail())?;
    let mut verified = BTreeMap::new();

    for entry in fs::read_dir(&db_dir).map_err(|_| fail())? {
        let entry = entry.map_err(|_| fail())?;
        let name = entry.file_name().into_string().map_err(|_| fail())?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|_| fail())?;
        if meta.file_type().is_symlink() {
            return Err(fail());
        }
        if name == "init" {
            if !meta.is_dir() {
                return Err(fail());
            }
            for seed in fs::read_dir(&path).map_err(|_| fail())? {
                let seed = seed.map_err(|_| fail())?;
                let seed_name = seed.file_name().into_string().map_err(|_| fail())?;
                let seed_path = seed.path();
                let seed_meta = fs::symlink_metadata(&seed_path).map_err(|_| fail())?;
                if seed_name != "data.sql"
                    || seed_meta.file_type().is_symlink()
                    || !seed_meta.is_file()
                    || seed_meta.len() != 0
                {
                    return Err(fail());
                }
            }
            continue;
        }
        let (_, expected) = native_inputs::BOOTSTRAP
            .iter()
            .find(|(file, _)| *file == name)
            .ok_or_else(fail)?;
        if !meta.is_file() || meta.len() > MAX_BOOTSTRAP_SCRIPT_BYTES {
            return Err(fail());
        }
        let bytes = read_worker_input(
            &path,
            #[cfg(test)]
            None,
        )
        .map_err(|_| fail())?;
        if bytes.len() as u64 > MAX_BOOTSTRAP_SCRIPT_BYTES || sha256_hex(&bytes) != *expected {
            return Err(fail());
        }
        if std::str::from_utf8(&bytes).is_err() {
            return Err(fail());
        }
        if !native_compose || !native_inputs::MIXED_ONLY.contains(&name.as_str()) {
            let key = format!("{DATABASE_ROOT}{name}");
            if verified.insert(key, bytes).is_some() {
                return Err(fail());
            }
        }
    }

    let expected_count = native_inputs::BOOTSTRAP.len()
        - if native_compose {
            native_inputs::MIXED_ONLY.len()
        } else {
            0
        };
    if verified.len() != expected_count {
        return Err(fail());
    }

    let inputs: Vec<(String, String, bool)> = verified
        .keys()
        .map(|file| (file.clone(), file.clone(), false))
        .collect();
    add_runtime_inputs(source_root, collected, &inputs).map_err(|_| fail())?;
    Ok(verified)
}

fn edge_excluded(name: &str) -> bool {
    matches!(
        name,
        "tests"
            | "test"
            | "__tests__"
            | "fixtures"
            | "node_modules"
            | ".git"
            | ".local"
            | "private"
    ) || name.ends_with("_test.ts")
        || name.rsplit_once(".test.").is_some_and(|(_, ext)| {
            matches!(
                ext,
                "js" | "jsx"
                    | "ts"
                    | "tsx"
                    | "mjs"
                    | "cjs"
                    | "mts"
                    | "cts"
                    | "mjsx"
                    | "cjsx"
                    | "mtsx"
                    | "ctsx"
            )
        })
}

fn collect_edge_files(
    source_root: &Path,
    profile: &str,
    entries: &mut Vec<(String, String, bool)>,
) -> Result<(), String> {
    if profile == "native" {
        return Ok(());
    }
    const PDF_NOTICES: &[&str] = &[
        "supabase/functions/course-documents/vendor/licenses/fontkit-LICENSE.txt",
        "supabase/functions/course-documents/vendor/licenses/pako-LICENSE.txt",
        "supabase/functions/course-documents/vendor/licenses/pdf-lib-LICENSE.txt",
        "supabase/functions/course-documents/vendor/licenses/pdf-lib-standard-fonts-LICENSE.txt",
        "supabase/functions/course-documents/vendor/licenses/pdf-lib-upng-LICENSE.txt",
        "supabase/functions/course-documents/vendor/licenses/tslib-LICENSE.txt",
    ];
    let known: BTreeSet<&str> = edge_inputs::GROUPS
        .iter()
        .flat_map(|(_, group)| group.iter().copied())
        .chain(retired_inputs::ASSETS.iter().copied())
        .chain(PDF_NOTICES.iter().copied())
        .chain(retired_inputs::HISTORICAL.iter().copied())
        .collect();

    fn walk(
        source_root: &Path,
        dir: &Path,
        prefix: &str,
        known: &BTreeSet<&str>,
        found: &mut BTreeSet<String>,
    ) -> Result<(), String> {
        let mut items = fs::read_dir(dir)
            .map_err(|e| format!("Invalid release directory: {e}"))?
            .collect::<io::Result<Vec<_>>>()
            .map_err(|e| format!("Invalid release directory: {e}"))?;
        items.sort_by_key(|entry| entry.file_name());
        for entry in items {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "Unsafe release path.".to_owned())?;
            if prefix.starts_with("supabase/functions") && edge_excluded(&name) {
                continue;
            }
            let path_str = format!("{prefix}/{name}");
            safe_path(&path_str)?;
            if path_str == "supabase/functions/course-documents/vendor-source.ts" {
                continue;
            }
            let full = entry.path();
            let meta =
                fs::symlink_metadata(&full).map_err(|e| format!("Invalid release file: {e}"))?;
            if meta.file_type().is_symlink() {
                return Err("Release source contains a symbolic link.".to_owned());
            }
            if known.contains(path_str.as_str()) {
                plain_file(&full, source_root)?;
                if !found.insert(path_str) {
                    return Err("Duplicate release path.".to_owned());
                }
                continue;
            }
            let sub = format!("{path_str}/");
            if known
                .range(sub.as_str()..)
                .next()
                .is_some_and(|item| item.starts_with(&sub))
            {
                if !meta.is_dir() {
                    return Err("Required release source directory is missing.".to_owned());
                }
                walk(source_root, &full, &path_str, known, found)?;
                continue;
            }
            return Err("Edge input not tracked by the release inventory.".to_owned());
        }
        Ok(())
    }

    let mut found = BTreeSet::new();
    for tree in ["supabase/functions", "deploy/hostinger/selfhost/runtime"] {
        let dir = ensure_no_symlink_dir(source_root, tree)?;
        walk(source_root, &dir, tree, &known, &mut found)?;
    }

    const AVATAR: &str = "supabase/functions/files/avatar.ts";
    if profile == "mixed" {
        found.remove(AVATAR);
        entries.push((
            AVATAR.to_owned(),
            "src/lib/canonical-png.ts".to_owned(),
            false,
        ));
    }
    for name in found {
        entries.push((name.clone(), name, false));
    }
    Ok(())
}

fn collect_runtime_files(
    source_root: &Path,
    collected: &mut BTreeMap<String, PathBuf>,
    no_edge: bool,
    storage_only: bool,
    delivery_only: bool,
) -> Result<bool, String> {
    if no_edge && !storage_only {
        return Err("Inconsistent runtime delivery profile.".to_owned());
    }
    let profile = if no_edge {
        "native"
    } else if !storage_only {
        "mixed"
    } else if delivery_only {
        "storage-edge-native-delivery"
    } else {
        "storage-edge"
    };
    let (native, bundle_delivery) = match profile {
        "native" => (true, false),
        "storage-edge-native-delivery" => (false, false),
        "mixed" | "storage-edge" => (false, true),
        _ => return Err("Inconsistent runtime delivery profile.".to_owned()),
    };
    if bundle_delivery != !delivery_only {
        return Err("Inconsistent runtime delivery profile.".to_owned());
    }

    const MAIL_DESTINATION: &str = "deploy/hostinger/notification-mail/worker.py";
    const MAIL_SOURCE: &str = "scripts/notification-mail-worker.py";
    const ENVOY: &str = "deploy/hostinger/supabase/upstream/volumes/api/envoy";
    const TEMPLATE_DEST: &str = "deploy/hostinger/mail-templates/";
    const TEMPLATE_SOURCE: &str = "supabase/templates/";
    const AUTH_TEMPLATES: &[&str] = &[
        "invite.html",
        "recovery.html",
        "authenticator-enrolled.html",
        "authenticator-unenrolled.html",
    ];
    const REQUIRED_FILES: &[&str] = &[
        "deploy/hostinger/Caddyfile",
        "deploy/hostinger/compose.yml",
        "deploy/hostinger/instance.json",
        "deploy/hostinger/selfhost/compose.yml",
        "deploy/hostinger/selfhost/compose.native.yml",
        "deploy/hostinger/selfhost/postgres-upgrade-provenance.json",
        "deploy/hostinger/supabase/images.lock.json",
        "deploy/hostinger/supabase/upstream-provenance.json",
        "deploy/hostinger/supabase/UPSTREAM_LICENSE",
        "deploy/hostinger/updates/luminovia-update.service",
        "deploy/hostinger/updates/luminovia-update.timer",
        "deploy/hostinger/maintenance/configure-os-daily.sh",
        "deploy/hostinger/backups/extension-recovery.json",
    ];
    const OPTIONAL_FILES: &[&str] = &[
        "deploy/hostinger/selfhost/postgres-candidate-proof.json",
        "deploy/hostinger/backups/luminovia-complete-backup.service",
        "deploy/hostinger/backups/luminovia-complete-backup.timer",
        "deploy/hostinger/maintenance/deployment_monitor.py",
        "deploy/hostinger/maintenance/luminovia-deployment-monitor.service",
        "deploy/hostinger/maintenance/luminovia-deployment-monitor.timer",
    ];
    const LEGACY_RUNTIME_INPUTS: &[&str] = &[
        "deploy/hostinger/maintenance/atomic_recovery.py",
        "deploy/hostinger/backups/complete_backup.py",
        "scripts/mail-relay.py",
        "deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc",
    ];

    let mut entries: Vec<(String, String, bool)> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut push_entry = |file: &str, src: &str, optional: bool| -> Result<(), String> {
        safe_path_profile(file, native)?;
        if !seen.insert(file.to_owned()) {
            return Err("Duplicate release path.".to_owned());
        }
        entries.push((file.to_owned(), src.to_owned(), optional));
        Ok(())
    };

    for name in ["docker-entrypoint.sh", "envoy.yaml"] {
        let p = format!("{ENVOY}/{name}");
        push_entry(&p, &p, false)?;
    }
    if !native {
        for name in ["cds.yaml", "lds.template.yaml"] {
            let p = format!("{ENVOY}/{name}");
            push_entry(&p, &p, true)?;
        }
    }
    for name in ["cds.yaml", "cds.native.yaml", "lds.template.yaml"] {
        let p = format!("deploy/hostinger/selfhost/envoy/{name}");
        push_entry(&p, &p, false)?;
    }
    for name in AUTH_TEMPLATES {
        push_entry(
            &format!("{TEMPLATE_DEST}{name}"),
            &format!("{TEMPLATE_SOURCE}{name}"),
            false,
        )?;
    }
    for &p in REQUIRED_FILES {
        push_entry(p, p, false)?;
    }
    if !native {
        for &p in LEGACY_RUNTIME_INPUTS {
            push_entry(p, p, false)?;
        }
    }
    for &p in OPTIONAL_FILES {
        if native && p == "deploy/hostinger/maintenance/deployment_monitor.py" {
            continue;
        }
        let src = match (native, p) {
            (true, "deploy/hostinger/maintenance/luminovia-deployment-monitor.service") => {
                Some("deploy/hostinger/maintenance/luminovia-deployment-monitor-native.service")
            }
            (true, "deploy/hostinger/maintenance/luminovia-deployment-monitor.timer") => Some(p),
            _ => None,
        };
        push_entry(p, src.unwrap_or(p), src.is_none())?;
    }
    if profile == "mixed" {
        for &p in native_inputs::LEGACY_RESET {
            push_entry(p, p, true)?;
        }
    }
    if bundle_delivery {
        let delivery = native_inputs::DELIVERY_GROUPS
            .iter()
            .find_map(|&(group, paths)| (group == "delivery").then_some(paths))
            .ok_or_else(|| "Inconsistent runtime delivery profile.".to_owned())?;
        for &p in delivery {
            if p == MAIL_DESTINATION {
                push_entry(p, MAIL_SOURCE, false)?;
            } else if p.ends_with(".service")
                || p.ends_with(".timer")
                || p.ends_with("/worker.env.example")
            {
                push_entry(p, p, false)?;
            } else if p.ends_with("/worker.mjs") || p.ends_with("/provenance.json") {
                continue;
            } else {
                return Err("Inconsistent runtime delivery profile.".to_owned());
            }
        }
    }

    collect_edge_files(source_root, profile, &mut entries)?;
    add_runtime_inputs(source_root, collected, &entries)?;
    Ok(bundle_delivery)
}

fn valid_migration_version(version: &str) -> bool {
    if version.len() != 14 || !version.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        version[..4].parse::<u16>(),
        version[4..6].parse::<u8>(),
        version[6..8].parse::<u8>(),
    ) else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    year != 0 && (1..=days).contains(&day)
}

fn migration_version(name: &str) -> Result<&str, String> {
    let unexpected = || "Unexpected migration file".to_owned();
    let stem = name.strip_suffix(".sql").ok_or_else(unexpected)?;
    let (version, label) = stem.split_once('_').ok_or_else(unexpected)?;
    if !valid_migration_version(version)
        || label.is_empty()
        || name.len() > 255
        || !label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(unexpected());
    }
    Ok(version)
}

fn decode_checkout_prefix(archive_bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    if archive_bytes.len() as u64 > CHECKOUT_MAX_GZIP {
        return Err("Invalid or untracked migration history".to_owned());
    }
    let mut gzip = GzDecoder::new(archive_bytes);
    let mut raw = Vec::new();
    (&mut gzip)
        .take(CHECKOUT_MAX_PAYLOAD as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| "Migration history does not match the reviewed release".to_owned())?;
    if raw.len() > CHECKOUT_MAX_PAYLOAD || !gzip.into_inner().is_empty() {
        return Err("Migration history does not match the reviewed release".to_owned());
    }
    if sha256_hex(&raw) != CHECKOUT_PAYLOAD_SHA256 {
        return Err("Migration history does not match the reviewed release".to_owned());
    }
    let end = raw
        .windows(2)
        .position(|w| w == b"\n\n")
        .ok_or_else(|| "Migration history does not match the reviewed release".to_owned())?;
    if end + 1 > MAX_MIGRATION_MANIFEST {
        return Err("Migration history does not match the reviewed release".to_owned());
    }
    let rows = std::str::from_utf8(&raw[..=end])
        .ok()
        .and_then(|s| s.strip_prefix(MIGRATION_HEADER))
        .ok_or_else(|| "Migration history does not match the reviewed release".to_owned())?;

    let mut payload = &raw[end + 2..];
    let mut archived = BTreeMap::new();
    let mut prev_version = String::new();
    for row in rows.split_terminator('\n') {
        let mut fields = row.split('\t');
        let [Some(version), Some(name), Some(length), Some(hash), None] =
            std::array::from_fn(|_| fields.next())
        else {
            return Err("Migration history does not match the reviewed release".to_owned());
        };
        let size: usize = length
            .parse()
            .map_err(|_| "Migration history does not match the reviewed release".to_owned())?;
        let (sql, rest) = payload
            .split_at_checked(size)
            .ok_or_else(|| "Migration history does not match the reviewed release".to_owned())?;
        let parsed_ver = migration_version(name)?;
        if parsed_ver != version
            || parsed_ver <= prev_version.as_str()
            || size.to_string() != length
            || sha256_hex(sql) != hash
            || sql.iter().all(u8::is_ascii_whitespace)
            || sql.contains(&0)
            || std::str::from_utf8(sql).is_err()
        {
            return Err("Migration history does not match the reviewed release".to_owned());
        }
        prev_version = parsed_ver.to_owned();
        archived.insert(name.to_owned(), sql.to_vec());
        payload = rest;
    }
    if !payload.is_empty()
        || archived.len() as u64 != storage_pin::PREFIX_COUNT
        || prev_version != storage_pin::PREFIX_THROUGH
    {
        return Err("Migration history does not match the reviewed release".to_owned());
    }
    Ok(archived)
}

#[derive(Debug, Default)]
struct HistorySources {
    archived: BTreeMap<String, Vec<u8>>,
    loose: Vec<String>,
    installed: Option<InstalledMigrationPrefix>,
}

fn package_history(
    root: &Path,
    tracked: Option<&BTreeSet<String>>,
) -> Result<HistorySources, String> {
    let base = root.join("supabase");
    let root_meta =
        fs::symlink_metadata(root).map_err(|_| "Invalid migration source directory".to_owned())?;
    let base_meta =
        fs::symlink_metadata(&base).map_err(|_| "Invalid migration source directory".to_owned())?;
    if !root_meta.is_dir() || !base_meta.is_dir() {
        return Err("Invalid migration source directory".to_owned());
    }

    let archive = base.join("migration-history.gz");
    let has_archive = match fs::symlink_metadata(&archive) {
        Ok(info) => {
            if !info.is_file()
                || info.len() > CHECKOUT_MAX_GZIP
                || tracked.is_some_and(|t| !t.contains(ARCHIVE_PATH))
            {
                return Err("Invalid or untracked migration history".to_owned());
            }
            true
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if tracked.is_some_and(|t| t.contains(ARCHIVE_PATH)) {
                return Err("Missing tracked migration history".to_owned());
            }
            false
        }
        Err(e) => return Err(format!("Invalid migration source directory: {e}")),
    };

    let migrations_dir = base.join("migrations");
    let has_migrations_dir = match fs::symlink_metadata(&migrations_dir) {
        Ok(info) if info.is_dir() => true,
        Err(e) if has_archive && e.kind() == io::ErrorKind::NotFound => false,
        _ => return Err("Invalid migration source directory".to_owned()),
    };

    let archived = if has_archive {
        let bytes = read_worker_input(
            &archive,
            #[cfg(test)]
            None,
        )
        .map_err(|_| "Invalid or untracked migration history".to_owned())?;
        decode_checkout_prefix(&bytes)?
    } else {
        BTreeMap::new()
    };

    let mut loose = Vec::new();
    if has_migrations_dir {
        let mut entries = fs::read_dir(&migrations_dir)
            .map_err(|_| "Invalid migration source directory".to_owned())?
            .collect::<io::Result<Vec<_>>>()
            .map_err(|_| "Invalid migration source directory".to_owned())?;
        entries.sort_by_key(|e| e.file_name());
        let mut prev_version = if has_archive {
            storage_pin::PREFIX_THROUGH.to_owned()
        } else {
            String::new()
        };
        for entry in entries {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "Migration overlaps or predates the archived history".to_owned())?;
            let version = migration_version(&name)
                .map_err(|_| "Migration overlaps or predates the archived history".to_owned())?;
            if version <= prev_version.as_str() {
                return Err("Migration overlaps or predates the archived history".to_owned());
            }
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)
                .map_err(|_| "Invalid migration source directory".to_owned())?;
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err("Invalid migration source directory".to_owned());
            }
            let sql = read_worker_input(
                &path,
                #[cfg(test)]
                None,
            )
            .map_err(|_| "Invalid migration source directory".to_owned())?;
            if sql.iter().all(u8::is_ascii_whitespace)
                || sql.contains(&0)
                || std::str::from_utf8(&sql).is_err()
            {
                return Err("Invalid migration inventory.".to_owned());
            }
            prev_version = version.to_owned();
            loose.push(name);
        }
    }

    if !has_archive {
        if loose.is_empty() {
            return Err("Invalid migration inventory.".to_owned());
        }
        if fs::symlink_metadata(&archive).is_ok() {
            return Err("Invalid or untracked migration history".to_owned());
        }
    }

    Ok(HistorySources {
        archived,
        loose,
        installed: None,
    })
}

fn installed_sources(
    root: &Path,
    tracked: Option<&BTreeSet<String>>,
    build: Option<&str>,
    storage_only: bool,
) -> Result<HistorySources, String> {
    if build != Some(BASELINE_BUILD) {
        return Err("Unverified installed migration baseline.".to_owned());
    }
    let base = root.join("supabase");
    match fs::symlink_metadata(&base) {
        Ok(info) if info.is_dir() => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if tracked.is_some_and(|t| t.contains(ARCHIVE_PATH)) {
                return Err("Unverified installed migration baseline.".to_owned());
            }
            return Err("Invalid migration source directory".to_owned());
        }
        _ => return Err("Invalid migration source directory".to_owned()),
    }

    let archive = base.join("migration-history.gz");
    match fs::symlink_metadata(&archive) {
        Ok(info) => {
            if tracked.is_some_and(|t| !t.contains(ARCHIVE_PATH))
                || !info.is_file()
                || info.len() > CHECKOUT_MAX_GZIP
            {
                return Err("Unverified installed migration baseline.".to_owned());
            }
            let bytes = read_worker_input(
                &archive,
                #[cfg(test)]
                None,
            )
            .map_err(|_| "Unverified installed migration baseline.".to_owned())?;
            if bytes.len() as u64 > CHECKOUT_MAX_GZIP || sha256_hex(&bytes) != ARCHIVE_SHA256 {
                return Err("Unverified installed migration baseline.".to_owned());
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if tracked.is_some_and(|t| t.contains(ARCHIVE_PATH)) {
                return Err("Unverified installed migration baseline.".to_owned());
            }
        }
        Err(_) => return Err("Unverified installed migration baseline.".to_owned()),
    }

    let migrations_dir = base.join("migrations");
    let mut loose = Vec::new();
    match fs::symlink_metadata(&migrations_dir) {
        Ok(info) => {
            if !info.is_dir() {
                return Err("Invalid migration source directory".to_owned());
            }
            let mut entries = fs::read_dir(&migrations_dir)
                .map_err(|_| "Invalid migration source directory".to_owned())?
                .collect::<io::Result<Vec<_>>>()
                .map_err(|_| "Invalid migration source directory".to_owned())?;
            entries.sort_by_key(|e| e.file_name());
            let mut prev = storage_pin::PREFIX_THROUGH.to_owned();
            for entry in entries {
                let name = entry.file_name().into_string().map_err(|_| {
                    "Migration overlaps or predates the archived history".to_owned()
                })?;
                let version = migration_version(&name).map_err(|_| {
                    "Migration overlaps or predates the archived history".to_owned()
                })?;
                if version <= prev.as_str() {
                    return Err("Migration overlaps or predates the archived history".to_owned());
                }
                let meta = fs::symlink_metadata(entry.path())
                    .map_err(|_| "Invalid migration source directory".to_owned())?;
                if meta.file_type().is_symlink() || !meta.is_file() {
                    return Err("Invalid migration source directory".to_owned());
                }
                prev = version.to_owned();
                loose.push(name);
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err("Invalid migration source directory".to_owned()),
    }

    if storage_only && !loose.is_empty() {
        return Err("Storage-only releases cannot include SQL migrations.".to_owned());
    }

    Ok(HistorySources {
        archived: BTreeMap::new(),
        loose,
        installed: Some(InstalledMigrationPrefix {
            count: storage_pin::PREFIX_COUNT,
            through: storage_pin::PREFIX_THROUGH.to_owned(),
            sha256: storage_pin::PREFIX_HASH.to_owned(),
        }),
    })
}

fn check_release_prefix(entries: &[Value], wire_bytes: &[u8]) -> Option<InstalledMigrationPrefix> {
    if sha256_hex(wire_bytes) != INVENTORY_SHA256
        || entries.len() as u64 != storage_pin::PREFIX_COUNT
    {
        return None;
    }
    let mut rows_json = String::from("[");
    let mut prev = "";
    for (idx, entry) in entries.iter().enumerate() {
        let obj = entry.as_object()?;
        if obj.len() != 2 {
            return None;
        }
        let path = obj.get("path")?.as_str()?;
        let hash = obj.get("sha256")?.as_str()?;
        let name = path.strip_prefix("supabase/migrations/")?;
        let version = name.get(..14)?;
        if !is_hex(hash, 64) || !version.bytes().all(|b| b.is_ascii_digit()) || version <= prev {
            return None;
        }
        prev = version;
        if idx != 0 {
            rows_json.push(',');
        }
        rows_json.push_str(&format!(r#"{{"sha256":"{hash}","version":"{version}"}}"#));
    }
    rows_json.push(']');
    if prev != storage_pin::PREFIX_THROUGH
        || sha256_hex(rows_json.as_bytes()) != storage_pin::PREFIX_HASH
    {
        return None;
    }
    Some(InstalledMigrationPrefix {
        count: storage_pin::PREFIX_COUNT,
        through: storage_pin::PREFIX_THROUGH.to_owned(),
        sha256: storage_pin::PREFIX_HASH.to_owned(),
    })
}

fn release_history(
    root: &Path,
    tracked: Option<&BTreeSet<String>>,
    baseline: Option<&str>,
    storage_only: bool,
) -> Result<HistorySources, String> {
    if storage_only {
        return installed_sources(root, tracked, baseline, true);
    }
    if baseline.is_none() {
        return package_history(root, tracked);
    }
    let proof_path = root.join(PG_PROOF);
    if proof_path.exists() {
        plain_file(&proof_path, root)?;
        let raw_bytes = read_worker_input(
            &proof_path,
            #[cfg(test)]
            None,
        )?;
        let raw_str = std::str::from_utf8(&raw_bytes).map_err(|_| {
            "Database image lacks matching completed compatibility evidence.".to_owned()
        })?;
        let proof: Value = serde_json::from_str(raw_str).map_err(|_| {
            "Database image lacks matching completed compatibility evidence.".to_owned()
        })?;
        let wire = extract_json_field_raw(raw_str, "migrationInventory")
            .ok()
            .flatten();
        let installed = proof
            .get("migrationInventory")
            .and_then(Value::as_array)
            .zip(wire.as_deref())
            .and_then(|(arr, w)| check_release_prefix(arr, w.as_bytes()));
        if installed.is_none() {
            return package_history(root, tracked);
        }
    }
    installed_sources(root, tracked, baseline, false)
}

fn is_license_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    for prefix in ["license", "licence", "copying", "copyright"] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            return rest.is_empty() || rest.starts_with('.') || rest.starts_with('-');
        }
    }
    false
}

fn is_node_builtin(name: &str) -> bool {
    if let Some(sub) = name.strip_prefix("node:") {
        return !sub.is_empty() && !sub.contains('\\');
    }
    matches!(
        name,
        "assert"
            | "assert/strict"
            | "async_hooks"
            | "buffer"
            | "child_process"
            | "cluster"
            | "console"
            | "constants"
            | "crypto"
            | "dgram"
            | "diagnostics_channel"
            | "dns"
            | "dns/promises"
            | "domain"
            | "events"
            | "fs"
            | "fs/promises"
            | "http"
            | "http2"
            | "https"
            | "inspector"
            | "module"
            | "net"
            | "os"
            | "path"
            | "path/posix"
            | "path/win32"
            | "perf_hooks"
            | "process"
            | "punycode"
            | "querystring"
            | "readline"
            | "readline/promises"
            | "repl"
            | "stream"
            | "stream/consumers"
            | "stream/promises"
            | "stream/web"
            | "string_decoder"
            | "sys"
            | "timers"
            | "timers/promises"
            | "tls"
            | "trace_events"
            | "tty"
            | "url"
            | "util"
            | "util/types"
            | "v8"
            | "vm"
            | "wasi"
            | "worker_threads"
            | "zlib"
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeneratedWorkerBundle {
    code: String,
    exports: Vec<String>,
    modules: Vec<String>,
    imports: Vec<String>,
    dynamic_imports: Vec<String>,
}

#[derive(Debug, Serialize)]
struct WorkerSourceDigest {
    path: String,
    sha256: String,
}

#[derive(Debug, Serialize)]
struct WorkerModuleDigest {
    path: String,
    sha256: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkerDependencyRecord {
    name: String,
    version: String,
    integrity: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    license: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    license_source: Option<String>,
    modules: Vec<WorkerModuleDigest>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkerProvenance {
    schema_version: u64,
    format: String,
    sources: Vec<WorkerSourceDigest>,
    tool: Value,
    proxy_support: bool,
    imports: Vec<String>,
    dependencies: Vec<WorkerDependencyRecord>,
    bundle_sha256: String,
}

fn validate_and_assemble_worker_artifacts(
    source_root: &Path,
    tracked: Option<&BTreeSet<String>>,
    lock: &Value,
    mut sources: Vec<WorkerSourceDigest>,
    generated: GeneratedWorkerBundle,
    #[cfg(test)] on_stat: Option<PathHookRef<'_>>,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    if generated.code.is_empty()
        || generated.imports.iter().any(|name| !is_node_builtin(name))
        || !generated.dynamic_imports.is_empty()
    {
        return Err("Push worker must be standalone with Node builtins only.".to_owned());
    }

    let lock_packages = lock.get("packages").and_then(Value::as_object);
    let mut artifacts = BTreeMap::new();
    let mut dependencies: BTreeMap<String, WorkerDependencyRecord> = BTreeMap::new();
    let entry_canon = fs::canonicalize(source_root.join("scripts/notification-push-worker.mjs"))
        .map_err(|_| "Unexpected worker source module.".to_owned())?;

    for module in &generated.modules {
        if module.starts_with('\0') {
            continue;
        }
        let normalized = module.replace('\\', "/");
        let Some(marker) = normalized.rfind("/node_modules/") else {
            let mod_canon = fs::canonicalize(module)
                .map_err(|_| "Unexpected worker source module.".to_owned())?;
            if mod_canon != entry_canon {
                return Err("Unexpected worker source module.".to_owned());
            }
            continue;
        };
        let suffix = &normalized[marker + 14..];
        let mut segments = suffix.split('/');
        let first = segments
            .next()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Worker dependency is missing exact lock integrity.".to_owned())?;
        let name = if first.starts_with('@') {
            let second = segments
                .next()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Worker dependency is missing exact lock integrity.".to_owned())?;
            format!("{first}/{second}")
        } else {
            first.to_owned()
        };
        let package_root_raw = format!("{}{}", &normalized[..marker + 14], name);
        let package_root_native = if let Some(rest) = package_root_raw.strip_prefix("//?/") {
            format!("\\\\?\\{}", rest.replace('/', "\\"))
        } else {
            package_root_raw.clone()
        };
        let package_root = Path::new(&package_root_native);
        let meta_bytes = read_worker_input(
            &package_root.join("package.json"),
            #[cfg(test)]
            on_stat,
        )?;
        let metadata: Value = serde_json::from_slice(&meta_bytes)
            .map_err(|_| "Worker dependency is missing exact lock integrity.".to_owned())?;
        let pkg_version = metadata
            .get("version")
            .and_then(Value::as_str)
            .ok_or_else(|| "Worker dependency is missing exact lock integrity.".to_owned())?;

        let exact_key = format!("node_modules/{name}");
        let suffix_key = format!("/node_modules/{name}");
        let candidates: Vec<&str> = lock_packages
            .into_iter()
            .flatten()
            .filter(|(k, v)| {
                (*k == &exact_key || k.ends_with(&suffix_key))
                    && v.get("version").and_then(Value::as_str) == Some(pkg_version)
            })
            .filter_map(|(_, v)| v.get("integrity").and_then(Value::as_str))
            .collect();
        let unique_integrity: BTreeSet<&str> = candidates.iter().copied().collect();
        if metadata.get("name").and_then(Value::as_str) != Some(name.as_str())
            || candidates.is_empty()
            || unique_integrity.len() != 1
        {
            return Err("Worker dependency is missing exact lock integrity.".to_owned());
        }
        let integrity = candidates[0].to_owned();

        if !dependencies.contains_key(&name) {
            let mut record = WorkerDependencyRecord {
                name: name.clone(),
                version: pkg_version.to_owned(),
                integrity,
                license: metadata.get("license").cloned(),
                license_source: None,
                modules: Vec::new(),
            };
            let mut licenses: Vec<String> = fs::read_dir(package_root)
                .map_err(|_| "Worker dependency license is missing.".to_owned())?
                .filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|f| is_license_filename(f))
                .collect();
            licenses.sort();
            if licenses.is_empty() && name == "http_ece" {
                let fallback = "deploy/hostinger/notification-push/licenses/http_ece-LICENSE.txt";
                let fallback_path = source_root.join(fallback);
                plain_file(&fallback_path, source_root)?;
                if tracked.is_some_and(|t| !t.contains(fallback)) {
                    return Err("Worker license fallback is not tracked.".to_owned());
                }
                let bytes = read_worker_input(
                    &fallback_path,
                    #[cfg(test)]
                    on_stat,
                )?;
                if sha256_hex(&bytes) != HTTP_ECE_LICENSE_HASH {
                    return Err("Reviewed http_ece license source differs.".to_owned());
                }
                artifacts.insert(fallback.to_owned(), bytes);
                record.license_source = Some(
                    "https://raw.githubusercontent.com/martinthomson/encrypted-content-encoding/v1.2.1/LICENSE"
                        .to_owned(),
                );
            } else if licenses.is_empty() {
                return Err("Worker dependency license is missing.".to_owned());
            }
            for file in licenses {
                let license_path = package_root.join(&file);
                let dest = format!(
                    "deploy/hostinger/notification-push/licenses/{}-{}",
                    name.replace('/', "_"),
                    file.replace(' ', "_")
                );
                let bytes = read_worker_input(
                    &license_path,
                    #[cfg(test)]
                    on_stat,
                )?;
                artifacts.insert(dest, bytes);
            }
            dependencies.insert(name.clone(), record);
        }

        let mod_path = Path::new(module);
        let mod_canon = fs::canonicalize(mod_path)
            .map_err(|_| "Unexpected worker source module.".to_owned())?;
        let pkg_canon = fs::canonicalize(package_root)
            .map_err(|_| "Unexpected worker source module.".to_owned())?;
        let rel_mod = mod_canon
            .strip_prefix(&pkg_canon)
            .map_err(|_| "Unexpected worker source module.".to_owned())?
            .to_string_lossy()
            .replace('\\', "/");
        let mod_bytes = read_worker_input(
            mod_path,
            #[cfg(test)]
            on_stat,
        )?;
        dependencies
            .get_mut(&name)
            .expect("inserted above")
            .modules
            .push(WorkerModuleDigest {
                path: rel_mod,
                sha256: sha256_hex(&mod_bytes),
            });
    }

    let tool_root = fs::canonicalize(source_root.join("node_modules/rolldown"))
        .map_err(|_| "Worker bundler differs from lockfile.".to_owned())?;
    let tool_meta: Value = serde_json::from_slice(&read_worker_input(
        &tool_root.join("package.json"),
        #[cfg(test)]
        on_stat,
    )?)
    .map_err(|_| "Worker bundler differs from lockfile.".to_owned())?;
    let lock_rolldown = lock_packages
        .and_then(|p| p.get("node_modules/rolldown"))
        .ok_or_else(|| "Worker bundler differs from lockfile.".to_owned())?;
    if tool_meta.get("version") != lock_rolldown.get("version") {
        return Err("Worker bundler differs from lockfile.".to_owned());
    }
    artifacts.insert(
        "deploy/hostinger/notification-push/licenses/rolldown-LICENSE".to_owned(),
        read_worker_input(
            &tool_root.join("LICENSE"),
            #[cfg(test)]
            on_stat,
        )?,
    );
    artifacts.insert(
        "deploy/hostinger/notification-push/worker.mjs".to_owned(),
        generated.code.as_bytes().to_vec(),
    );

    let webhook_path = "scripts/company-course-webhook-worker.mjs";
    let webhook_full = source_root.join(webhook_path);
    if tracked.is_some_and(|t| t.contains(webhook_path)) || webhook_full.exists() {
        plain_file(&webhook_full, source_root)?;
        if tracked.is_some_and(|t| !t.contains(webhook_path)) {
            return Err("Webhook worker source is not tracked by release commit.".to_owned());
        }
        let bytes = read_worker_input(
            &webhook_full,
            #[cfg(test)]
            on_stat,
        )?;
        let source = std::str::from_utf8(&bytes).map_err(|_| {
            "Webhook worker import does not match the reviewed push bundle.".to_owned()
        })?;
        let local = "from \"./notification-push-worker.mjs\"";
        if source.matches(local).count() != 1
            || !["publicAddress", "readWorkerResponse", "nativeWebhookRpc"]
                .iter()
                .all(|req| generated.exports.iter().any(|exp| exp == req))
        {
            return Err(
                "Webhook worker import does not match the reviewed push bundle.".to_owned(),
            );
        }
        let rewritten = source.replacen(local, "from \"../notification-push/worker.mjs\"", 1);
        artifacts.insert(
            "deploy/hostinger/company-course-webhook/worker.mjs".to_owned(),
            rewritten.into_bytes(),
        );
        sources.push(WorkerSourceDigest {
            path: webhook_path.to_owned(),
            sha256: sha256_hex(&bytes),
        });
    }

    let mut deps_sorted: Vec<WorkerDependencyRecord> = dependencies.into_values().collect();
    deps_sorted.sort_by(|a, b| a.name.cmp(&b.name));
    for dep in &mut deps_sorted {
        dep.modules.sort_by(|a, b| a.path.cmp(&b.path));
    }

    let provenance = WorkerProvenance {
        schema_version: 1,
        format: "luminovia-standalone-push-worker-v1".to_owned(),
        sources: sources
            .iter()
            .map(|s| WorkerSourceDigest {
                path: s.path.clone(),
                sha256: s.sha256.clone(),
            })
            .collect(),
        tool: json!({
            "name": tool_meta.get("name").cloned().unwrap_or(Value::Null),
            "version": tool_meta.get("version").cloned().unwrap_or(Value::Null),
            "integrity": lock_rolldown.get("integrity").cloned().unwrap_or(Value::Null),
        }),
        proxy_support: false,
        imports: generated.imports,
        dependencies: deps_sorted,
        bundle_sha256: sha256_hex(generated.code.as_bytes()),
    };
    let mut prov_bytes = serde_json::to_vec_pretty(&provenance)
        .map_err(|e| format!("Failed to serialize worker provenance: {e}"))?;
    prov_bytes.push(b'\n');
    artifacts.insert(
        "deploy/hostinger/notification-push/provenance.json".to_owned(),
        prov_bytes,
    );

    for source in &sources {
        let current = read_worker_input(
            &source_root.join(&source.path),
            #[cfg(test)]
            on_stat,
        )?;
        if sha256_hex(&current) != source.sha256 {
            return Err("Worker source changed during packaging.".to_owned());
        }
    }
    Ok(artifacts)
}

fn worker_artifacts(
    source_root: &Path,
    tracked: Option<&BTreeSet<String>>,
    #[cfg(test)] on_stat: Option<PathHookRef<'_>>,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let source_names = [
        "scripts/notification-push-worker.mjs",
        "scripts/notification-mail-worker.py",
        "scripts/mail-relay.py",
        "package-lock.json",
        "package.json",
    ];
    let mut sources = Vec::with_capacity(source_names.len());
    for path in source_names {
        let full = source_root.join(path);
        plain_file(&full, source_root)?;
        if tracked.is_some_and(|t| !t.contains(path)) {
            return Err("Worker source is not tracked by release commit.".to_owned());
        }
        let bytes = read_worker_input(
            &full,
            #[cfg(test)]
            on_stat,
        )?;
        sources.push(WorkerSourceDigest {
            path: path.to_owned(),
            sha256: sha256_hex(&bytes),
        });
    }

    let lock_bytes = read_worker_input(
        &source_root.join("package-lock.json"),
        #[cfg(test)]
        on_stat,
    )?;
    let lock: Value = serde_json::from_slice(&lock_bytes)
        .map_err(|_| "Reviewed exact web-push lock version required.".to_owned())?;
    if lock
        .get("packages")
        .and_then(|p| p.get("node_modules/web-push"))
        .and_then(|w| w.get("version"))
        .and_then(Value::as_str)
        != Some("4.0.0")
    {
        return Err("Reviewed exact web-push lock version required.".to_owned());
    }

    let out = Command::new("node")
        .args(["--input-type=module", "-e", BUILD_PUSH])
        .current_dir(source_root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed to bundle push worker: {e}"))?;
    if !out.status.success() {
        return Err("Failed to bundle push worker.".to_owned());
    }
    let generated: GeneratedWorkerBundle = serde_json::from_slice(&out.stdout)
        .map_err(|_| "Push worker must be standalone with Node builtins only.".to_owned())?;

    validate_and_assemble_worker_artifacts(
        source_root,
        tracked,
        &lock,
        sources,
        generated,
        #[cfg(test)]
        on_stat,
    )
}

fn is_valid_image(value: &str) -> bool {
    let Some((name, digest)) = value.split_once('@') else {
        return false;
    };
    name.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._/:+-".contains(&b))
        && digest
            .strip_prefix("sha256:")
            .is_some_and(|hex| is_hex(hex, 64))
}

fn is_postgres_17_image(image: &str) -> bool {
    let Some((tag, digest)) = image
        .strip_prefix("supabase/postgres:")
        .and_then(|v| v.split_once('@'))
    else {
        return false;
    };
    let mut parts = tag.split('.');
    parts.next() == Some("17")
        && (0..3).all(|_| {
            parts
                .next()
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        })
        && parts.next().is_none()
        && digest
            .strip_prefix("sha256:")
            .is_some_and(|hex| is_hex(hex, 64))
}

fn collect_compose_section(
    text: &str,
    images: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let mut in_services = false;
    let mut found = false;
    let mut service: Option<&str> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') {
            if service.is_some() {
                return Err("Runtime images require immutable digest pins.".to_owned());
            }
            if !matches!(
                trimmed,
                "services:"
                    | "volumes:"
                    | "networks:"
                    | "name: luminovia-portal"
                    | "name: luminovia-supabase"
            ) {
                return Err("Unexpected Compose root.".to_owned());
            }
            in_services = trimmed == "services:";
            if in_services && std::mem::replace(&mut found, true) {
                return Err("Duplicate services section.".to_owned());
            }
            continue;
        }
        if !in_services {
            continue;
        }
        if line.starts_with("  ") && !line.starts_with("   ") {
            let name = trimmed
                .strip_suffix(':')
                .ok_or_else(|| "Invalid service header.".to_owned())?;
            if service.is_some()
                || name.is_empty()
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            {
                return Err("Runtime images require immutable digest pins.".to_owned());
            }
            service = Some(name);
        } else if let Some(raw) = line.strip_prefix("    image:") {
            let name = service
                .take()
                .ok_or_else(|| "Runtime images require immutable digest pins.".to_owned())?;
            let image = raw.trim();
            if !is_valid_image(image) || images.insert(name.to_owned(), image.to_owned()).is_some()
            {
                return Err("Runtime images require immutable digest pins.".to_owned());
            }
        } else if trimmed.starts_with("image:") {
            return Err("Runtime images require immutable digest pins.".to_owned());
        }
    }
    if !found || service.is_some() {
        return Err("Runtime images require immutable digest pins.".to_owned());
    }
    Ok(())
}

fn collect_compose_images(
    backend: &str,
    web: &str,
    native_compose: bool,
) -> Result<BTreeMap<String, String>, String> {
    database_mounts::check_database_mounts(backend, native_compose)
        .map_err(|_| "Unreviewed database initialization mounts.".to_owned())?;
    let mut images = BTreeMap::new();
    collect_compose_section(backend, &mut images)?;
    collect_compose_section(web, &mut images)?;
    let expected: BTreeSet<&str> = [
        "api-gw",
        "auth",
        "db",
        "mail-relay",
        "mailpit",
        "realtime",
        "rest",
        "storage",
        "web",
    ]
    .into_iter()
    .chain((!native_compose).then_some("functions"))
    .collect();
    if images.keys().map(String::as_str).collect::<BTreeSet<_>>() != expected {
        return Err("Reviewed runtime service set changed.".to_owned());
    }
    if !is_postgres_17_image(&images["db"]) {
        return Err("PostgreSQL major upgrades require a separate reviewed procedure.".to_owned());
    }
    Ok(images)
}

fn verify_pg_proof(
    database_image: &str,
    provenance: &Value,
    proof: Option<&Value>,
    inventory_wire: Option<&str>,
    staged_migrations: Option<&[(String, String)]>,
) -> Result<bool, String> {
    let bool_true = |v: &Value, key: &str| v.get(key).and_then(Value::as_bool) == Some(true);
    let manual = provenance.get("schemaVersion").and_then(Value::as_i64) == Some(1)
        && bool_true(provenance, "reviewed")
        && provenance.get("targetImage").and_then(Value::as_str) == Some(database_image)
        && provenance
            .get("validation")
            .is_some_and(|v| bool_true(v, "helperSelfTestPassed"))
        && [
            "candidateRestorePassed",
            "migrationSourcesExact",
            "roleAndMembershipExact",
            "persistentFilesExact",
        ]
        .iter()
        .all(|field| bool_true(provenance, field));

    let compat_err =
        || "Database image lacks matching completed compatibility evidence.".to_owned();
    let Some(proof) = proof else {
        return if manual { Ok(false) } else { Err(compat_err()) };
    };

    let valid_meta = proof.get("schemaVersion").and_then(Value::as_u64) == Some(1)
        && proof.get("postgresMajor").and_then(Value::as_u64) == Some(17)
        && bool_true(proof, "requiresLiveDataPreflight")
        && proof
            .get("sourceCommit")
            .and_then(Value::as_str)
            .is_some_and(|s| is_hex(s, 40))
        && proof
            .get("migrationInventorySha256")
            .and_then(Value::as_str)
            .is_some_and(|s| is_hex(s, 64))
        && proof
            .get("sourceImage")
            .and_then(Value::as_str)
            .is_some_and(is_postgres_17_image)
        && proof
            .get("targetImage")
            .and_then(Value::as_str)
            .is_some_and(is_postgres_17_image)
        && proof.get("sourceImage") != proof.get("targetImage")
        && proof.get("targetImage").and_then(Value::as_str) == Some(database_image)
        && proof.get("validation").is_some_and(|v| {
            v.get("kind").and_then(Value::as_str) == Some("isolated-selfhost-upgrade-fixture")
                && bool_true(v, "passed")
                && bool_true(v, "migrationSourcesExact")
                && bool_true(v, "existingCredentialsAndFileExact")
                && bool_true(v, "roleAndMembershipExact")
        });

    if !valid_meta {
        return Err(compat_err());
    }

    let (Some(entries), Some(wire)) = (
        proof.get("migrationInventory").and_then(Value::as_array),
        inventory_wire,
    ) else {
        return Err(compat_err());
    };
    if proof
        .get("migrationInventorySha256")
        .and_then(Value::as_str)
        != Some(sha256_hex(wire.as_bytes()).as_str())
    {
        return Err(compat_err());
    }

    let valid_inventory = match staged_migrations {
        Some(staged) => {
            if entries.is_empty() || entries.len() > staged.len() {
                false
            } else {
                entries.iter().zip(staged.iter()).all(|(entry, (p, h))| {
                    entry.as_object().is_some_and(|obj| {
                        obj.len() == 2
                            && obj.get("path").and_then(Value::as_str) == Some(p.as_str())
                            && obj.get("sha256").and_then(Value::as_str) == Some(h.as_str())
                    })
                }) && serde_json::from_str::<Vec<Value>>(wire).as_ref().ok() == Some(entries)
            }
        }
        None => check_release_prefix(entries, wire.as_bytes()).is_some(),
    };

    if valid_inventory {
        Ok(true)
    } else {
        Err(compat_err())
    }
}

fn staged_runtime(
    backend_compose: &str,
    web_compose: &str,
    provenance_raw: &str,
    proof_raw: Option<&str>,
    migrations: &[(String, String)],
    installed: Option<&InstalledMigrationPrefix>,
    switches: &Switches,
) -> Result<Value, String> {
    switches.validate_profile("mixed", None)?;
    if installed.is_none() && migrations.is_empty() {
        return Err("Invalid migration inventory.".to_owned());
    }
    let mut prev = if installed.is_some() {
        storage_pin::PREFIX_THROUGH
    } else {
        ""
    };
    for (path, hash) in migrations {
        let name = path
            .strip_prefix("supabase/migrations/")
            .ok_or_else(|| "Unexpected migration path.".to_owned())?;
        let ver = migration_version(name)?;
        if ver <= prev || !is_hex(hash, 64) {
            return Err("Invalid migration inventory.".to_owned());
        }
        prev = ver;
    }

    let provenance: Value = serde_json::from_str(provenance_raw).map_err(|_| {
        "Database image lacks matching completed compatibility evidence.".to_owned()
    })?;
    let (proof_val, wire) = match proof_raw {
        Some(raw) => {
            let val: Value = serde_json::from_str(raw).map_err(|_| {
                "Database image lacks matching completed compatibility evidence.".to_owned()
            })?;
            let wire = extract_json_field_raw(raw, "migrationInventory")
                .ok()
                .flatten();
            (Some(val), wire)
        }
        None => (None, None),
    };

    let pins = collect_compose_images(backend_compose, web_compose, false)?;
    let staged_slice = if installed.is_some() {
        None
    } else {
        Some(migrations)
    };
    let generated = verify_pg_proof(
        &pins["db"],
        &provenance,
        proof_val.as_ref(),
        wire.as_deref(),
        staged_slice,
    )?;

    let images: Vec<Value> = pins
        .into_iter()
        .map(|(service, image)| json!({"service": service, "image": image}))
        .collect();
    let mut runtime = json!({"postgresMajor": 17, "reviewed": true, "images": images});
    if generated {
        runtime["requiresLiveDataPreflight"] = Value::Bool(true);
        runtime["postgresCandidateProof"] = json!(PG_PROOF);
    }
    Ok(runtime)
}

/// Locate the repository root containing `scripts/revamp/migration-history`.
fn find_planner_root(source_root: &Path) -> Option<PathBuf> {
    let manifest_rel = Path::new(COMPOSE_TOOL).join("Cargo.toml");
    if source_root.join(&manifest_rel).is_file() {
        return Some(source_root.to_path_buf());
    }
    let crate_parent = Path::new(env!("CARGO_MANIFEST_DIR")).parent()?;
    if crate_parent.join(&manifest_rel).is_file() {
        return Some(crate_parent.to_path_buf());
    }
    None
}

fn map_planner_stderr(command: &str, reason: &str) -> String {
    if command == "release-inputs" {
        if reason.contains("Unsafe release path") {
            return "Unsafe release path.".to_owned();
        }
        if reason.contains("Edge input not tracked") {
            return "Edge input not tracked by the release inventory.".to_owned();
        }
    }
    if command == "release-bootstrap" {
        return "Unreviewed database bootstrap inventory.".to_owned();
    }
    if command == "package-history" {
        for msg in [
            "Missing tracked migration history",
            "Invalid or untracked migration history",
            "Invalid migration source directory",
            "Migration overlaps or predates the archived history",
            "Migration history does not match the reviewed release",
        ] {
            if reason.contains(msg) {
                return msg.to_owned();
            }
        }
        return "Invalid migration inventory.".to_owned();
    }
    if command == "installed-sources" {
        for msg in [
            "Storage-only releases cannot include SQL migrations.",
            "Invalid migration source directory",
            "Migration overlaps or predates the archived history",
        ] {
            if reason.contains(msg) {
                return msg.to_owned();
            }
        }
        return "Unverified installed migration baseline.".to_owned();
    }
    if reason.contains("unreviewed database initialization mounts") {
        return "Unreviewed database initialization mounts.".to_owned();
    }
    if reason.contains("major upgrades") {
        return "PostgreSQL major upgrades require a separate reviewed procedure.".to_owned();
    }
    if reason.contains("image pin") {
        return "Runtime images require immutable digest pins.".to_owned();
    }
    if reason.contains("compatibility evidence") {
        return "Database image lacks matching completed compatibility evidence.".to_owned();
    }
    format!("Rust release planner rejected {command}.")
}

fn invoke_planner_binary(
    program: &Path,
    pre_args: &[&str],
    cwd: &Path,
    command: &str,
    input: &Value,
    extra_args: &[&str],
    envs: &[(&str, &str)],
) -> Result<Value, String> {
    let input_bytes =
        serde_json::to_vec(input).map_err(|e| format!("Failed to encode planner input: {e}"))?;
    let mut cmd = Command::new(program);
    cmd.current_dir(cwd)
        .args(pre_args)
        .arg(command)
        .args(extra_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let mut child = cmd
        .spawn()
        .map_err(|_| format!("Rust release planner rejected {command}."))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&input_bytes);
    }
    let output = child
        .wait_with_output()
        .map_err(|_| format!("Rust release planner rejected {command}."))?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr);
        return Err(map_planner_stderr(command, &reason));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|_| format!("Rust release planner rejected {command}."))
}

fn checkout_planner(
    source_root: &Path,
    command: &str,
    input: &Value,
    extra_args: &[&str],
) -> Result<Value, String> {
    let repo_root = find_planner_root(source_root)
        .ok_or_else(|| format!("Rust release planner rejected {command}."))?;
    let bin_name = if cfg!(windows) {
        "migration-history.exe"
    } else {
        "migration-history"
    };
    let prebuilt = repo_root
        .join(COMPOSE_TOOL)
        .join("target")
        .join("debug")
        .join(bin_name);
    if prebuilt.is_file() {
        return invoke_planner_binary(&prebuilt, &[], &repo_root, command, input, extra_args, &[]);
    }
    let manifest_arg = format!("{COMPOSE_TOOL}/Cargo.toml");
    let toolchain_arg = format!("+{RUST_TOOLCHAIN}");
    let envs = [("CARGO_PROFILE_DEV_DEBUG", "0"), ("CARGO_INCREMENTAL", "0")];
    invoke_planner_binary(
        Path::new("cargo"),
        &[
            &toolchain_arg,
            "run",
            "--quiet",
            "--locked",
            "--manifest-path",
            &manifest_arg,
            "--bin",
            "migration-history",
            "--",
        ],
        &repo_root,
        command,
        input,
        extra_args,
        &envs,
    )
}

fn reviewed_capture_plan(plan: &Value) -> Result<Vec<u8>, String> {
    let mut bytes =
        serde_json::to_vec(plan).map_err(|_| "Unreviewed database capture plan.".to_owned())?;
    bytes.push(b'\n');
    if sha256_hex(&bytes) != PLAN_HASH {
        return Err("Unreviewed database capture plan.".to_owned());
    }
    Ok(bytes)
}

fn checkout_capture_plan(source_root: &Path) -> Result<Vec<u8>, String> {
    let plan = checkout_planner(source_root, "capture-plan", &json!({}), &[])?;
    reviewed_capture_plan(&plan)
}

fn reset_queries(source_root: &Path) -> Result<Vec<u8>, String> {
    let plan = checkout_planner(source_root, "reset-plan", &json!({}), &[])?;
    let mut bytes =
        serde_json::to_vec(&plan).map_err(|_| "Unreviewed reset operations.".to_owned())?;
    bytes.push(b'\n');
    if sha256_hex(&bytes) != RESET_PLAN_HASH {
        return Err("Unreviewed reset operations.".to_owned());
    }
    Ok(bytes)
}

#[cfg(all(unix, target_os = "linux", target_arch = "x86_64"))]
struct TempDirGuard(PathBuf);

#[cfg(all(unix, target_os = "linux", target_arch = "x86_64"))]
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct NativeBuildOutput {
    artifacts: BTreeMap<String, Vec<u8>>,
    runtime: Value,
    omit: Vec<String>,
}

#[cfg(not(all(unix, target_os = "linux", target_arch = "x86_64")))]
fn rust_artifacts(
    _source_root: &Path,
    _commit: &str,
    _delivery_only: bool,
    _no_edge: bool,
    _native_compose: bool,
    _inputs: &mut Map<String, Value>,
) -> Result<NativeBuildOutput, String> {
    if !cfg!(target_arch = "x86_64") {
        Err("KVM1 requires x86-64.".to_owned())
    } else {
        Err("Native packaging requires Linux x86-64.".to_owned())
    }
}

#[cfg(all(unix, target_os = "linux", target_arch = "x86_64"))]
fn release_git(source_root: &Path, workspace: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("/usr/bin/git")
        .arg("--no-replace-objects")
        .arg("--literal-pathspecs")
        .args(args)
        .current_dir(source_root)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Git release inventory failed: {e}"))?;
    if !out.status.success() {
        return Err("Git release inventory failed.".to_owned());
    }
    Ok(out.stdout)
}

#[cfg(all(unix, target_os = "linux", target_arch = "x86_64"))]
fn rust_artifacts(
    source_root: &Path,
    commit: &str,
    delivery_only: bool,
    no_edge: bool,
    native_compose: bool,
    inputs: &mut Map<String, Value>,
) -> Result<NativeBuildOutput, String> {
    let rand = random_hex(8)?;
    let parent = PathBuf::from(format!("/tmp/luminovia-cargo-{rand}"));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&parent)
        .map_err(|e| format!("Cannot create native build root: {e}"))?;
    let _guard = TempDirGuard(parent.clone());
    let workspace = parent.join("build");

    let canon_root =
        fs::canonicalize(source_root).map_err(|e| format!("Cannot resolve source root: {e}"))?;
    let staged = checkout_planner(
        source_root,
        "stage-rust",
        &json!({}),
        &[
            &canon_root.to_string_lossy(),
            &workspace.to_string_lossy(),
            commit,
            RUST_TOOLCHAIN,
        ],
    )?;
    let source_tree = staged
        .get("sourceTree")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid staged Rust source tree.".to_owned())?
        .to_owned();
    let cargo_lock_sha256 = staged
        .get("cargoLockSha256")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid staged Rust lockfile digest.".to_owned())?
        .to_owned();

    let which_out = Command::new("rustup")
        .args(["which", "--toolchain", RUST_TOOLCHAIN, "cargo"])
        .current_dir(&workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|_| "Unexpected Rust toolchain.".to_owned())?;
    if !which_out.status.success() {
        return Err("Unexpected Rust toolchain.".to_owned());
    }
    let cargo_path_str = String::from_utf8_lossy(&which_out.stdout).trim().to_owned();
    if !cargo_path_str.ends_with(&format!("/{RUST_TOOLCHAIN}-{RUST_TARGET}/bin/cargo")) {
        return Err("Unexpected Rust toolchain.".to_owned());
    }
    let cargo_path = PathBuf::from(&cargo_path_str);
    let toolchain_dir = cargo_path
        .parent()
        .ok_or_else(|| "Unexpected Rust toolchain.".to_owned())?;
    let toolchain_root = toolchain_dir
        .parent()
        .ok_or_else(|| "Unexpected Rust toolchain.".to_owned())?;

    let build_cwd = workspace.join("backend");
    let build_path = format!("{}:/usr/bin:/bin", toolchain_dir.display());
    let cargo_home = workspace.join("cargo");
    let target_dir = workspace.join("target");
    let rustflags = format!(
        "--remap-path-prefix={}=/build --remap-path-prefix={}=/rust -C link-arg=-Wl,--build-id=none",
        workspace.display(),
        toolchain_root.display()
    );
    let apply_build_env = |cmd: &mut Command| {
        cmd.env_clear()
            .env("PATH", &build_path)
            .env("HOME", &workspace)
            .env("CARGO_HOME", &cargo_home)
            .env("CARGO_TARGET_DIR", &target_dir)
            .env("CARGO_PROFILE_RELEASE_STRIP", "symbols")
            .env("CARGO_PROFILE_RELEASE_OPT_LEVEL", "s")
            .env("CARGO_INCREMENTAL", "0")
            .env("RUSTFLAGS", &rustflags)
            .env("SOURCE_DATE_EPOCH", "0")
            .env("LC_ALL", "C")
            .env("TZ", "UTC");
    };

    let mut rustc_cmd = Command::new(toolchain_dir.join("rustc"));
    rustc_cmd.arg("-vV").current_dir(&build_cwd);
    apply_build_env(&mut rustc_cmd);
    let rustc_out = rustc_cmd
        .output()
        .map_err(|_| "Incompatible KVM1 Rust compiler.".to_owned())?;
    let version_text = String::from_utf8_lossy(&rustc_out.stdout);
    let has_release = version_text
        .lines()
        .any(|l| l == format!("release: {RUST_TOOLCHAIN}"));
    let has_host = version_text
        .lines()
        .any(|l| l == format!("host: {RUST_TARGET}"));
    if !rustc_out.status.success() || !has_release || !has_host {
        return Err("Incompatible KVM1 Rust compiler.".to_owned());
    }

    let tool_cwd = workspace.join(COMPOSE_TOOL);
    for args in [
        vec!["fetch", "--locked", "--target", RUST_TARGET],
        vec![
            "build",
            "--frozen",
            "--target",
            RUST_TARGET,
            "--bin",
            "migration-history",
        ],
    ] {
        let mut cmd = Command::new(&cargo_path);
        cmd.args(args)
            .current_dir(&tool_cwd)
            .env("CARGO_PROFILE_DEV_DEBUG", "0");
        apply_build_env(&mut cmd);
        cmd.env("CARGO_PROFILE_DEV_DEBUG", "0");
        let st = cmd
            .status()
            .map_err(|_| "Failed to build isolated release planner.".to_owned())?;
        if !st.success() {
            return Err("Failed to build isolated release planner.".to_owned());
        }
    }

    let planner_bin = target_dir
        .join(RUST_TARGET)
        .join("debug")
        .join("migration-history");
    plain_file(&planner_bin, &workspace)?;
    let planner_digest = sha256_hex(&read_worker_input(
        &planner_bin,
        #[cfg(test)]
        None,
    )?);

    let run_planner = |command: &str, input: &Value, extra: &[&str]| -> Result<Value, String> {
        plain_file(&planner_bin, &workspace)?;
        if sha256_hex(&read_worker_input(
            &planner_bin,
            #[cfg(test)]
            None,
        )?) != planner_digest
        {
            return Err("Release planner changed during compilation.".to_owned());
        }
        let body = serde_json::to_vec(input)
            .map_err(|e| format!("Failed to encode planner input: {e}"))?;
        let mut cmd = Command::new(&planner_bin);
        cmd.arg(command)
            .args(extra)
            .current_dir(&workspace)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        apply_build_env(&mut cmd);
        let mut child = cmd
            .spawn()
            .map_err(|_| format!("Rust release planner rejected {command}."))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(&body);
        }
        let out = child
            .wait_with_output()
            .map_err(|_| format!("Rust release planner rejected {command}."))?;
        if !out.status.success() {
            let reason = String::from_utf8_lossy(&out.stderr);
            return Err(map_planner_stderr(command, &reason));
        }
        serde_json::from_slice(&out.stdout)
            .map_err(|_| format!("Rust release planner rejected {command}."))
    };

    let mut artifacts = BTreeMap::new();
    let capture = reviewed_capture_plan(&run_planner("capture-plan", &json!({}), &[])?)?;
    let capture_hash = sha256_hex(&capture);
    artifacts.insert(PLAN_PATH.to_owned(), capture);
    if let Some(Value::Array(paths)) = inputs.get_mut("paths") {
        paths.push(Value::String(PLAN_PATH.to_owned()));
        inputs.insert("catalogueSha256".to_owned(), Value::String(capture_hash));
    }

    let targets_val = run_planner(
        "release-targets",
        &json!({"nativeCompose": native_compose}),
        &[],
    )?;
    let services: Vec<String> = serde_json::from_value(
        targets_val
            .get("services")
            .cloned()
            .ok_or_else(|| "Invalid native service inventory.".to_owned())?,
    )
    .map_err(|_| "Invalid native service inventory.".to_owned())?;

    // Service inputs validation
    let mut expected_services: BTreeSet<String> = BTreeSet::new();
    for name in &services {
        safe_path(name)?;
        if !name.starts_with("deploy/hostinger/finance/") || !expected_services.insert(name.clone())
        {
            return Err("Invalid native service inventory.".to_owned());
        }
    }
    if expected_services.is_empty() {
        return Err("Invalid native service inventory.".to_owned());
    }
    let mut git_args = vec!["ls-tree", "-r", "-z", commit, "--"];
    let name_refs: Vec<&str> = services.iter().map(String::as_str).collect();
    git_args.extend(name_refs);
    let ls_out = release_git(source_root, &workspace, &git_args)?;
    let entries_str =
        String::from_utf8(ls_out).map_err(|_| "Incomplete native service inventory.".to_owned())?;
    let approved = run_planner(
        "release-services",
        &json!({"nativeCompose": native_compose, "entries": entries_str}),
        &[],
    )?;
    let approved_arr = approved
        .as_array()
        .ok_or_else(|| "Incomplete native service inventory.".to_owned())?;
    if approved_arr.len() != expected_services.len() {
        return Err("Incomplete native service inventory.".to_owned());
    }
    let mut svc_total = 0u64;
    for pair in approved_arr {
        let arr = pair
            .as_array()
            .ok_or_else(|| "Unexpected native service path.".to_owned())?;
        let name = arr
            .first()
            .and_then(Value::as_str)
            .ok_or_else(|| "Unexpected native service path.".to_owned())?;
        let oid = arr
            .get(1)
            .and_then(Value::as_str)
            .ok_or_else(|| "Unexpected native service path.".to_owned())?;
        if !expected_services.remove(name) || artifacts.contains_key(name) {
            return Err("Unexpected native service path.".to_owned());
        }
        let full = source_root.join(name);
        plain_file(&full, source_root)?;
        let data = read_worker_input(
            &full,
            #[cfg(test)]
            None,
        )?;
        if git_blob_oid(&data) != oid {
            return Err("Rust input does not match the release tree.".to_owned());
        }
        svc_total += data.len() as u64;
        if svc_total > MAX_FILE_BYTES {
            return Err("Oversized service inputs.".to_owned());
        }
        artifacts.insert(name.to_owned(), data);
        if let Some(Value::Array(paths)) = inputs.get_mut("paths") {
            paths.push(Value::String(name.to_owned()));
        }
    }

    let profile = if inputs.contains_key("migrations") {
        "mixed"
    } else if inputs.contains_key("controller") {
        "storage-edge"
    } else if native_compose {
        "5"
    } else {
        "4"
    };
    let runtime_plan = run_planner(
        "release-runtime",
        &Value::Object(inputs.clone()),
        &[profile],
    )?;
    let runtime = runtime_plan
        .get("runtime")
        .cloned()
        .ok_or_else(|| "Missing native runtime inventory.".to_owned())?;
    let owners = runtime_plan
        .get("owners")
        .cloned()
        .ok_or_else(|| "Unverified native package ownership.".to_owned())?;
    if runtime.get("postgresMajor").and_then(Value::as_u64) != Some(17)
        || runtime.get("reviewed").and_then(Value::as_bool) != Some(true)
        || !runtime.get("images").is_some_and(Value::is_array)
    {
        return Err("Missing native runtime inventory.".to_owned());
    }
    if profile == "storage-edge" {
        let expected_schema = if inputs.get("deliveryOnly").and_then(Value::as_bool) == Some(true) {
            2
        } else {
            1
        };
        if !runtime_plan.get("omit").is_some_and(Value::is_array)
            || owners.get("schemaVersion").and_then(Value::as_u64) != Some(expected_schema)
        {
            return Err("Missing Edge retirement plan.".to_owned());
        }
    } else if profile != "mixed" {
        let web = runtime_plan
            .get("web")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing native web Compose input.".to_owned())?;
        if !web.ends_with('\n') || !web.contains("PORTAL_CADDY_RESET_PROFILE: portal_no_reset") {
            return Err("Missing native web Compose input.".to_owned());
        }
        let compose = runtime_plan
            .get("compose")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing rendered Compose input.".to_owned())?;
        if !compose.ends_with('\n') {
            return Err("Missing rendered Compose input.".to_owned());
        }
        let expected_schema = if native_compose { 5 } else { 4 };
        if owners.get("schemaVersion").and_then(Value::as_u64) != Some(expected_schema) {
            return Err("Unverified native package ownership.".to_owned());
        }
        let assets = runtime_plan
            .get("assets")
            .and_then(Value::as_object)
            .ok_or_else(|| "Missing compiled native assets.".to_owned())?;
        let expected_assets = if native_compose { 4 } else { 2 };
        if assets.len() != expected_assets {
            return Err("Missing compiled native assets.".to_owned());
        }
        if no_edge {
            artifacts.insert(COMPOSE_FILE.to_owned(), compose.as_bytes().to_vec());
            artifacts.insert(WEB_COMPOSE.to_owned(), web.as_bytes().to_vec());
            for (path, val) in assets {
                safe_path(path)?;
                let content = val
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "Invalid compiled native asset.".to_owned())?;
                if !path.starts_with("deploy/hostinger/") || artifacts.contains_key(path) {
                    return Err("Invalid compiled native asset.".to_owned());
                }
                artifacts.insert(path.clone(), content.as_bytes().to_vec());
            }
        }
    }

    let mut fetch_cmd = Command::new(&cargo_path);
    fetch_cmd
        .args(["fetch", "--locked", "--target", RUST_TARGET])
        .current_dir(&build_cwd);
    apply_build_env(&mut fetch_cmd);
    if !fetch_cmd.status().is_ok_and(|s| s.success()) {
        return Err("Failed to fetch locked Cargo dependencies.".to_owned());
    }

    let groups = targets_val
        .get("groups")
        .and_then(Value::as_array)
        .ok_or_else(|| "Invalid native build target.".to_owned())?;
    let mut targets = BTreeSet::new();
    for group in groups {
        let features: Vec<&str> = group
            .get("features")
            .and_then(Value::as_array)
            .ok_or_else(|| "Invalid native build target.".to_owned())?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let names: Vec<&str> = group
            .get("names")
            .and_then(Value::as_array)
            .ok_or_else(|| "Invalid native build target.".to_owned())?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let mut cmd = Command::new(&cargo_path);
        cmd.args([
            "build",
            "--release",
            "--frozen",
            "--target",
            RUST_TARGET,
            "--features",
            &features.join(","),
        ]);
        for name in &names {
            let valid_name = name.strip_prefix("luminovia-").is_some_and(|rest| {
                !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
            });
            if !valid_name || !targets.insert((*name).to_owned()) {
                return Err("Invalid native build target.".to_owned());
            }
            cmd.args(["--bin", name]);
        }
        cmd.current_dir(&build_cwd);
        apply_build_env(&mut cmd);
        if !cmd.status().is_ok_and(|s| s.success()) {
            return Err("Native Rust build failed.".to_owned());
        }
    }

    let built = run_planner(
        "release-artifacts",
        &json!({
            "owners": owners,
            "deliveryOnly": delivery_only,
            "commit": commit,
            "sourceTree": source_tree,
            "cargoLockSha256": cargo_lock_sha256,
            "toolchain": RUST_TOOLCHAIN,
            "target": RUST_TARGET,
        }),
        &[],
    )?;
    let files = built
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| "Incomplete native build inventory.".to_owned())?;
    for entry in files {
        let path = entry
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| "Unexpected native artifact.".to_owned())?;
        let size = entry
            .get("size")
            .and_then(Value::as_u64)
            .ok_or_else(|| "Unexpected native artifact.".to_owned())?;
        let expected_hash = entry
            .get("sha256")
            .and_then(Value::as_str)
            .ok_or_else(|| "Unexpected native artifact.".to_owned())?;
        safe_path(path)?;
        let bin_name = path
            .rsplit('/')
            .next()
            .ok_or_else(|| "Unexpected native artifact.".to_owned())?;
        if !targets.remove(bin_name) || artifacts.contains_key(path) {
            return Err("Unexpected native artifact.".to_owned());
        }
        let bin_path = target_dir.join(RUST_TARGET).join("release").join(bin_name);
        plain_file(&bin_path, &workspace)?;
        let data = read_worker_input(
            &bin_path,
            #[cfg(test)]
            None,
        )?;
        if data.len() as u64 != size || sha256_hex(&data) != expected_hash {
            return Err("Native artifact changed after verification.".to_owned());
        }
        artifacts.insert(path.to_owned(), data);
    }
    let metadata = built
        .get("metadata")
        .and_then(Value::as_str)
        .ok_or_else(|| "Incomplete native build inventory.".to_owned())?;
    if !targets.is_empty() || metadata.is_empty() || metadata.len() > 16384 {
        return Err("Incomplete native build inventory.".to_owned());
    }
    artifacts.insert(
        "deploy/hostinger/rust/build.json".to_owned(),
        metadata.as_bytes().to_vec(),
    );
    let omit = runtime_plan
        .get("omit")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    Ok(NativeBuildOutput {
        artifacts,
        runtime,
        omit,
    })
}

/// Reject known server-secret patterns before including content in a release.
fn assert_no_credentials(
    data: &[u8],
    source: &str,
    public_key: &str,
    forbidden_values: &[String],
) -> Result<(), String> {
    if forbidden_values
        .iter()
        .any(|val| !val.is_empty() && data.windows(val.len()).any(|w| w == val.as_bytes()))
    {
        return Err("A private credential value appears in release content.".to_owned());
    }

    let text = String::from_utf8_lossy(data);
    let bytes = text.as_bytes();

    // Check sb_secret_[A-Za-z0-9_-]{16,}
    let mut search_from = 0usize;
    while let Some(pos) = text[search_from..].find("sb_secret_") {
        let start = search_from + pos + "sb_secret_".len();
        let count = bytes[start..]
            .iter()
            .take_while(|&&b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            .count();
        if count >= 16 {
            return Err("Release content contains a secret-key value.".to_owned());
        }
        search_from = start;
    }

    for marker in [
        "-----BEGIN PRIVATE KEY-----",
        "-----BEGIN RSA PRIVATE KEY-----",
        "-----BEGIN EC PRIVATE KEY-----",
        "-----BEGIN OPENSSH PRIVATE KEY-----",
    ] {
        if text.contains(marker) {
            return Err("Release content contains a secret-key value.".to_owned());
        }
    }

    // Check literal credential assignments:
    // (SUPABASE_SERVICE_ROLE_KEY|SUPABASE_SECRET_KEY|POSTGRES_PASSWORD|JWT_SECRET)["']?\s*[:=]\s*(?:"([^"\r\n]+)"|'([^'\r\n]+)'|([^\s#"'`]+))
    for key in [
        "SUPABASE_SERVICE_ROLE_KEY",
        "SUPABASE_SECRET_KEY",
        "POSTGRES_PASSWORD",
        "JWT_SECRET",
    ] {
        let mut from = 0usize;
        while let Some(pos) = text[from..].find(key) {
            let mut idx = from + pos + key.len();
            from = idx;
            let rest = &text[idx..];
            let mut chars = rest.char_indices();
            if let Some((_, ch @ ('"' | '\''))) = chars.next() {
                idx += ch.len_utf8();
            }
            while idx < text.len() {
                let Some(ch) = text[idx..].chars().next() else {
                    break;
                };
                if ch.is_whitespace() {
                    idx += ch.len_utf8();
                } else {
                    break;
                }
            }
            match text[idx..].chars().next() {
                Some(':' | '=') => idx += 1,
                _ => continue,
            }
            while idx < text.len() {
                let Some(ch) = text[idx..].chars().next() else {
                    break;
                };
                if ch.is_whitespace() {
                    idx += ch.len_utf8();
                } else {
                    break;
                }
            }
            let val_slice = &text[idx..];
            let value = if let Some(after) = val_slice.strip_prefix('"') {
                match after.find(['"', '\r', '\n']) {
                    Some(end) if end > 0 && after.as_bytes()[end] == b'"' => &after[..end],
                    _ => continue,
                }
            } else if let Some(after) = val_slice.strip_prefix('\'') {
                match after.find(['\'', '\r', '\n']) {
                    Some(end) if end > 0 && after.as_bytes()[end] == b'\'' => &after[..end],
                    _ => continue,
                }
            } else {
                let end = val_slice
                    .char_indices()
                    .find(|(_, c)| c.is_whitespace() || matches!(c, '#' | '"' | '\'' | '`'))
                    .map_or(val_slice.len(), |(i, _)| i);
                if end == 0 {
                    continue;
                }
                &val_slice[..end]
            };
            if value.encode_utf16().count() >= 12 && !value.starts_with("${") {
                return Err(
                    "Release content contains a literal server credential assignment.".to_owned(),
                );
            }
        }
    }

    // Check JWTs (eyJ<hdr>.<payload>.<sig>) for role == "service_role"
    let is_b64url = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    let mut jwt_from = 0usize;
    while let Some(pos) = text[jwt_from..].find("eyJ") {
        let start = jwt_from + pos;
        let hdr_len = bytes[start..].iter().take_while(|&&b| is_b64url(b)).count();
        jwt_from = start + 3;
        if hdr_len <= 3 || bytes.get(start + hdr_len) != Some(&b'.') {
            continue;
        }
        let pay_start = start + hdr_len + 1;
        let pay_len = bytes[pay_start..]
            .iter()
            .take_while(|&&b| is_b64url(b))
            .count();
        if pay_len == 0 || bytes.get(pay_start + pay_len) != Some(&b'.') {
            continue;
        }
        let sig_start = pay_start + pay_len + 1;
        let sig_len = bytes[sig_start..]
            .iter()
            .take_while(|&&b| is_b64url(b))
            .count();
        if sig_len == 0 {
            continue;
        }
        let payload_b64 = &text[pay_start..pay_start + pay_len];
        let decoded = URL_SAFE_NO_PAD
            .decode(payload_b64)
            .or_else(|_| URL_SAFE.decode(payload_b64));
        if let Ok(decoded_bytes) = decoded
            && let Ok(payload) = serde_json::from_slice::<Value>(&decoded_bytes)
            && payload.get("role").and_then(Value::as_str) == Some("service_role")
        {
            return Err("Release content contains a service-role token.".to_owned());
        }
    }

    if source.starts_with("site/") && text.contains("VITE_SUPABASE_PUBLISHABLE_KEY=") {
        return Err("Frontend output contains an environment file.".to_owned());
    }
    if source.starts_with("site/") && public_key.starts_with("sb_secret_") {
        return Err("Secret key cannot be public build configuration.".to_owned());
    }
    Ok(())
}

// --- Pure-Rust POSIX ustar .tar.gz creation ---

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

fn write_octal(buf: &mut [u8], value: u64) {
    let width = buf.len() - 1;
    let formatted = format!("{value:0width$o}");
    let bytes = formatted.as_bytes();
    let src = &bytes[bytes.len().saturating_sub(width)..];
    buf[..src.len()].copy_from_slice(src);
    buf[width] = 0;
}

fn write_ustar_header(out: &mut impl Write, name: &str, mode: u32, size: u64) -> io::Result<()> {
    let (prefix, short_name) = split_ustar_path(name)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path exceeds ustar bounds"))?;
    let mut block = [0u8; 512];
    block[..short_name.len()].copy_from_slice(short_name.as_bytes());
    write_octal(&mut block[100..108], u64::from(mode & 0o7777));
    write_octal(&mut block[108..116], 0);
    write_octal(&mut block[116..124], 0);
    write_octal(&mut block[124..136], size);
    write_octal(&mut block[136..148], 0);
    block[148..156].fill(b' ');
    block[156] = b'0';
    block[257..263].copy_from_slice(b"ustar\0");
    block[263..265].copy_from_slice(b"00");
    write_octal(&mut block[329..337], 0);
    write_octal(&mut block[337..345], 0);
    if !prefix.is_empty() {
        block[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    }
    let sum: u32 = block.iter().map(|&b| u32::from(b)).sum();
    let cksum = format!("{sum:06o}\0 ");
    block[148..156].copy_from_slice(cksum.as_bytes());
    out.write_all(&block)
}

struct ArchiveEntry<'a> {
    path: &'a str,
    mode: u32,
    data: &'a [u8],
}

fn write_ustar_gz(writer: &mut File, entries: &[ArchiveEntry<'_>]) -> Result<(), String> {
    let mut gz = GzEncoder::new(writer, Compression::default());
    for entry in entries {
        write_ustar_header(&mut gz, entry.path, entry.mode, entry.data.len() as u64)
            .map_err(|e| format!("Failed to write release archive header: {e}"))?;
        gz.write_all(entry.data)
            .map_err(|e| format!("Failed to write release archive entry: {e}"))?;
        let rem = entry.data.len() % 512;
        if rem != 0 {
            let pad = [0u8; 512];
            gz.write_all(&pad[..512 - rem])
                .map_err(|e| format!("Failed to pad release archive entry: {e}"))?;
        }
    }
    let eof = [0u8; 1024];
    gz.write_all(&eof)
        .map_err(|e| format!("Failed to finalize release archive: {e}"))?;
    let writer = gz
        .finish()
        .map_err(|e| format!("Failed to finish gzip release stream: {e}"))?;
    writer
        .sync_all()
        .map_err(|e| format!("Failed to sync release archive: {e}"))?;
    Ok(())
}

fn archive_digest(file: &mut File) -> Result<String, String> {
    file.seek(SeekFrom::Start(0))
        .map_err(|e| format!("Failed to rewind release archive: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let count = file
            .read(&mut buf)
            .map_err(|e| format!("Failed to read release archive digest: {e}"))?;
        if count == 0 {
            return Ok(format!("{:x}", hasher.finalize()));
        }
        hasher.update(&buf[..count]);
    }
}

struct StagedRelease<'a> {
    path: &'a str,
    mode: u32,
    data: Vec<u8>,
    sha256: String,
}

#[cfg(unix)]
struct UnixStageGuard<'a> {
    output_dir: &'a File,
    stage_dir: Option<File>,
    stage_name: String,
}

#[cfg(unix)]
impl Drop for UnixStageGuard<'_> {
    fn drop(&mut self) {
        if let Some(dir) = self.stage_dir.take() {
            let _ = unlinkat(&dir, "cms-release.tar.gz", AtFlags::empty());
            let _ = unlinkat(&dir, "cms-release.json", AtFlags::empty());
        }
        let _ = unlinkat(self.output_dir, &self.stage_name, AtFlags::REMOVEDIR);
    }
}

#[cfg(not(unix))]
struct PortableStageGuard(PathBuf);

#[cfg(not(unix))]
impl Drop for PortableStageGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn publish_release(
    output: &Path,
    staged: &[StagedRelease<'_>],
    manifest_template: &mut ReleaseManifest,
    rust: bool,
    #[cfg(test)] hooks: Option<&TestHooks>,
) -> Result<(), String> {
    let entries: Vec<ArchiveEntry<'_>> = staged
        .iter()
        .map(|item| ArchiveEntry {
            path: item.path,
            mode: item.mode,
            data: &item.data,
        })
        .collect();

    #[cfg(unix)]
    {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(output)
            .map_err(|e| format!("Cannot create release output directory: {e}"))?;

        let output_fd = open(
            output,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|e| format!("Cannot open release output directory: {e}"))?;
        let output_file = File::from(output_fd);
        let dir_meta = output_file
            .metadata()
            .map_err(|e| format!("Cannot inspect release output directory: {e}"))?;
        if !dir_meta.is_dir()
            || dir_meta.uid() != geteuid().as_raw()
            || (dir_meta.mode() & 0o022) != 0
        {
            return Err(
                "Release output must be an owned directory without shared write access.".to_owned(),
            );
        }
        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.after_output_stat
        {
            f()?;
        }

        if statat(
            &output_file,
            "cms-release.tar.gz",
            AtFlags::SYMLINK_NOFOLLOW,
        )
        .is_ok()
            || statat(&output_file, "cms-release.json", AtFlags::SYMLINK_NOFOLLOW).is_ok()
        {
            return Err("Refusing to overwrite an existing release artifact.".to_owned());
        }

        let stage_name = format!(".luminovia-release-{}", random_hex(6)?);
        mkdirat(&output_file, &stage_name, Mode::RWXU)
            .map_err(|e| format!("Cannot create release staging directory: {e}"))?;
        let mut stage_guard = UnixStageGuard {
            output_dir: &output_file,
            stage_dir: None,
            stage_name: stage_name.clone(),
        };
        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.after_stage_create
        {
            f()?;
        }
        let stage_fd = openat(
            &output_file,
            &stage_name,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|e| format!("Cannot open release staging directory: {e}"))?;
        let stage_file = File::from(stage_fd);
        stage_guard.stage_dir = Some(
            stage_file
                .try_clone()
                .map_err(|e| format!("Cannot clone stage directory handle: {e}"))?,
        );

        let archive_fd = openat(
            &stage_file,
            "cms-release.tar.gz",
            OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|e| format!("Cannot create staged release archive: {e}"))?;
        let mut archive_file = File::from(archive_fd);
        archive_file
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("Cannot set staged archive permissions: {e}"))?;

        write_ustar_gz(&mut archive_file, &entries)?;
        let archive_meta = archive_file
            .metadata()
            .map_err(|e| format!("Cannot stat staged release archive: {e}"))?;
        if rust && archive_meta.len() > MAX_NATIVE_ARCHIVE_BYTES {
            return Err("Native CMS release exceeds the KVM1 archive limit.".to_owned());
        }
        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.before_archive_digest
        {
            f()?;
        }
        manifest_template.archive_sha256 = archive_digest(&mut archive_file)?;
        drop(archive_file);

        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.before_staged_manifest_write
        {
            f()?;
        }

        let manifest_fd = openat(
            &stage_file,
            "cms-release.json",
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|e| format!("Cannot create staged release manifest: {e}"))?;
        let mut manifest_file = File::from(manifest_fd);
        manifest_file
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("Cannot set staged manifest permissions: {e}"))?;
        let mut manifest_bytes = serde_json::to_vec_pretty(manifest_template)
            .map_err(|e| format!("Cannot serialize release manifest: {e}"))?;
        manifest_bytes.push(b'\n');
        manifest_file
            .write_all(&manifest_bytes)
            .and_then(|_| manifest_file.sync_all())
            .map_err(|e| format!("Cannot write staged release manifest: {e}"))?;
        drop(manifest_file);

        let pub_err = || {
            "Release publication failed; refusing to overwrite existing artifacts. Inspect the output before retrying.".to_owned()
        };
        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.before_link_archive
        {
            f().map_err(|_| pub_err())?;
        }
        linkat(
            &stage_file,
            "cms-release.tar.gz",
            &output_file,
            "cms-release.tar.gz",
            AtFlags::empty(),
        )
        .map_err(|_| pub_err())?;

        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.before_link_manifest
        {
            f().map_err(|_| pub_err())?;
        }
        linkat(
            &stage_file,
            "cms-release.json",
            &output_file,
            "cms-release.json",
            AtFlags::empty(),
        )
        .map_err(|_| pub_err())?;

        output_file.sync_all().map_err(|_| pub_err())?;
        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.after_output_sync
        {
            f().map_err(|_| pub_err())?;
        }
        Ok(())
    }

    #[cfg(not(unix))]
    {
        fs::create_dir_all(output)
            .map_err(|e| format!("Cannot create release output directory: {e}"))?;
        let out_meta = fs::symlink_metadata(output)
            .map_err(|e| format!("Cannot inspect release output directory: {e}"))?;
        if out_meta.file_type().is_symlink() || !out_meta.is_dir() {
            return Err(
                "Release output must be an owned directory without shared write access.".to_owned(),
            );
        }
        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.after_output_stat
        {
            f()?;
        }
        let final_archive = output.join("cms-release.tar.gz");
        let final_manifest = output.join("cms-release.json");
        if fs::symlink_metadata(&final_archive).is_ok()
            || fs::symlink_metadata(&final_manifest).is_ok()
        {
            return Err("Refusing to overwrite an existing release artifact.".to_owned());
        }
        let stage_dir = output.join(format!(".luminovia-release-{}", random_hex(6)?));
        fs::create_dir(&stage_dir)
            .map_err(|e| format!("Cannot create release staging directory: {e}"))?;
        let _guard = PortableStageGuard(stage_dir.clone());
        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.after_stage_create
        {
            f()?;
        }

        let staged_archive = stage_dir.join("cms-release.tar.gz");
        let staged_manifest = stage_dir.join("cms-release.json");
        let mut archive_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&staged_archive)
            .map_err(|e| format!("Cannot create staged release archive: {e}"))?;
        write_ustar_gz(&mut archive_file, &entries)?;
        let archive_meta = archive_file
            .metadata()
            .map_err(|e| format!("Cannot stat staged release archive: {e}"))?;
        if rust && archive_meta.len() > MAX_NATIVE_ARCHIVE_BYTES {
            return Err("Native CMS release exceeds the KVM1 archive limit.".to_owned());
        }
        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.before_archive_digest
        {
            f()?;
        }
        manifest_template.archive_sha256 = archive_digest(&mut archive_file)?;
        drop(archive_file);

        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.before_staged_manifest_write
        {
            f()?;
        }
        let mut manifest_bytes = serde_json::to_vec_pretty(manifest_template)
            .map_err(|e| format!("Cannot serialize release manifest: {e}"))?;
        manifest_bytes.push(b'\n');
        let mut manifest_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged_manifest)
            .map_err(|e| format!("Cannot create staged release manifest: {e}"))?;
        manifest_file
            .write_all(&manifest_bytes)
            .and_then(|_| manifest_file.sync_all())
            .map_err(|e| format!("Cannot write staged release manifest: {e}"))?;
        drop(manifest_file);

        let pub_err = || {
            "Release publication failed; refusing to overwrite existing artifacts. Inspect the output before retrying.".to_owned()
        };
        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.before_link_archive
        {
            f().map_err(|_| pub_err())?;
        }
        fs::hard_link(&staged_archive, &final_archive).map_err(|_| pub_err())?;
        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.before_link_manifest
        {
            f().map_err(|_| pub_err())?;
        }
        fs::hard_link(&staged_manifest, &final_manifest).map_err(|_| pub_err())?;
        #[cfg(test)]
        if let Some(h) = hooks
            && let Some(ref f) = h.after_output_sync
        {
            f().map_err(|_| pub_err())?;
        }
        Ok(())
    }
}

fn verify_checkout(source_root: &Path, commit: &str) -> Result<(), String> {
    let head = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(source_root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Command failed: git rev-parse HEAD: {e}"))?;
    if !head.status.success() {
        return Err("Command failed: git rev-parse HEAD".to_owned());
    }
    let actual = String::from_utf8_lossy(&head.stdout).trim().to_owned();
    if actual != commit {
        return Err("Release commit does not match the checked-out source.".to_owned());
    }
    let status = Command::new("git")
        .args(["status", "--porcelain", "--untracked-files=no"])
        .current_dir(source_root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Command failed: git status: {e}"))?;
    if !status.status.success() {
        return Err("Command failed: git status".to_owned());
    }
    if !status.stdout.is_empty() {
        return Err("Release source has uncommitted tracked changes.".to_owned());
    }
    Ok(())
}

/// Validate build configuration, source inventory, and runtime contract before
/// creating the release archive and SHA-256 manifest.
fn create_release(options: ReleaseOptions) -> Result<ReleaseResult, String> {
    let source_root = fs::canonicalize(&options.source_root)
        .map_err(|e| format!("Invalid release source root: {e}"))?;
    let output = if options.output_directory.is_absolute() {
        options.output_directory.clone()
    } else {
        env::current_dir()
            .map_err(|e| format!("Cannot resolve current directory: {e}"))?
            .join(&options.output_directory)
    };
    let commit = options.commit.as_deref().unwrap_or("");
    let (switches, rust) = Switches::from_env()?;
    let storage_only = switches.storage_only;
    let delivery_only = switches.delivery_only;
    let no_edge = switches.no_edge;
    let native_compose = switches.native_compose;

    if !rust
        && (delivery_only
            || no_edge
            || native_compose
            || switches.lti_full_ingress
            || switches.documents_ingress
            || switches.branding_ingress
            || switches.account_invites_ingress
            || switches.account_create_ingress
            || switches.deletions_ingress)
    {
        return Err("Native delivery and storage-only routes require a Rust package.".to_owned());
    }
    if storage_only && (!rust || options.installed_baseline.as_deref() != Some(BASELINE_BUILD)) {
        return Err(
            "Storage-only packaging requires native binaries and the verified KVM baseline."
                .to_owned(),
        );
    }
    if rust && (!options.verify_git || fs::canonicalize(".").ok().as_ref() != Some(&source_root)) {
        return Err("Native packaging requires the verified checkout.".to_owned());
    }

    if !is_hex(commit, 40) {
        return Err("Expected an exact lowercase 40-character source commit.".to_owned());
    }
    let public_key = options
        .public_config
        .publishable_key
        .as_deref()
        .unwrap_or("");
    let valid_pub_key = public_key
        .strip_prefix("sb_publishable_")
        .is_some_and(|rest| {
            rest.len() >= 20
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        });
    if options.public_config.api_url.as_deref() != Some(API_URL) || !valid_pub_key {
        return Err("Expected the CMS public API URL and a publishable browser key.".to_owned());
    }

    if options.verify_git {
        verify_checkout(&source_root, commit)?;
    }

    let mut checked_inputs: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    if storage_only {
        let name = "deploy/hostinger/Caddyfile";
        let gateway = source_root.join(name);
        plain_file(&gateway, &source_root)?;
        let input = read_worker_input(
            &gateway,
            #[cfg(test)]
            options
                .hooks
                .as_ref()
                .and_then(|h| h.on_worker_input_stat.as_deref())
                .map(|f| f as &dyn Fn(&Path) -> Result<(), String>),
        )?;
        checked_inputs.insert(name.to_owned(), input);
    }
    if !no_edge {
        for (rel, expected) in compatibility_contracts()? {
            let path = source_root.join(rel);
            plain_file(&path, &source_root)?;
            let input = read_worker_input(
                &path,
                #[cfg(test)]
                options
                    .hooks
                    .as_ref()
                    .and_then(|h| h.on_worker_input_stat.as_deref())
                    .map(|f| f as &dyn Fn(&Path) -> Result<(), String>),
            )?;
            if input != expected.as_bytes() {
                return Err(
                    "Refresh Edge contracts with luminovia-ops --validate-portal-registry"
                        .to_owned(),
                );
            }
            checked_inputs.insert(rel.to_owned(), input);
        }
    }

    let tracked: Option<BTreeSet<String>> = if !options.verify_git {
        None
    } else {
        let ls = Command::new("git")
            .args(["ls-files", "-z"])
            .current_dir(&source_root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("Failed to list tracked files: {e}"))?;
        if !ls.status.success() {
            return Err("Failed to list tracked files.".to_owned());
        }
        let mut set = BTreeSet::new();
        for item in ls.stdout.split(|&b| b == 0) {
            if !item.is_empty() {
                let s = std::str::from_utf8(item).map_err(|_| "Unsafe release path.".to_owned())?;
                set.insert(s.to_owned());
            }
        }
        Some(set)
    };

    let mut collected: BTreeMap<String, PathBuf> = BTreeMap::new();
    collect_tree(&source_root, "dist", "site", &mut collected)?;

    let incremental = options.installed_baseline.is_some();
    let history = release_history(
        &source_root,
        tracked.as_ref(),
        options.installed_baseline.as_deref(),
        storage_only,
    )?;

    let mut prefix_rows: Vec<Value> = Vec::new();
    let mut installed_migration_prefix = history.installed.clone();
    if incremental && installed_migration_prefix.is_none() {
        let mut raw_rows = String::from("[");
        for (idx, (file, bytes)) in history.archived.iter().enumerate() {
            let p = format!("supabase/migrations/{file}");
            let h = sha256_hex(bytes);
            if idx != 0 {
                raw_rows.push(',');
            }
            raw_rows.push_str(&format!(r#"{{"path":"{p}","sha256":"{h}"}}"#));
            prefix_rows.push(json!({"path": p, "sha256": h}));
        }
        raw_rows.push(']');
        installed_migration_prefix = check_release_prefix(&prefix_rows, raw_rows.as_bytes());
        if options.installed_baseline.as_deref() != Some(BASELINE_BUILD)
            || installed_migration_prefix.is_none()
        {
            return Err("Unverified installed migration baseline.".to_owned());
        }
    }

    for name in &history.loose {
        let path = format!("supabase/migrations/{name}");
        safe_path(&path)?;
        let source = source_root.join(&path);
        plain_file(&source, &source_root)?;
        if collected.contains_key(&path) {
            return Err("Duplicate release path.".to_owned());
        }
        collected.insert(path, source);
    }

    let bootstrap = collect_bootstrap_files(&source_root, &mut collected, native_compose)?;
    let bundle_delivery = collect_runtime_files(
        &source_root,
        &mut collected,
        no_edge,
        storage_only,
        delivery_only,
    )?;

    if options.forbidden_values.iter().any(|v| v.len() < 8) {
        return Err("Invalid private-value exclusion configuration.".to_owned());
    }

    let mut generated: BTreeMap<String, Vec<u8>> = if bundle_delivery {
        #[cfg(test)]
        if let Some(f) = options
            .hooks
            .as_ref()
            .and_then(|h| h.worker_artifacts.as_ref())
        {
            f(&source_root, tracked.as_ref())?
        } else {
            worker_artifacts(
                &source_root,
                tracked.as_ref(),
                options
                    .hooks
                    .as_ref()
                    .and_then(|h| h.on_worker_input_stat.as_deref())
                    .map(|f| f as PathHookRef<'_>),
            )?
        }
        #[cfg(not(test))]
        worker_artifacts(&source_root, tracked.as_ref())?
    } else {
        BTreeMap::new()
    };

    if !rust {
        #[cfg(test)]
        let plan_bytes =
            if let Some(f) = options.hooks.as_ref().and_then(|h| h.capture_plan.as_ref()) {
                f()?
            } else {
                checkout_capture_plan(&source_root)?
            };
        #[cfg(not(test))]
        let plan_bytes = checkout_capture_plan(&source_root)?;
        generated.insert(PLAN_PATH.to_owned(), plan_bytes);
    }
    if !storage_only && collected.contains_key("deploy/hostinger/reset-live.py") {
        #[cfg(test)]
        let reset_bytes =
            if let Some(f) = options.hooks.as_ref().and_then(|h| h.reset_plan.as_ref()) {
                f()?
            } else {
                reset_queries(&source_root)?
            };
        #[cfg(not(test))]
        let reset_bytes = reset_queries(&source_root)?;
        generated.insert(RESET_PLAN_PATH.to_owned(), reset_bytes);
    }

    let mut native_runtime: Option<Value> = None;
    let mut expected_native_migrations: Option<Vec<(String, String)>> = None;
    if rust {
        let tracked_ref = tracked
            .as_ref()
            .ok_or_else(|| "Missing native runtime input.".to_owned())?;
        let mut reviewed_bytes = |name: &str| -> Result<Vec<u8>, String> {
            if !tracked_ref.contains(name) || !collected.contains_key(name) {
                return Err("Missing native runtime input.".to_owned());
            }
            let src = &collected[name];
            plain_file(src, &source_root)?;
            let bytes = read_worker_input(
                src,
                #[cfg(test)]
                None,
            )?;
            checked_inputs.insert(name.to_owned(), bytes.clone());
            Ok(bytes)
        };
        let reviewed_str = |name: &str,
                            cb: &mut dyn FnMut(&str) -> Result<Vec<u8>, String>|
         -> Result<String, String> {
            String::from_utf8(cb(name)?)
                .map_err(|_| "Invalid UTF-8 in native runtime input.".to_owned())
        };

        let mut runtime_inputs = Map::new();
        runtime_inputs.insert(
            "installed".to_owned(),
            history
                .installed
                .as_ref()
                .map(|i| serde_json::to_value(i).unwrap_or(Value::Null))
                .unwrap_or(Value::Null),
        );
        if history.installed.is_none() {
            runtime_inputs.remove("installed");
        }
        runtime_inputs.insert("switches".to_owned(), switches.to_json());
        runtime_inputs.insert(
            "backend".to_owned(),
            Value::String(reviewed_str(COMPOSE_FILE, &mut reviewed_bytes)?),
        );
        runtime_inputs.insert(
            "web".to_owned(),
            Value::String(reviewed_str(WEB_COMPOSE, &mut reviewed_bytes)?),
        );
        let prov_str = reviewed_str(
            "deploy/hostinger/selfhost/postgres-upgrade-provenance.json",
            &mut reviewed_bytes,
        )?;
        runtime_inputs.insert(
            "provenance".to_owned(),
            serde_json::from_str(&prov_str)
                .map_err(|_| "Invalid native provenance JSON.".to_owned())?,
        );
        if collected.contains_key(PG_PROOF) {
            let proof_str = reviewed_str(PG_PROOF, &mut reviewed_bytes)?;
            let proof_val: Value = serde_json::from_str(&proof_str)
                .map_err(|_| "Invalid native proof JSON.".to_owned())?;
            let wire = extract_json_field_raw(&proof_str, "migrationInventory")?
                .unwrap_or_else(|| "null".to_owned());
            runtime_inputs.insert("proof".to_owned(), proof_val);
            runtime_inputs.insert("inventoryWire".to_owned(), Value::String(wire));
        }
        if !storage_only {
            let mut rows = Vec::new();
            let mut mig_pairs = Vec::new();
            for (file, bytes) in &history.archived {
                let p = format!("supabase/migrations/{file}");
                let h = sha256_hex(bytes);
                rows.push(json!({"path": p, "sha256": h}));
                mig_pairs.push((p, h));
            }
            for file in &history.loose {
                let p = format!("supabase/migrations/{file}");
                let h = sha256_hex(&reviewed_bytes(&p)?);
                rows.push(json!({"path": p, "sha256": h}));
                mig_pairs.push((p, h));
            }
            expected_native_migrations = Some(mig_pairs);
            runtime_inputs.insert("migrations".to_owned(), Value::Array(rows));
        } else {
            let mut boot_map = Map::new();
            for (name, bytes) in &bootstrap {
                if !tracked_ref.contains(name) {
                    return Err("Missing native runtime input.".to_owned());
                }
                boot_map.insert(
                    name[DATABASE_ROOT.len()..].to_owned(),
                    Value::String(sha256_hex(bytes)),
                );
            }
            runtime_inputs.insert("bootstrap".to_owned(), Value::Object(boot_map));
            if !no_edge {
                runtime_inputs.insert("deliveryOnly".to_owned(), Value::Bool(delivery_only));
                let paths: Vec<Value> = collected
                    .keys()
                    .chain(generated.keys())
                    .filter(|p| !p.starts_with("site/"))
                    .map(|p| Value::String(p.clone()))
                    .collect();
                runtime_inputs.insert("paths".to_owned(), Value::Array(paths));
            } else {
                drop(reviewed_bytes);
                checked_inputs.remove(COMPOSE_FILE);
                collected.remove(COMPOSE_FILE);
                if native_compose {
                    collected.remove("deploy/hostinger/selfhost/compose.native.yml");
                }
                let paths: Vec<Value> = collected
                    .keys()
                    .filter(|p| !p.starts_with("site/"))
                    .map(|p| Value::String(p.clone()))
                    .collect();
                runtime_inputs.insert("paths".to_owned(), Value::Array(paths));
            }
            let gateway_str = std::str::from_utf8(
                checked_inputs
                    .get("deploy/hostinger/Caddyfile")
                    .ok_or_else(|| "Missing native runtime input.".to_owned())?,
            )
            .map_err(|_| "Invalid UTF-8 in Caddyfile.".to_owned())?;
            runtime_inputs.insert("gateway".to_owned(), Value::String(gateway_str.to_owned()));
        }
        let built = rust_artifacts(
            &source_root,
            commit,
            delivery_only,
            no_edge,
            native_compose,
            &mut runtime_inputs,
        )?;
        native_runtime = Some(built.runtime);
        for path in built.omit {
            if !storage_only
                || no_edge
                || !path.starts_with("supabase/functions/")
                || collected.remove(&path).is_none()
            {
                return Err("Unexpected native retirement path.".to_owned());
            }
        }
        if no_edge {
            if !built.artifacts.contains_key(WEB_COMPOSE) {
                return Err("Missing native web service.".to_owned());
            }
            checked_inputs.remove(WEB_COMPOSE);
            collected.remove(WEB_COMPOSE);
        }
        for (path, data) in built.artifacts {
            if generated.contains_key(&path) || collected.contains_key(&path) {
                return Err("Duplicate release path.".to_owned());
            }
            generated.insert(path, data);
        }
    }

    if !incremental {
        for (file, bytes) in history.archived {
            let path = format!("supabase/migrations/{file}");
            if generated.contains_key(&path) || collected.contains_key(&path) {
                return Err("Duplicate release path.".to_owned());
            }
            generated.insert(path, bytes);
        }
    }

    // Merge collected & generated entries sorted lexicographically by archive path.
    let mut all_paths: BTreeSet<String> = collected.keys().cloned().collect();
    all_paths.extend(generated.keys().cloned());

    let mut staged_entries: Vec<StagedRelease<'_>> = Vec::with_capacity(all_paths.len());
    let mut total = 0u64;
    let mut configured_bundle = false;

    for name in &all_paths {
        safe_path_profile(name, no_edge)?;
        let (data, expected_size, mode) = if let Some(bytes) = generated.get(name) {
            let mode = if is_native_binary_path(name) {
                0o755u32
            } else {
                0o644u32
            };
            (bytes.clone(), bytes.len() as u64, mode)
        } else {
            let path = &collected[name];
            let info = plain_file(path, &source_root)?;
            if let Some(ref tracked_set) = tracked
                && !name.starts_with("site/")
            {
                let rel = path
                    .strip_prefix(&source_root)
                    .map_err(|_| "Source path escapes the checkout.".to_owned())?
                    .to_string_lossy()
                    .replace('\\', "/");
                if !tracked_set.contains(&rel) {
                    return Err(
                        "Runtime input is not tracked by the release source commit.".to_owned()
                    );
                }
            }
            let bytes = match bootstrap.get(name) {
                Some(pinned) => pinned.clone(),
                None => fs::read(path).map_err(|e| format!("Failed to read release file: {e}"))?,
            };
            let mode = if info.executable { 0o755 } else { 0o644 };
            (bytes, info.size, mode)
        };

        if let Some(checked) = checked_inputs.get(name)
            && checked != &data
        {
            return Err("Checked runtime input changed during release assembly.".to_owned());
        }
        total += data.len() as u64;
        if total > MAX_TOTAL_BYTES || data.len() as u64 != expected_size {
            return Err("Release input changed or exceeded its size bound.".to_owned());
        }
        assert_no_credentials(&data, name, public_key, &options.forbidden_values)?;

        if name.starts_with("site/")
            && name.ends_with(".js")
            && data.windows(API_URL.len()).any(|w| w == API_URL.as_bytes())
            && data
                .windows(public_key.len())
                .any(|w| w == public_key.as_bytes())
        {
            configured_bundle = true;
        }
        let sha256 = sha256_hex(&data);
        staged_entries.push(StagedRelease {
            path: name.as_str(),
            mode,
            data,
            sha256,
        });
    }

    if !staged_entries.iter().any(|f| f.path == "site/index.html") || !configured_bundle {
        return Err("Frontend build is missing its CMS public configuration.".to_owned());
    }
    if options.verify_git {
        verify_checkout(&source_root, commit)?;
    }

    let mut migrations: Vec<ManifestMigration> = staged_entries
        .iter()
        .filter(|f| f.path.starts_with("supabase/migrations/"))
        .map(|f| {
            let tail = f
                .path
                .strip_prefix("supabase/migrations/")
                .ok_or_else(|| "Unexpected migration path.".to_owned())?;
            let version =
                migration_version(tail).map_err(|_| "Unexpected migration path.".to_owned())?;
            Ok(ManifestMigration {
                version: version.to_owned(),
                path: f.path.to_owned(),
                sha256: f.sha256.clone(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    migrations.sort_by(|a, b| a.version.cmp(&b.version));

    let unique_versions: BTreeSet<&str> = migrations.iter().map(|m| m.version.as_str()).collect();
    if (migrations.is_empty() && !incremental) || unique_versions.len() != migrations.len() {
        return Err("Invalid migration inventory.".to_owned());
    }
    if storage_only && !migrations.is_empty() {
        return Err("Unexpected migrations in a storage-only package.".to_owned());
    }
    if storage_only && (native_runtime.is_none() || history.installed.is_none()) {
        return Err("Native runtime requires the verified installed baseline.".to_owned());
    }
    if rust && native_runtime.is_none() {
        return Err("Missing Rust runtime decision.".to_owned());
    }

    let mut combined_migrations: Vec<(String, String)> = Vec::new();
    for val in &prefix_rows {
        if let (Some(p), Some(h)) = (
            val.get("path").and_then(Value::as_str),
            val.get("sha256").and_then(Value::as_str),
        ) {
            combined_migrations.push((p.to_owned(), h.to_owned()));
        }
    }
    for m in &migrations {
        combined_migrations.push((m.path.clone(), m.sha256.clone()));
    }

    if rust && !storage_only && expected_native_migrations.as_ref() != Some(&combined_migrations) {
        return Err("Migration inventory changed during native release assembly.".to_owned());
    }

    let runtime = match native_runtime {
        Some(rt) => rt,
        None => {
            let find_text = |target: &str| -> Result<&str, String> {
                let item = staged_entries
                    .iter()
                    .find(|e| e.path == target)
                    .ok_or_else(|| format!("Missing runtime input: {target}"))?;
                std::str::from_utf8(&item.data)
                    .map_err(|_| format!("Invalid UTF-8 in runtime input: {target}"))
            };
            let backend_compose = find_text(COMPOSE_FILE)?;
            let web_compose = find_text(WEB_COMPOSE)?;
            let provenance_raw =
                find_text("deploy/hostinger/selfhost/postgres-upgrade-provenance.json")?;
            let proof_raw = staged_entries
                .iter()
                .find(|e| e.path == PG_PROOF)
                .map(|e| {
                    std::str::from_utf8(&e.data)
                        .map_err(|_| "Invalid UTF-8 in PG proof.".to_owned())
                })
                .transpose()?;
            staged_runtime(
                backend_compose,
                web_compose,
                provenance_raw,
                proof_raw,
                &combined_migrations,
                history.installed.as_ref(),
                &switches,
            )?
        }
    };

    let files: Vec<ManifestFile> = staged_entries
        .iter()
        .map(|s| ManifestFile {
            path: s.path.to_owned(),
            sha256: s.sha256.clone(),
            size: s.data.len() as u64,
        })
        .collect();

    let mut manifest = ReleaseManifest {
        schema_version: 1,
        repository: REPOSITORY.to_owned(),
        branch: BRANCH.to_owned(),
        commit: commit.to_owned(),
        archive_sha256: String::new(),
        site_entry: "site/index.html".to_owned(),
        public_build: PublicBuild {
            api_url: API_URL.to_owned(),
            publishable_key_sha256: sha256_hex(public_key.as_bytes()),
        },
        files,
        migrations,
        installed_migration_prefix: if incremental {
            installed_migration_prefix
        } else {
            None
        },
        runtime,
    };

    publish_release(
        &output,
        &staged_entries,
        &mut manifest,
        rust,
        #[cfg(test)]
        options.hooks.as_ref(),
    )?;

    Ok(ReleaseResult {
        archive_path: output.join("cms-release.tar.gz"),
        manifest_path: output.join("cms-release.json"),
        manifest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder as ReadGzDecoder;
    use std::sync::{
        Arc, Barrier, Mutex,
        atomic::{AtomicUsize, Ordering},
    };
    use tempfile::TempDir;

    const TEST_COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const TEST_PUBLIC_KEY: &str = "sb_publishable_ExamplePublicBuildValueExamplePublicBuildValue";

    fn test_image(repo: &str) -> String {
        format!("{repo}@sha256:{}", "a".repeat(64))
    }

    fn test_postgres() -> String {
        test_image("supabase/postgres:17.12.0.000")
    }

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("backend has parent repo root")
            .to_path_buf()
    }

    fn database_files() -> Vec<String> {
        [
            "_supabase.sql",
            "jwt.sql",
            "logs.sql",
            "pooler.sql",
            "realtime.sql",
            "roles.sql",
            "webhooks.sql",
        ]
        .into_iter()
        .map(|name| format!("{DATABASE_ROOT}{name}"))
        .collect()
    }

    fn native_database_files() -> Vec<String> {
        ["_supabase.sql", "jwt.sql", "realtime.sql", "roles.sql"]
            .into_iter()
            .map(|name| format!("{DATABASE_ROOT}{name}"))
            .collect()
    }

    fn deployment_monitor_files() -> [&'static str; 3] {
        [
            "deploy/hostinger/maintenance/deployment_monitor.py",
            "deploy/hostinger/maintenance/luminovia-deployment-monitor.service",
            "deploy/hostinger/maintenance/luminovia-deployment-monitor.timer",
        ]
    }

    fn new_runtime_files() -> [&'static str; 6] {
        [
            "deploy/hostinger/updates/luminovia-update.service",
            "deploy/hostinger/updates/luminovia-update.timer",
            "deploy/hostinger/maintenance/atomic_recovery.py",
            "deploy/hostinger/maintenance/configure-os-daily.sh",
            "deploy/hostinger/backups/complete_backup.py",
            "deploy/hostinger/backups/extension-recovery.json",
        ]
    }

    const HTTP_ECE_LICENSE_FIXTURE: &[u8] = include_bytes!(
        "../../../../deploy/hostinger/notification-push/licenses/http_ece-LICENSE.txt"
    );

    fn extract_database_volumes() -> String {
        let mut out = String::from("    volumes:\n");
        for mount in database_mounts::MOUNTS {
            out.push_str(&format!("      - {mount}\n"));
        }
        out
    }

    /// Pure-Rust `.tar.gz` reader returning `(content, mode)` per entry for test verification across Windows & Linux.
    fn read_tar_gz_with_modes(archive: &Path) -> BTreeMap<String, (Vec<u8>, u32)> {
        let file = File::open(archive).unwrap();
        let mut gz = ReadGzDecoder::new(file);
        let mut tar_bytes = Vec::new();
        gz.read_to_end(&mut tar_bytes).unwrap();
        let mut out = BTreeMap::new();
        let mut offset = 0usize;
        while offset + 512 <= tar_bytes.len() {
            let hdr = &tar_bytes[offset..offset + 512];
            offset += 512;
            if hdr.iter().all(|&b| b == 0) {
                break;
            }
            let cksum_field = std::str::from_utf8(&hdr[148..156])
                .unwrap()
                .trim_end_matches(['\0', ' ']);
            let recorded_sum = u32::from_str_radix(cksum_field, 8).unwrap();
            let computed_sum: u32 = hdr[..148]
                .iter()
                .chain(std::iter::repeat_n(&b' ', 8))
                .chain(&hdr[156..512])
                .map(|&b| u32::from(b))
                .sum();
            assert_eq!(recorded_sum, computed_sum, "tar header checksum mismatch");
            let mode_str = std::str::from_utf8(&hdr[100..108])
                .unwrap()
                .trim_end_matches(['\0', ' ']);
            let mode = u32::from_str_radix(mode_str, 8).unwrap();
            let name_raw = std::str::from_utf8(&hdr[..100])
                .unwrap()
                .trim_end_matches('\0');
            let prefix_raw = std::str::from_utf8(&hdr[345..500])
                .unwrap()
                .trim_end_matches('\0');
            let path = if prefix_raw.is_empty() {
                name_raw.to_owned()
            } else {
                format!("{prefix_raw}/{name_raw}")
            };
            let size_str = std::str::from_utf8(&hdr[124..136])
                .unwrap()
                .trim_end_matches(['\0', ' ']);
            let size = usize::from_str_radix(size_str, 8).unwrap();
            let content = tar_bytes[offset..offset + size].to_vec();
            out.insert(path, (content, mode));
            let padded = size.div_ceil(512) * 512;
            offset += padded;
        }
        out
    }

    fn read_tar_gz(archive: &Path) -> BTreeMap<String, Vec<u8>> {
        read_tar_gz_with_modes(archive)
            .into_iter()
            .map(|(k, (data, _))| (k, data))
            .collect()
    }

    struct Fixture {
        _temp: TempDir,
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let temp = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(temp.path()).unwrap();
            let f = Self { _temp: temp, root };
            f.populate();
            f
        }

        fn put(&self, rel: &str, content: impl AsRef<[u8]>) {
            let p = self.root.join(rel);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(p, content.as_ref()).unwrap();
        }

        fn populate(&self) {
            self.put(
                "dist/index.html",
                r#"<html><script type="module" src="/assets/app.js"></script></html>"#,
            );
            self.put(
                "dist/assets/app.js",
                format!(
                    "const url={};const key={};",
                    json!(API_URL),
                    json!(TEST_PUBLIC_KEY)
                ),
            );
            self.put(
                "dist/assets/logo.svg",
                r#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#,
            );
            self.put(
                "supabase/functions/files/index.ts",
                "Deno.serve(() => new Response('fictional fixture'));",
            );
            self.put(
                "supabase/functions/files/handler_test.ts",
                "sb_secret_FictionalFixtureMustNeverShip123456789",
            );
            self.put(
                "supabase/migrations/20261115111133_fixture.sql",
                concat!(
                    "beg",
                    "in;\ncreate table public.example(id uuid);\ncommit;\n"
                ),
            );
            for (path, content) in compatibility_contracts().unwrap() {
                self.put(path, content);
            }
            self.put(
                "supabase/templates/invite.html",
                "<html>{{ .TokenHash }}</html>",
            );
            self.put(
                "supabase/templates/recovery.html",
                "<html>{{ .ConfirmationURL }}</html>",
            );
            self.put(
                "supabase/templates/authenticator-enrolled.html",
                "<html>Authenticator added</html>",
            );
            self.put(
                "supabase/templates/authenticator-unenrolled.html",
                "<html>Authenticator removed</html>",
            );

            let db_vols = extract_database_volumes();
            let services = [
                ("db", test_postgres()),
                ("auth", test_image("supabase/gotrue:v2.197.0")),
                ("rest", test_image("postgrest/postgrest:v14.18")),
                ("realtime", test_image("supabase/realtime:v2.148.3")),
                ("storage", test_image("supabase/storage-api:v1.89.12")),
                ("functions", test_image("supabase/edge-runtime:v1.77.9")),
                ("mail-relay", test_image("python:3.13.11-slim-bookworm")),
                ("api-gw", test_image("envoyproxy/envoy:v1.39.6")),
                (
                    "mailpit",
                    test_image("public.ecr.aws/supabase/mailpit:v1.31.3"),
                ),
            ];
            let mut compose_txt = String::from("services:\n");
            for (svc, img) in services {
                compose_txt.push_str(&format!("  {svc}:\n    image: {img}\n"));
                if svc == "db" {
                    compose_txt.push_str(&db_vols);
                }
            }
            self.put(COMPOSE_FILE, compose_txt);
            self.put(
                WEB_COMPOSE,
                format!(
                    "services:\n  web:\n    image: {}\n",
                    test_image("caddy:2-alpine")
                ),
            );
            self.put(
                "deploy/hostinger/Caddyfile",
                "{$PORTAL_DOMAIN} { file_server }\n",
            );
            self.put(
                "deploy/hostinger/instance.json",
                serde_json::to_string(&json!({"environment": "development"})).unwrap(),
            );
            self.put(
                "deploy/hostinger/selfhost/postgres-upgrade-provenance.json",
                serde_json::to_string(&json!({
                    "schemaVersion": 1,
                    "reviewed": true,
                    "targetImage": test_postgres(),
                    "candidateRestorePassed": true,
                    "migrationSourcesExact": true,
                    "roleAndMembershipExact": true,
                    "persistentFilesExact": true,
                    "validation": {"helperSelfTestPassed": true},
                }))
                .unwrap(),
            );
            self.put(
                "deploy/hostinger/selfhost/runtime/index.ts",
                "Deno.serve(() => new Response('router'));",
            );
            self.put(
                "deploy/hostinger/supabase/upstream/volumes/api/envoy/envoy.yaml",
                "dynamic_resources: {}",
            );
            self.put(
                "deploy/hostinger/selfhost/envoy/cds.native.yaml",
                "resources: []\n",
            );
            self.put(
                "deploy/hostinger/selfhost/envoy/lds.template.yaml",
                "resources: []\n",
            );
            self.put(
                "deploy/hostinger/selfhost/envoy/cds.yaml",
                "resources: []\n",
            );
            self.put(
                "deploy/hostinger/supabase/images.lock.json",
                r#"{"images":[]}"#,
            );
            self.put(
                "deploy/hostinger/supabase/upstream-provenance.json",
                serde_json::to_string(&json!({"commit": "b".repeat(40)})).unwrap(),
            );
            self.put(
                "deploy/hostinger/supabase/UPSTREAM_LICENSE",
                "Fictional licence test fixture",
            );
            self.put(
                "deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc",
                "{}",
            );
            for name in database_files() {
                self.put(&name, fs::read(repo_root().join(&name)).unwrap());
            }
            self.put(
                "deploy/hostinger/supabase/upstream/volumes/api/envoy/docker-entrypoint.sh",
                "#!/bin/sh\nexec envoy\n",
            );
            self.put("deploy/hostinger/reset-live.py", "print('fixture reset')\n");
            for name in new_runtime_files() {
                self.put(name, "# fictional selected runtime fixture\n");
            }
            for name in deployment_monitor_files() {
                self.put(name, "# fictional deployment monitor fixture\n");
            }
            self.put(
                "deploy/hostinger/selfhost/compose.native.yml",
                fs::read(repo_root().join("deploy/hostinger/selfhost/compose.native.yml")).unwrap(),
            );
            self.put(
                "package.json",
                r#"{"name":"luminovia-fixture","private":true}"#,
            );
            self.put(
                "package-lock.json",
                serde_json::to_string(&json!({
                    "name": "luminovia-fixture",
                    "lockfileVersion": 3,
                    "packages": {
                        "node_modules/web-push": {
                            "version": "4.0.0"
                        }
                    }
                }))
                .unwrap(),
            );
            self.put(
                "src/lib/canonical-png.ts",
                "export const canonicalPng = () => new Uint8Array();\n",
            );
            self.put("scripts/mail-relay.py", "# fictional mail relay fixture\n");
            self.put(
                "scripts/notification-mail-worker.py",
                "# fictional notification mail worker fixture\n",
            );
            self.put(
                "scripts/notification-push-worker.mjs",
                "export default {};\n",
            );
            self.put(
                "deploy/hostinger/notification-push/licenses/http_ece-LICENSE.txt",
                HTTP_ECE_LICENSE_FIXTURE,
            );
            for name in [
                "deploy/hostinger/notification-mail/luminovia-notification-mail.service",
                "deploy/hostinger/notification-mail/luminovia-notification-mail.timer",
                "deploy/hostinger/notification-mail/worker.env.example",
                "deploy/hostinger/notification-push/luminovia-notification-push.service",
                "deploy/hostinger/notification-push/luminovia-notification-push.timer",
                "deploy/hostinger/notification-push/worker.env.example",
            ] {
                self.put(name, "# fictional worker unit fixture\n");
            }
            for kind in ["service", "timer"] {
                self.put(
                    &format!("deploy/hostinger/backups/luminovia-complete-backup.{kind}"),
                    "# fictional backup unit\n",
                );
            }
            for name in [
                "maintenance/promote.mjs",
                "maintenance/selfhost-candidate-check.mjs",
                "maintenance/daily-updates.test.mjs",
                "maintenance/test_deployment_monitor.py",
                "maintenance/smtp.json",
                "backups/create_recovery_key.py",
                "backups/make_fixture.py",
                "backups/test_complete_backup.py",
                "backups/keys/recovery.pem",
            ] {
                self.put(
                    &format!("deploy/hostinger/{name}"),
                    "sb_secret_FictionalExcludedSourceNeverPackaged123456789",
                );
            }
            self.put(".env.local", "JWT_SECRET=FictionalLocalSecretNeverPackaged");
            self.put(
                ".local/hostinger/ACCOUNTS.txt",
                "Fictional local credentials never packaged",
            );
        }

        fn default_hooks(&self) -> TestHooks {
            TestHooks {
                worker_artifacts: Some(Arc::new(|src_root, _tracked| {
                    let mail_src = fs::read(src_root.join("scripts/notification-mail-worker.py"))
                        .map_err(|e| e.to_string())?;
                    let relay_src = fs::read(src_root.join("scripts/mail-relay.py"))
                        .map_err(|e| e.to_string())?;
                    let push_src = fs::read(src_root.join("scripts/notification-push-worker.mjs"))
                        .map_err(|e| e.to_string())?;
                    let http_ece_license =
                        fs::read(src_root.join(
                            "deploy/hostinger/notification-push/licenses/http_ece-LICENSE.txt",
                        ))
                        .map_err(|e| e.to_string())?;
                    let bundle_code = b"export const publicAddress = () => {}; export const readWorkerResponse = () => {}; export const nativeWebhookRpc = () => {};\n".to_vec();
                    let prov = json!({
                        "schemaVersion": 1,
                        "format": "luminovia-standalone-push-worker-v1",
                        "sources": [
                            {"path": "scripts/notification-push-worker.mjs", "sha256": sha256_hex(&push_src)},
                            {"path": "scripts/notification-mail-worker.py", "sha256": sha256_hex(&mail_src)},
                            {"path": "scripts/mail-relay.py", "sha256": sha256_hex(&relay_src)},
                        ],
                        "proxySupport": false,
                        "bundleSha256": sha256_hex(&bundle_code),
                    });
                    let mut prov_bytes = serde_json::to_vec_pretty(&prov).unwrap();
                    prov_bytes.push(b'\n');
                    Ok(BTreeMap::from([
                        (
                            "deploy/hostinger/notification-push/worker.mjs".to_owned(),
                            bundle_code,
                        ),
                        (
                            "deploy/hostinger/notification-push/provenance.json".to_owned(),
                            prov_bytes,
                        ),
                        (
                            "deploy/hostinger/notification-push/licenses/http_ece-LICENSE.txt"
                                .to_owned(),
                            http_ece_license,
                        ),
                    ]))
                })),
                capture_plan: Some(Arc::new(|| Ok(b"{\"capture\":\"fixture\"}\n".to_vec()))),
                reset_plan: Some(Arc::new(|| Ok(b"{\"reset\":\"fixture\"}\n".to_vec()))),
                ..TestHooks::default()
            }
        }

        fn options(&self) -> ReleaseOptions {
            ReleaseOptions {
                source_root: self.root.clone(),
                output_directory: self.root.join("out"),
                commit: Some(TEST_COMMIT.to_owned()),
                installed_baseline: None,
                public_config: PublicConfig {
                    api_url: Some(API_URL.to_owned()),
                    publishable_key: Some(TEST_PUBLIC_KEY.to_owned()),
                },
                forbidden_values: Vec::new(),
                verify_git: false,
                hooks: Some(self.default_hooks()),
            }
        }

        fn release(&self) -> Result<ReleaseResult, String> {
            create_release(self.options())
        }
    }

    fn generated_proof(root: &Path, target_image: &str) -> Value {
        let path = "supabase/migrations/20261115111133_fixture.sql";
        let inv = json!([{
            "path": path,
            "sha256": sha256_hex(&fs::read(root.join(path)).unwrap())
        }]);
        json!({
            "schemaVersion": 1,
            "sourceImage": test_postgres(),
            "targetImage": target_image,
            "postgresMajor": 17,
            "sourceCommit": "b".repeat(40),
            "migrationInventory": inv,
            "migrationInventorySha256": sha256_hex(serde_json::to_string(&inv).unwrap().as_bytes()),
            "validation": {
                "kind": "isolated-selfhost-upgrade-fixture",
                "passed": true,
                "migrationSourcesExact": true,
                "existingCredentialsAndFileExact": true,
                "roleAndMembershipExact": true,
            },
            "requiresLiveDataPreflight": true,
        })
    }

    fn with_generated_proof() -> (Fixture, Value) {
        let f = Fixture::new();
        let target = test_image("supabase/postgres:17.13.0.000");
        let proof = generated_proof(&f.root, &target);
        let updated_compose = fs::read_to_string(f.root.join(COMPOSE_FILE))
            .unwrap()
            .replace(&test_postgres(), &target);
        f.put(COMPOSE_FILE, updated_compose);
        f.put(PG_PROOF, serde_json::to_string(&proof).unwrap());
        (f, proof)
    }

    #[test]
    fn utf16_path_bounds_match_javascript_length_limits() {
        for suffix in ["ä", "甲", "😀"] {
            let pad = "甲".repeat(release_paths::MAX_PATH - 5 - suffix.encode_utf16().count());
            let exact = format!("site/{pad}{suffix}");
            assert_eq!(exact.encode_utf16().count(), 250);
            assert!(safe_path(&exact).is_ok());
            let over = format!("{exact}x");
            assert_eq!(over.encode_utf16().count(), 251);
            assert_eq!(safe_path(&over).unwrap_err(), "Unsafe release path.");
        }
        assert_eq!(
            safe_path("scripts/other.py").unwrap_err(),
            "Release path is outside the application allowlist."
        );
    }

    #[test]
    fn native_packages_retire_python_monitor_while_keeping_unit_paths() {
        let f = Fixture::new();
        let dir = "deploy/hostinger/maintenance/";
        let unit = format!("{dir}luminovia-deployment-monitor-native.service");
        let monitor = format!("{dir}deployment_monitor.py");
        let service = format!("{dir}luminovia-deployment-monitor.service");
        let timer = format!("{dir}luminovia-deployment-monitor.timer");
        let launcher = format!("{dir}native-monitor-launcher.py");
        let upstream = "deploy/hostinger/supabase/upstream/volumes/api/envoy/";
        f.put(&format!("{upstream}untracked.yaml"), "unexpected");
        f.put(&format!("{upstream}cds.yaml"), "legacy functions cluster");
        f.put(
            &format!("{upstream}lds.template.yaml"),
            "legacy functions listener",
        );
        let reset = [
            "deploy/hostinger/reset-live.py",
            "deploy/hostinger/luminovia-web-reset.socket",
            "deploy/hostinger/luminovia-web-reset@.service",
        ];
        for file in reset {
            f.put(file, "legacy reset");
        }

        let mut files = BTreeMap::new();
        assert!(collect_runtime_files(&f.root, &mut files, false, false, false).unwrap());
        assert!(files.contains_key(&format!("{upstream}cds.yaml")));
        assert!(!files.contains_key(&format!("{upstream}untracked.yaml")));

        let mut transitional = BTreeMap::new();
        assert!(collect_runtime_files(&f.root, &mut transitional, false, true, false).unwrap());
        for file in reset {
            assert!(files.contains_key(file));
            assert!(!transitional.contains_key(file));
        }
        assert_eq!(files.get(&monitor), Some(&f.root.join(&monitor)));
        assert_eq!(files.get(&service), Some(&f.root.join(&service)));
        assert_eq!(files.get(&timer), Some(&f.root.join(&timer)));
        assert_eq!(transitional.get(&monitor), Some(&f.root.join(&monitor)));
        assert_eq!(transitional.get(&service), Some(&f.root.join(&service)));

        assert!(collect_runtime_files(&f.root, &mut BTreeMap::new(), true, true, true).is_err());

        f.put(&unit, fs::read(repo_root().join(&unit)).unwrap());
        for file in [
            monitor.as_str(),
            service.as_str(),
            "scripts/mail-relay.py",
            "scripts/notification-mail-worker.py",
            "scripts/notification-push-worker.mjs",
            "deploy/hostinger/maintenance/atomic_recovery.py",
            "deploy/hostinger/backups/complete_backup.py",
            "deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc",
        ] {
            fs::remove_file(f.root.join(file)).unwrap();
        }
        fs::remove_dir_all(f.root.join("supabase/functions")).unwrap();
        fs::remove_dir_all(f.root.join("deploy/hostinger/selfhost/runtime")).unwrap();
        let mut native = BTreeMap::new();
        assert!(!collect_runtime_files(&f.root, &mut native, true, true, true).unwrap());
        for file in reset {
            assert!(!native.contains_key(file));
        }
        assert!(native.contains_key(&format!("{upstream}docker-entrypoint.sh")));
        assert!(native.contains_key(&format!("{upstream}envoy.yaml")));
        assert!(!native.contains_key(&format!("{upstream}cds.yaml")));
        assert!(!native.contains_key(&format!("{upstream}lds.template.yaml")));
        assert!(!native.contains_key(&monitor));
        assert!(!native.contains_key("deploy/hostinger/updates/updater.py"));
        assert!(!native.contains_key("deploy/hostinger/maintenance/atomic_recovery.py"));
        assert!(!native.contains_key("deploy/hostinger/backups/complete_backup.py"));
        assert_eq!(native.get(&service), Some(&f.root.join(&unit)));
        assert_eq!(native.get(&timer), Some(&f.root.join(&timer)));
        assert!(!native.values().any(|p| p == &f.root.join(&launcher)));
        assert!(
            fs::read_to_string(native.get(&service).unwrap())
                .unwrap()
                .contains("rust/luminovia-maintenance --deployment-monitor")
        );
        assert!(!native.contains_key("scripts/mail-relay.py"));
        assert!(
            !native.contains_key("deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc")
        );

        f.put(&launcher, "old launcher from a previous checkout");
        f.put(&monitor, "legacy monitor from a previous checkout");
        let mut rebuilt = BTreeMap::new();
        collect_runtime_files(&f.root, &mut rebuilt, true, true, true).unwrap();
        assert_eq!(rebuilt, native);
    }

    #[test]
    fn database_bootstrap_inventory_matches_checked_in_mounts() {
        let compose = fs::read_to_string(repo_root().join(COMPOSE_FILE)).unwrap();
        let mut mounted: Vec<String> = compose
            .lines()
            .filter_map(|line| {
                let marker = "../supabase/upstream/volumes/db/";
                let idx = line.find(marker)?;
                let rest = &line[idx + marker.len()..];
                let file = rest.split(':').next()?;
                rest.contains(":/docker-entrypoint-initdb.d/")
                    .then(|| format!("{DATABASE_ROOT}{file}"))
            })
            .collect();
        mounted.sort();
        assert!(
            mounted == database_files() || mounted == native_database_files(),
            "unexpected database mounts in {COMPOSE_FILE}: {mounted:?}"
        );

        let root = fs::canonicalize(repo_root()).unwrap();
        for native_compose in [false, true] {
            let mut files = BTreeMap::new();
            collect_bootstrap_files(&root, &mut files, native_compose).unwrap();
            let expected = if native_compose {
                native_database_files()
            } else {
                database_files()
            };
            let keys: Vec<String> = files.keys().cloned().collect();
            assert_eq!(keys, expected);
            for name in expected {
                assert_eq!(files.get(&name), Some(&root.join(&name)));
            }
        }
    }

    #[test]
    fn database_bootstrap_binds_archive_to_exact_reviewed_bytes() {
        let f = Fixture::new();
        let roles = format!("{DATABASE_ROOT}roles.sql");
        let original = fs::read(repo_root().join(&roles)).unwrap();
        let mut replacement = original.clone();
        replacement[0] ^= 1;
        for native in [true, false] {
            let mut collected = BTreeMap::new();
            let snapshot = collect_bootstrap_files(&f.root, &mut collected, native).unwrap();
            f.put(&roles, &replacement);
            assert_eq!(snapshot.get(&roles), Some(&original));
            let mut pending = BTreeMap::new();
            let err = collect_bootstrap_files(&f.root, &mut pending, native).unwrap_err();
            assert!(err.contains("Unreviewed database bootstrap inventory"));
            assert!(pending.is_empty());
            f.put(&roles, &original);
        }
    }

    #[test]
    fn database_bootstrap_rejects_missing_mounts_extra_sources_and_nonempty_seeds() {
        let f = Fixture::new();
        let seed = format!("{DATABASE_ROOT}init/data.sql");
        let roles = format!("{DATABASE_ROOT}roles.sql");
        let unexpected = format!("{DATABASE_ROOT}init/extra.sql");
        for native_compose in [false, true] {
            let collect = || {
                let mut files = BTreeMap::new();
                collect_bootstrap_files(&f.root, &mut files, native_compose).map(|_| files)
            };
            f.put(&seed, b"");
            assert!(!collect().unwrap().contains_key(&seed));
            f.put(&seed, "-- unreviewed development data");
            assert!(
                collect()
                    .unwrap_err()
                    .contains("Unreviewed database bootstrap inventory")
            );
            fs::remove_file(f.root.join(&seed)).unwrap();
            f.put(&unexpected, "-- unreviewed initializer");
            assert!(
                collect()
                    .unwrap_err()
                    .contains("Unreviewed database bootstrap inventory")
            );
            fs::remove_file(f.root.join(&unexpected)).unwrap();
            for name in native_database_files() {
                fs::remove_file(f.root.join(&name)).unwrap();
                assert!(
                    collect()
                        .unwrap_err()
                        .contains("Unreviewed database bootstrap inventory")
                );
                f.put(&name, fs::read(repo_root().join(&name)).unwrap());
            }
            assert!(collect().unwrap().contains_key(&roles));
            let mut collision = BTreeMap::from([(roles.clone(), PathBuf::from("existing"))]);
            assert!(
                collect_bootstrap_files(&f.root, &mut collision, native_compose)
                    .unwrap_err()
                    .contains("Unreviewed database bootstrap inventory")
            );
            assert_eq!(collision.get(&roles), Some(&PathBuf::from("existing")));
        }

        let native_set: BTreeSet<String> = native_database_files().into_iter().collect();
        let compat: Vec<String> = database_files()
            .into_iter()
            .filter(|n| !native_set.contains(n))
            .collect();
        for name in &compat {
            fs::remove_file(f.root.join(name)).unwrap();
            assert!(
                collect_bootstrap_files(&f.root, &mut BTreeMap::new(), false)
                    .unwrap_err()
                    .contains("Unreviewed database bootstrap inventory")
            );
            let mut native = BTreeMap::new();
            collect_bootstrap_files(&f.root, &mut native, true).unwrap();
            assert_eq!(
                native.keys().cloned().collect::<Vec<_>>(),
                native_database_files()
            );
            f.put(name, fs::read(repo_root().join(name)).unwrap());
        }
        for name in &compat {
            fs::remove_file(f.root.join(name)).unwrap();
        }
        let mut native = BTreeMap::new();
        collect_bootstrap_files(&f.root, &mut native, true).unwrap();
        assert_eq!(
            native.keys().cloned().collect::<Vec<_>>(),
            native_database_files()
        );
    }

    #[test]
    fn real_archive_and_manifest_contain_only_runtime_files_with_exact_hashes() {
        let f = Fixture::new();
        let upstream = "deploy/hostinger/supabase/upstream/";
        for name in ["dev/data.sql", "dev/docker-compose.dev.yml", "reset.sh"] {
            f.put(&format!("{upstream}{name}"), "development only");
        }
        f.put(&format!("{DATABASE_ROOT}init/data.sql"), b"");
        let result = f.release().unwrap();
        assert_eq!(result.manifest.repository, REPOSITORY);
        assert_eq!(result.manifest.branch, "main");
        assert_eq!(result.manifest.commit, TEST_COMMIT);
        assert_eq!(result.manifest.public_build.api_url, API_URL);
        assert_eq!(
            result.manifest.public_build.publishable_key_sha256,
            sha256_hex(TEST_PUBLIC_KEY.as_bytes())
        );
        assert_eq!(
            result.manifest.archive_sha256,
            sha256_hex(&fs::read(&result.archive_path).unwrap())
        );
        assert_eq!(result.manifest.runtime["postgresMajor"], 17);
        assert_eq!(
            result.manifest.runtime["images"].as_array().unwrap().len(),
            10
        );
        assert_eq!(result.manifest.runtime["reviewed"], true);

        let extracted = read_tar_gz(&result.archive_path);
        let names: Vec<String> = extracted.keys().cloned().collect();
        let manifest_paths: Vec<String> = result
            .manifest
            .files
            .iter()
            .map(|file| file.path.clone())
            .collect();
        assert_eq!(names, manifest_paths);
        assert!(!names.iter().any(|n| {
            n.contains("handler_test")
                || (n.contains(".env")
                    && n != "deploy/hostinger/notification-mail/worker.env.example"
                    && n != "deploy/hostinger/notification-push/worker.env.example")
                || n.contains("ACCOUNTS")
        }));
        assert_eq!(
            names
                .iter()
                .filter(|n| n.starts_with(DATABASE_ROOT))
                .cloned()
                .collect::<Vec<_>>(),
            database_files()
        );
        assert!(!names.iter().any(|n| {
            n.starts_with(&format!("{upstream}dev/")) || n == &format!("{upstream}reset.sh")
        }));
        assert!(names.contains(&"deploy/hostinger/mail-templates/invite.html".to_owned()));
        assert!(
            names.contains(
                &"deploy/hostinger/mail-templates/authenticator-enrolled.html".to_owned()
            )
        );
        assert!(
            names.contains(
                &"deploy/hostinger/mail-templates/authenticator-unenrolled.html".to_owned()
            )
        );
        for name in new_runtime_files() {
            assert!(names.iter().any(|n| n == name));
        }
        for name in deployment_monitor_files() {
            assert!(names.iter().any(|n| n == name));
        }
        assert!(
            !names
                .iter()
                .any(|n| n.ends_with("test_deployment_monitor.py") || n.ends_with("smtp.json"))
        );
        assert!(
            names
                .contains(&"deploy/hostinger/backups/luminovia-complete-backup.service".to_owned())
        );
        assert!(
            names.contains(&"deploy/hostinger/backups/luminovia-complete-backup.timer".to_owned())
        );
        for file in &result.manifest.files {
            let bytes = &extracted[&file.path];
            assert_eq!(bytes.len() as u64, file.size);
            assert_eq!(sha256_hex(bytes), file.sha256);
        }

        let mut opts2 = f.options();
        opts2.output_directory = f.root.join("second");
        let second = create_release(opts2).unwrap();
        assert_eq!(
            second.manifest.archive_sha256,
            result.manifest.archive_sha256
        );
        assert!(f.release().unwrap_err().contains("overwrite"));
    }

    #[test]
    fn competing_release_packagers_retain_successful_archive_and_manifest() {
        let f = Fixture::new();
        let entered = Arc::new(Barrier::new(2));
        let proceed = Arc::new(Barrier::new(2));

        let mut opts1 = f.options();
        let mut hooks1 = f.default_hooks();
        let entered_c = Arc::clone(&entered);
        let proceed_c = Arc::clone(&proceed);
        hooks1.after_stage_create = Some(Arc::new(move || {
            entered_c.wait();
            proceed_c.wait();
            Ok(())
        }));
        opts1.hooks = Some(hooks1);

        let opts2 = f.options();
        let h1 = std::thread::spawn(move || create_release(opts1));
        entered.wait();
        let r2 = create_release(opts2);
        proceed.wait();
        let r1 = h1.join().unwrap();

        let results = [r1, r2];
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(results.iter().filter(|r| r.is_err()).count(), 1);
        let winner = results.into_iter().find_map(Result::ok).unwrap();
        let manifest: ReleaseManifest =
            serde_json::from_slice(&fs::read(f.root.join("out/cms-release.json")).unwrap())
                .unwrap();
        let archive_hash = sha256_hex(&fs::read(f.root.join("out/cms-release.tar.gz")).unwrap());
        assert_eq!(manifest.archive_sha256, archive_hash);
        assert_eq!(winner.manifest.archive_sha256, archive_hash);
    }

    #[test]
    fn safe_existing_output_directories_retain_unrelated_files_and_permissions() {
        let f = Fixture::new();
        let output = f.root.join("out");
        fs::create_dir(&output).unwrap();
        #[cfg(unix)]
        fs::set_permissions(&output, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(output.join("unrelated.keep"), "Fictional unrelated output").unwrap();
        let _result = f.release().unwrap();
        #[cfg(unix)]
        {
            assert_eq!(fs::symlink_metadata(&output).unwrap().mode() & 0o777, 0o755);
            assert_eq!(
                fs::symlink_metadata(&_result.archive_path).unwrap().mode() & 0o777,
                0o600
            );
            assert_eq!(
                fs::symlink_metadata(&_result.manifest_path).unwrap().mode() & 0o777,
                0o600
            );
            assert_eq!(
                fs::symlink_metadata(&_result.archive_path).unwrap().nlink(),
                1
            );
            assert_eq!(
                fs::symlink_metadata(&_result.manifest_path)
                    .unwrap()
                    .nlink(),
                1
            );
        }
        assert_eq!(
            fs::read_to_string(output.join("unrelated.keep")).unwrap(),
            "Fictional unrelated output"
        );
        let mut names: Vec<String> = fs::read_dir(&output)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec!["cms-release.json", "cms-release.tar.gz", "unrelated.keep"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn shared_write_output_modes_and_symlinks_are_rejected() {
        for mode in [0o770, 0o777] {
            let f = Fixture::new();
            let output = f.root.join("out");
            fs::create_dir(&output).unwrap();
            fs::set_permissions(&output, fs::Permissions::from_mode(mode)).unwrap();
            fs::write(output.join("unrelated.keep"), "Fictional existing output").unwrap();
            assert!(
                f.release()
                    .unwrap_err()
                    .contains("without shared write access")
            );
            assert_eq!(fs::symlink_metadata(&output).unwrap().mode() & 0o777, mode);
        }

        for dangling in [false, true] {
            let f = Fixture::new();
            let target = f.root.join("outside-output");
            if !dangling {
                fs::DirBuilder::new().mode(0o700).create(&target).unwrap();
            }
            std::os::unix::fs::symlink(&target, f.root.join("out")).unwrap();
            assert!(f.release().is_err());
            assert!(
                fs::symlink_metadata(f.root.join("out"))
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
            if dangling {
                assert!(!target.exists());
            } else {
                assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
            }
        }

        for name in ["cms-release.tar.gz", "cms-release.json"] {
            let f = Fixture::new();
            let output = f.root.join("out");
            fs::DirBuilder::new().mode(0o700).create(&output).unwrap();
            let outside = f.root.join("outside-artifact");
            fs::write(&outside, "Fictional outside artifact").unwrap();
            std::os::unix::fs::symlink(&outside, output.join(name)).unwrap();
            assert!(f.release().unwrap_err().contains("overwrite"));
            assert!(
                fs::symlink_metadata(output.join(name))
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
            assert_eq!(
                fs::read_to_string(&outside).unwrap(),
                "Fictional outside artifact"
            );
        }
    }

    #[test]
    fn digest_and_manifest_failures_clean_private_staging() {
        for failure in ["archive digest", "staged manifest write"] {
            let f = Fixture::new();
            let mut opts = f.options();
            let mut hooks = f.default_hooks();
            let failed = Arc::new(Mutex::new(false));
            let failed_c = Arc::clone(&failed);
            let fault = Arc::new(move || {
                *failed_c.lock().unwrap() = true;
                Err("Fictional package I/O failure".to_owned())
            });
            if failure == "archive digest" {
                hooks.before_archive_digest = Some(fault);
            } else {
                hooks.before_staged_manifest_write = Some(fault);
            }
            opts.hooks = Some(hooks);
            assert_eq!(
                create_release(opts).unwrap_err(),
                "Fictional package I/O failure"
            );
            assert!(*failed.lock().unwrap());
            assert_eq!(fs::read_dir(f.root.join("out")).unwrap().count(), 0);
        }
    }

    #[cfg(unix)]
    #[test]
    fn output_directory_replacement_cannot_redirect_staged_writes_or_cleanup() {
        let f = Fixture::new();
        let output = f.root.join("out");
        let moved = f.root.join("original-output");
        let sentinel = b"Fictional replacement directory must remain unchanged";
        let replaced = Arc::new(Mutex::new(false));
        let replaced_c = Arc::clone(&replaced);
        let output_c = output.clone();
        let moved_c = moved.clone();

        let mut opts = f.options();
        let mut hooks = f.default_hooks();
        hooks.after_output_stat = Some(Arc::new(move || {
            *replaced_c.lock().unwrap() = true;
            fs::rename(&output_c, &moved_c).unwrap();
            fs::DirBuilder::new().mode(0o700).create(&output_c).unwrap();
            fs::write(output_c.join("foreign.keep"), sentinel).unwrap();
            Ok(())
        }));
        hooks.before_archive_digest = Some(Arc::new(|| {
            Err("Fictional archive read failure after replacement".to_owned())
        }));
        opts.hooks = Some(hooks);

        assert_eq!(
            create_release(opts).unwrap_err(),
            "Fictional archive read failure after replacement"
        );
        assert!(*replaced.lock().unwrap());
        assert_eq!(fs::read_dir(&moved).unwrap().count(), 0);
        let entries: Vec<String> = fs::read_dir(&output)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(entries, vec!["foreign.keep"]);
        assert_eq!(fs::read(output.join("foreign.keep")).unwrap(), sentinel);
    }

    #[test]
    fn late_collisions_and_sync_failure_never_rollback_foreign_bytes() {
        let foreign = b"Fictional competing writer artifact";
        for collision in ["archive", "manifest", "replacement before I/O failure"] {
            let f = Fixture::new();
            let output = f.root.join("out");
            let archive = output.join("cms-release.tar.gz");
            let manifest = output.join("cms-release.json");
            let mut opts = f.options();
            let mut hooks = f.default_hooks();
            let pubs = Arc::new(AtomicUsize::new(0));
            if collision == "archive" {
                let archive_c = archive.clone();
                let pubs_c = Arc::clone(&pubs);
                hooks.before_link_archive = Some(Arc::new(move || {
                    pubs_c.fetch_add(1, Ordering::SeqCst);
                    fs::write(&archive_c, foreign).unwrap();
                    Ok(())
                }));
            } else {
                let pubs_c = Arc::clone(&pubs);
                hooks.before_link_archive = Some(Arc::new(move || {
                    pubs_c.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }));
                let pubs_c2 = Arc::clone(&pubs);
                let archive_c = archive.clone();
                let manifest_c = manifest.clone();
                hooks.before_link_manifest = Some(Arc::new(move || {
                    pubs_c2.fetch_add(1, Ordering::SeqCst);
                    if collision == "manifest" {
                        fs::write(&manifest_c, foreign).unwrap();
                        Ok(())
                    } else {
                        fs::remove_file(&archive_c).unwrap();
                        fs::write(&archive_c, foreign).unwrap();
                        Err("Fictional publication I/O failure".to_owned())
                    }
                }));
            }
            opts.hooks = Some(hooks);
            assert!(
                create_release(opts)
                    .unwrap_err()
                    .contains("Inspect the output before retrying")
            );
            assert_eq!(
                pubs.load(Ordering::SeqCst),
                if collision == "archive" { 1 } else { 2 }
            );
            let check_path = if collision == "manifest" {
                &manifest
            } else {
                &archive
            };
            assert_eq!(fs::read(check_path).unwrap(), foreign);
            assert!(!fs::read_dir(&output).unwrap().any(|e| {
                e.unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".luminovia-release-")
            }));
            if collision == "manifest" {
                assert!(!read_tar_gz(&archive).is_empty());
                assert!(f.release().unwrap_err().contains("overwrite"));
                assert_eq!(fs::read(&manifest).unwrap(), foreign);
            } else {
                assert!(!manifest.exists());
            }
        }

        // Late output sync failure preserves pair without reporting success
        let f = Fixture::new();
        let mut opts = f.options();
        let mut hooks = f.default_hooks();
        hooks.after_output_sync =
            Some(Arc::new(|| Err("Fictional output sync failure".to_owned())));
        opts.hooks = Some(hooks);
        assert!(
            create_release(opts)
                .unwrap_err()
                .contains("Inspect the output before retrying")
        );
        let output = f.root.join("out");
        let manifest: ReleaseManifest =
            serde_json::from_slice(&fs::read(output.join("cms-release.json")).unwrap()).unwrap();
        assert_eq!(
            manifest.archive_sha256,
            sha256_hex(&fs::read(output.join("cms-release.tar.gz")).unwrap())
        );
        assert!(f.release().unwrap_err().contains("overwrite"));
    }

    #[test]
    fn real_release_archive_preserves_pdf_runtime_font_and_licenses() {
        let f = Fixture::new();
        let names = [
            "index.ts",
            "handler.ts",
            "pdf.ts",
            "deno.lock",
            "vendor/pdf-runtime.js",
            "vendor/pdf-runtime.d.ts",
            "assets/DejaVuSans.ttf",
            "assets/LICENSE-DejaVu.txt",
            "vendor/licenses/fontkit-LICENSE.txt",
            "vendor/licenses/pako-LICENSE.txt",
            "vendor/licenses/pdf-lib-LICENSE.txt",
            "vendor/licenses/pdf-lib-standard-fonts-LICENSE.txt",
            "vendor/licenses/pdf-lib-upng-LICENSE.txt",
            "vendor/licenses/tslib-LICENSE.txt",
        ];
        let mut expected = BTreeMap::new();
        for name in names {
            let target = format!("supabase/functions/course-documents/{name}");
            let bytes = match name {
                "assets/DejaVuSans.ttf" => {
                    fs::read(repo_root().join("backend/src/assets/DejaVuSans.ttf")).unwrap()
                }
                "assets/LICENSE-DejaVu.txt" => {
                    fs::read(repo_root().join("backend/src/assets/LICENSE-DejaVu.txt")).unwrap()
                }
                _ => format!("// fictional course-documents fixture: {name}\n").into_bytes(),
            };
            f.put(&target, &bytes);
            expected.insert(target, bytes);
        }
        let result = f.release().unwrap();
        let extracted = read_tar_gz(&result.archive_path);
        for (name, bytes) in expected {
            assert!(
                result
                    .manifest
                    .files
                    .iter()
                    .any(|file| file.path == name && file.sha256 == sha256_hex(&bytes))
            );
            assert_eq!(extracted[&name], bytes);
        }
    }

    #[test]
    fn wrong_backend_or_secret_key_cannot_produce_release() {
        let f = Fixture::new();
        let mut bad_url = f.options();
        bad_url.public_config.api_url = Some("https://other.example.invalid".to_owned());
        assert!(create_release(bad_url).unwrap_err().contains("public API"));

        let mut bad_key = f.options();
        bad_key.public_config.publishable_key =
            Some("sb_secret_FictionalSecretValue123456789".to_owned());
        assert!(create_release(bad_key).unwrap_err().contains("public API"));

        f.put(
            "dist/assets/app.js",
            "const url='https://wrong.example.invalid';",
        );
        assert!(f.release().unwrap_err().contains("public configuration"));
        assert!(!f.root.join("out/cms-release.tar.gz").exists());
        assert!(!f.root.join("out/cms-release.json").exists());
    }

    #[test]
    fn public_output_and_functions_reject_env_files_and_path_tricks() {
        for (dir, name) in [("dist", ".env"), ("supabase/functions", ".env.production")] {
            let f = Fixture::new();
            f.put(&format!("{dir}/{name}"), "fictional unsafe file");
            assert!(f.release().unwrap_err().contains("Unsafe release path"));
        }
        assert!(
            safe_path("supabase/functions/bad\\path.ts")
                .unwrap_err()
                .contains("Unsafe release path")
        );
        #[cfg(unix)]
        {
            let f = Fixture::new();
            f.put("supabase/functions/bad\\path.ts", "fictional unsafe file");
            assert!(f.release().unwrap_err().contains("Unsafe release path"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn source_links_cannot_escape_checkout() {
        let f = Fixture::new();
        let outside = f.root.join("outside.txt");
        fs::write(&outside, "fictional outside payload").unwrap();
        std::os::unix::fs::symlink(&outside, f.root.join("dist/assets/escape.txt")).unwrap();
        assert!(f.release().unwrap_err().contains("symbolic link"));
    }

    #[test]
    fn credentials_and_excluded_values_never_enter_artifacts() {
        let jwt = format!(
            "{}.{}.{}",
            URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256"}"#),
            URL_SAFE_NO_PAD.encode(r#"{"role":"service_role","exp":1}"#),
            "a".repeat(40)
        );
        for payload in [
            "sb_secret_FictionalSecretValue123456789".to_owned(),
            "-----BEGIN PRIVATE KEY-----".to_owned(),
            jwt,
            r#"POSTGRES_PASSWORD="FictionalDatabasePassword123456""#.to_owned(),
            "POSTGRES_PASSWORD=FictionalUnquotedDatabasePassword123".to_owned(),
            "JWT_SECRET:\n  \"FictionalYamlSecretValue123456789\"".to_owned(),
            "-----BEGIN RSA PRIVATE KEY-----\nFictionalPrivateKeyBlock\n-----END RSA PRIVATE KEY-----".to_owned(),
        ] {
            let f = Fixture::new();
            f.put("dist/assets/leak.js", payload);
            let err = f.release().unwrap_err();
            assert!(
                err.contains("credential") || err.contains("secret-key") || err.contains("service-role"),
                "unexpected error: {err}"
            );
            assert!(!f.root.join("out/cms-release.tar.gz").exists());
            assert!(!f.root.join("out/cms-release.json").exists());
        }

        let f = Fixture::new();
        f.put(
            "dist/assets/leak.js",
            "unrecognizable-but-explicitly-excluded-value",
        );
        let mut opts = f.options();
        opts.forbidden_values = vec!["unrecognizable-but-explicitly-excluded-value".to_owned()];
        assert!(
            create_release(opts)
                .unwrap_err()
                .contains("private credential")
        );

        // Public browser key remains allowed
        let ok_f = Fixture::new();
        ok_f.put(
            "dist/assets/public-config.js",
            format!("export const key = \"{TEST_PUBLIC_KEY}\";"),
        );
        assert!(ok_f.release().is_ok());

        // Fictional self-host router source passes scan
        let router_f = Fixture::new();
        router_f.put(
            "deploy/hostinger/selfhost/runtime/index.ts",
            "Deno.serve(() => new Response('fictional router fixture', { status: 200 }));\n",
        );
        assert!(router_f.release().is_ok());

        // Known short mailbox secret excluded from mapped worker artifacts
        let mail_f = Fixture::new();
        let password = "Fiction-1234";
        mail_f.put(
            "scripts/notification-mail-worker.py",
            format!("# exact known fixture value {password}\n"),
        );
        let mut mail_opts = mail_f.options();
        mail_opts.forbidden_values = vec![password.to_owned()];
        assert!(
            create_release(mail_opts)
                .unwrap_err()
                .contains("private credential")
        );
        assert!(!mail_f.root.join("out/cms-release.tar.gz").exists());
    }

    #[test]
    fn legacy_packaging_rejects_changed_database_initializer_mount() {
        let f = Fixture::new();
        let original = fs::read_to_string(f.root.join(COMPOSE_FILE)).unwrap();
        let altered = original.replace("/99-roles.sql:Z", "/98-roles.sql:Z");
        assert_ne!(altered, original);
        f.put(COMPOSE_FILE, altered);
        assert!(
            f.release()
                .unwrap_err()
                .contains("database initialization mounts")
        );
        assert!(!f.root.join("out/cms-release.tar.gz").exists());
        assert!(!f.root.join("out/cms-release.json").exists());
    }

    #[test]
    fn mutable_image_tags_major_upgrades_and_untested_provenance_block_packaging() {
        for (change, expected) in [
            ("mutable", "immutable"),
            ("major", "major upgrades"),
            ("unreviewed", "compatibility evidence"),
            ("digest-mismatch", "compatibility evidence"),
        ] {
            let f = Fixture::new();
            let path = f.root.join(COMPOSE_FILE);
            if change == "mutable" {
                let text = fs::read_to_string(&path)
                    .unwrap()
                    .replace(&test_postgres(), "supabase/postgres:latest");
                fs::write(&path, text).unwrap();
            } else if change == "major" {
                let text = fs::read_to_string(&path).unwrap().replace(
                    &test_postgres(),
                    &test_image("supabase/postgres:18.0.0.000"),
                );
                fs::write(&path, text).unwrap();
            } else {
                let prov_path = "deploy/hostinger/selfhost/postgres-upgrade-provenance.json";
                let mut prov: Value =
                    serde_json::from_slice(&fs::read(f.root.join(prov_path)).unwrap()).unwrap();
                if change == "unreviewed" {
                    prov["candidateRestorePassed"] = Value::Bool(false);
                } else {
                    prov["targetImage"] =
                        Value::String(test_image("supabase/postgres:17.11.0.019"));
                }
                f.put(prov_path, serde_json::to_string(&prov).unwrap());
            }
            assert!(f.release().unwrap_err().contains(expected));
        }
    }

    #[test]
    fn generated_same_major_proof_and_appended_migrations() {
        let (f, proof) = with_generated_proof();
        let historical = fs::read(
            f.root
                .join("deploy/hostinger/selfhost/postgres-upgrade-provenance.json"),
        )
        .unwrap();
        let result = f.release().unwrap();
        assert_eq!(result.manifest.runtime["requiresLiveDataPreflight"], true);
        assert_eq!(result.manifest.runtime["postgresCandidateProof"], PG_PROOF);
        assert_eq!(
            result.manifest.runtime["images"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["service"] == "db")
                .unwrap()["image"],
            proof["targetImage"]
        );
        let extracted = read_tar_gz(&result.archive_path);
        assert_eq!(
            serde_json::from_slice::<Value>(&extracted[PG_PROOF]).unwrap(),
            proof
        );
        assert_eq!(
            fs::read(
                f.root
                    .join("deploy/hostinger/selfhost/postgres-upgrade-provenance.json")
            )
            .unwrap(),
            historical
        );

        // Appending a newer migration preserves historical evidence
        let f2 = Fixture::new();
        let target = test_image("supabase/postgres:17.13.0.000");
        let proof2 = generated_proof(&f2.root, &target);
        let updated_compose = fs::read_to_string(f2.root.join(COMPOSE_FILE))
            .unwrap()
            .replace(&test_postgres(), &target);
        f2.put(COMPOSE_FILE, updated_compose);
        f2.put(PG_PROOF, serde_json::to_string(&proof2).unwrap());
        f2.put(
            "supabase/migrations/20261116111133_appended_fixture.sql",
            concat!(
                "beg",
                "in;\ncreate table public.appended_fixture(id uuid);\ncommit;\n"
            ),
        );
        let result2 = f2.release().unwrap();
        assert_eq!(result2.manifest.migrations.len(), 2);
        assert_eq!(result2.manifest.runtime["requiresLiveDataPreflight"], true);
        let extracted2 = read_tar_gz(&result2.archive_path);
        assert_eq!(
            serde_json::from_slice::<Value>(&extracted2[PG_PROOF]).unwrap(),
            proof2
        );
    }

    #[test]
    fn incomplete_mismatched_or_stale_proofs_are_rejected() {
        type ProofMutator = Box<dyn Fn(&mut Value)>;
        let mut mutators: Vec<ProofMutator> = vec![
            Box::new(|p| p["schemaVersion"] = json!(2)),
            Box::new(|p| p["postgresMajor"] = json!(18)),
            Box::new(|p| p["sourceCommit"] = json!("A".repeat(40))),
            Box::new(|p| p["sourceCommit"] = json!("b".repeat(39))),
            Box::new(|p| p["sourceImage"] = json!("supabase/postgres:17-latest")),
            Box::new(|p| p["sourceImage"] = json!(test_image("supabase/postgres:18.0.0.000"))),
            Box::new(|p| p["sourceImage"] = p["targetImage"].clone()),
            Box::new(|p| p["targetImage"] = json!(test_image("supabase/postgres:17.13.0.001"))),
            Box::new(|p| {
                let mut t = p["targetImage"].as_str().unwrap().to_owned();
                t.pop();
                t.push('b');
                p["targetImage"] = json!(t);
            }),
            Box::new(|p| p["requiresLiveDataPreflight"] = json!(false)),
            Box::new(|p| p["validation"]["kind"] = json!("fresh-install-only")),
            Box::new(|p| p["validation"]["passed"] = json!(false)),
            Box::new(|p| p["validation"]["migrationSourcesExact"] = json!(false)),
            Box::new(|p| p["validation"]["existingCredentialsAndFileExact"] = json!(false)),
            Box::new(|p| p["validation"]["roleAndMembershipExact"] = json!(false)),
            Box::new(|p| p["migrationInventorySha256"] = json!("e".repeat(64))),
            Box::new(|p| {
                p.as_object_mut().unwrap().remove("migrationInventory");
            }),
            Box::new(|p| {
                p["migrationInventory"] = json!([]);
                p["migrationInventorySha256"] = json!(sha256_hex(b"[]"));
            }),
            Box::new(|p| {
                p["migrationInventory"][0]["extra"] = json!("unbound metadata");
                let wire = serde_json::to_string(&p["migrationInventory"]).unwrap();
                p["migrationInventorySha256"] = json!(sha256_hex(wire.as_bytes()));
            }),
            Box::new(|p| {
                p["migrationInventory"][0]["path"] = json!("../private.sql");
                let wire = serde_json::to_string(&p["migrationInventory"]).unwrap();
                p["migrationInventorySha256"] = json!(sha256_hex(wire.as_bytes()));
            }),
        ];

        for alter in mutators.drain(..) {
            let (f, mut proof) = with_generated_proof();
            alter(&mut proof);
            f.put(PG_PROOF, serde_json::to_string(&proof).unwrap());
            assert!(f.release().unwrap_err().contains("compatibility evidence"));
            assert!(!f.root.join("out/cms-release.tar.gz").exists());
            assert!(!f.root.join("out/cms-release.json").exists());
        }

        // Stale migration content
        let (stale, _) = with_generated_proof();
        stale.put(
            "supabase/migrations/20261115111133_fixture.sql",
            concat!(
                "beg",
                "in;\ncreate table public.changed(id uuid);\ncommit;\n"
            ),
        );
        assert!(
            stale
                .release()
                .unwrap_err()
                .contains("compatibility evidence")
        );

        // Delete / backdate / reorder
        for kind in ["delete", "backdate", "reorder"] {
            let (f, mut proof) = with_generated_proof();
            if kind == "delete" {
                fs::remove_file(
                    f.root
                        .join("supabase/migrations/20261115111133_fixture.sql"),
                )
                .unwrap();
            } else if kind == "backdate" {
                f.put(
                    "supabase/migrations/20261114111133_backdated_fixture.sql",
                    concat!("beg", "in;\nselect 1;\ncommit;\n"),
                );
            } else {
                let sql = concat!("beg", "in;\nselect 1;\ncommit;\n");
                let path = "supabase/migrations/20261116111133_appended_fixture.sql";
                f.put(path, sql);
                let arr = proof["migrationInventory"].as_array_mut().unwrap();
                arr.insert(
                    0,
                    json!({"path": path, "sha256": sha256_hex(sql.as_bytes())}),
                );
                let wire = serde_json::to_string(arr).unwrap();
                proof["migrationInventorySha256"] = json!(sha256_hex(wire.as_bytes()));
                f.put(PG_PROOF, serde_json::to_string(&proof).unwrap());
            }
            let err = f.release().unwrap_err();
            assert!(
                err.contains("compatibility evidence")
                    || err.contains("Invalid migration inventory"),
                "{kind}: {err}"
            );
            assert!(!f.root.join("out/cms-release.tar.gz").exists());
        }

        // Invalid present proof cannot ride along with valid manual provenance
        let manual = Fixture::new();
        let mut bad_proof =
            generated_proof(&manual.root, &test_image("supabase/postgres:17.13.0.000"));
        bad_proof["migrationInventorySha256"] = json!("e".repeat(64));
        manual.put(PG_PROOF, serde_json::to_string(&bad_proof).unwrap());
        assert!(
            manual
                .release()
                .unwrap_err()
                .contains("compatibility evidence")
        );
    }

    #[test]
    fn cli_rejects_commit_mismatch_and_dirty_tracked_code() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let f = Fixture::new();
        assert!(
            Command::new("git")
                .args(["init", "--quiet"])
                .current_dir(&f.root)
                .status()
                .unwrap()
                .success()
        );
        let mut opts = f.options();
        opts.verify_git = true;
        assert!(create_release(opts).unwrap_err().contains("Command failed"));

        assert!(
            Command::new("git")
                .args(["add", "."])
                .current_dir(&f.root)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("git")
                .args([
                    "-c",
                    "user.name=Fixture",
                    "-c",
                    "user.email=fixture@example.invalid",
                    "-c",
                    "commit.gpgsign=false",
                    "commit",
                    "--quiet",
                    "-m",
                    "Fictional release fixture",
                ])
                .current_dir(&f.root)
                .status()
                .unwrap()
                .success()
        );

        let mut opts2 = f.options();
        opts2.verify_git = true;
        assert!(
            create_release(opts2)
                .unwrap_err()
                .contains("does not match")
        );

        let sha = String::from_utf8(
            Command::new("git")
                .args(["rev-parse", "HEAD"])
                .current_dir(&f.root)
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_owned();

        f.put(
            "supabase/functions/files/index.ts",
            "changed tracked source",
        );
        let mut dirty_opts = f.options();
        dirty_opts.verify_git = true;
        dirty_opts.commit = Some(sha.clone());
        assert!(
            create_release(dirty_opts)
                .unwrap_err()
                .contains("uncommitted tracked")
        );

        assert!(
            Command::new("git")
                .args(["checkout", "--", "supabase/functions/files/index.ts"])
                .current_dir(&f.root)
                .status()
                .unwrap()
                .success()
        );

        f.put(
            "supabase/functions/files/untracked.ts",
            "untracked runtime payload",
        );
        let mut untracked_opts = f.options();
        untracked_opts.verify_git = true;
        untracked_opts.commit = Some(sha);
        assert!(
            create_release(untracked_opts)
                .unwrap_err()
                .contains("not tracked by the release")
        );
    }

    #[cfg(unix)]
    #[test]
    fn worker_input_replacement_and_in_place_edit_after_open_cannot_leak_outside_bytes() {
        let f = Fixture::new();
        let outside = f.root.join("outside-license.txt");
        let outside_text = b"Fictional outside content must never enter a release";
        fs::write(&outside, outside_text).unwrap();

        for mutation in ["replacement", "in-place edit"] {
            let license = f.root.join("node_modules/web-push/LICENSE");
            fs::create_dir_all(license.parent().unwrap()).unwrap();
            let original = b"Original Web Push License";
            fs::write(&license, original).unwrap();

            let license_c = license.clone();
            let outside_c = outside.clone();
            let raced = Arc::new(Mutex::new(false));
            let raced_c = Arc::clone(&raced);

            let res = read_worker_input(
                &license,
                Some(&move |p| {
                    if p == license_c {
                        let mut flag = raced_c.lock().unwrap();
                        if !*flag {
                            *flag = true;
                            if mutation == "replacement" {
                                fs::remove_file(&license_c).unwrap();
                                std::os::unix::fs::symlink(&outside_c, &license_c).unwrap();
                            } else {
                                fs::write(&license_c, outside_text).unwrap();
                            }
                        }
                    }
                    Ok(())
                }),
            );
            assert!(*raced.lock().unwrap());
            match res {
                Ok(bytes) => {
                    assert_eq!(bytes, original);
                    assert!(!bytes.windows(outside_text.len()).any(|w| w == outside_text));
                }
                Err(msg) => {
                    assert!(msg.contains("Worker input changed while reading"), "{msg}");
                }
            }
            let _ = fs::remove_file(&license);
        }
    }

    #[test]
    fn worker_lock_mismatch_missing_license_and_unexpected_import_fail_closed() {
        let setup_fake_node_modules = |f: &Fixture| {
            f.put(
                "node_modules/rolldown/package.json",
                r#"{"name":"rolldown","version":"1.0.0"}"#,
            );
            f.put("node_modules/rolldown/LICENSE", "MIT");
            f.put(
                "node_modules/web-push/package.json",
                r#"{"name":"web-push","version":"4.0.0","license":"MIT"}"#,
            );
            f.put("node_modules/web-push/LICENSE", "MIT License");
            f.put("node_modules/web-push/src/index.js", "export default {};\n");
        };

        // 1. Lock mismatch
        {
            let f = Fixture::new();
            setup_fake_node_modules(&f);
            let mut lock: Value =
                serde_json::from_slice(&fs::read(f.root.join("package-lock.json")).unwrap())
                    .unwrap();
            lock["packages"]["node_modules/web-push"]["version"] = json!("0.0.0");
            f.put("package-lock.json", serde_json::to_string(&lock).unwrap());
            let mut opts = f.options();
            let mut hooks = f.default_hooks();
            hooks.worker_artifacts = None;
            opts.hooks = Some(hooks);
            assert!(create_release(opts).unwrap_err().contains("lock version"));
        }

        // 2. http_ece fallback license mismatch
        {
            let f = Fixture::new();
            setup_fake_node_modules(&f);
            f.put(
                "node_modules/http_ece/package.json",
                r#"{"name":"http_ece","version":"1.2.1","license":"MIT"}"#,
            );
            f.put("node_modules/http_ece/ece.js", "export default {};\n");
            f.put(
                "deploy/hostinger/notification-push/licenses/http_ece-LICENSE.txt",
                "Wrong license source",
            );
            let lock = json!({
                "packages": {
                    "node_modules/rolldown": {"version": "1.0.0", "integrity": "sha512-tool"},
                    "node_modules/http_ece": {"version": "1.2.1", "integrity": "sha512-ece"},
                }
            });
            let bundle = GeneratedWorkerBundle {
                code: "export const ok = 1;".to_owned(),
                exports: vec![],
                modules: vec![
                    f.root
                        .join("node_modules/http_ece/ece.js")
                        .to_string_lossy()
                        .into_owned(),
                ],
                imports: vec!["node:crypto".to_owned()],
                dynamic_imports: vec![],
            };
            let err =
                validate_and_assemble_worker_artifacts(&f.root, None, &lock, vec![], bundle, None)
                    .unwrap_err();
            assert!(err.contains("license source differs"), "{err}");
        }

        // 3. Unexpected local import
        {
            let f = Fixture::new();
            setup_fake_node_modules(&f);
            f.put(
                "scripts/unreviewed-helper.mjs",
                "console.log('unreviewed');",
            );
            let lock = json!({
                "packages": {
                    "node_modules/rolldown": {"version": "1.0.0", "integrity": "sha512-tool"},
                }
            });
            let bundle = GeneratedWorkerBundle {
                code: "export const ok = 1;".to_owned(),
                exports: vec![],
                modules: vec![
                    f.root
                        .join("scripts/unreviewed-helper.mjs")
                        .to_string_lossy()
                        .into_owned(),
                ],
                imports: vec![],
                dynamic_imports: vec![],
            };
            let err =
                validate_and_assemble_worker_artifacts(&f.root, None, &lock, vec![], bundle, None)
                    .unwrap_err();
            assert!(err.contains("Unexpected worker source module"), "{err}");
        }

        // 4. Valid bundle assembly & license + provenance generation
        {
            let f = Fixture::new();
            f.put(
                "scripts/notification-push-worker.mjs",
                "export default {};\n",
            );
            setup_fake_node_modules(&f);
            f.put(
                "node_modules/http_ece/package.json",
                r#"{"name":"http_ece","version":"1.2.1","license":"MIT"}"#,
            );
            f.put("node_modules/http_ece/ece.js", "export default {};\n");
            let lock = json!({
                "packages": {
                    "node_modules/rolldown": {"version": "1.0.0", "integrity": "sha512-tool"},
                    "node_modules/web-push": {"version": "4.0.0", "integrity": "sha512-wp"},
                    "node_modules/http_ece": {"version": "1.2.1", "integrity": "sha512-ece"},
                }
            });
            let bundle = GeneratedWorkerBundle {
                code: "export function publicAddress() {} export function readWorkerResponse() {} export function nativeWebhookRpc() {}".to_owned(),
                exports: vec![
                    "publicAddress".to_owned(),
                    "readWorkerResponse".to_owned(),
                    "nativeWebhookRpc".to_owned(),
                ],
                modules: vec![
                    f.root
                        .join("scripts/notification-push-worker.mjs")
                        .to_string_lossy()
                        .into_owned(),
                    f.root
                        .join("node_modules/web-push/src/index.js")
                        .to_string_lossy()
                        .into_owned(),
                    f.root
                        .join("node_modules/http_ece/ece.js")
                        .to_string_lossy()
                        .into_owned(),
                ],
                imports: vec!["node:crypto".to_owned()],
                dynamic_imports: vec![],
            };
            let artifacts =
                validate_and_assemble_worker_artifacts(&f.root, None, &lock, vec![], bundle, None)
                    .unwrap();
            assert!(artifacts.contains_key("deploy/hostinger/notification-push/worker.mjs"));
            assert!(artifacts.contains_key("deploy/hostinger/notification-push/provenance.json"));
            assert!(
                artifacts
                    .contains_key("deploy/hostinger/notification-push/licenses/web-push-LICENSE")
            );
            assert!(
                artifacts.contains_key(
                    "deploy/hostinger/notification-push/licenses/http_ece-LICENSE.txt"
                )
            );
            assert!(
                artifacts
                    .contains_key("deploy/hostinger/notification-push/licenses/rolldown-LICENSE")
            );
        }
    }

    #[test]
    fn incremental_release_and_pinned_compact_history() {
        let archive_path_on_disk = repo_root().join(ARCHIVE_PATH);
        if !archive_path_on_disk.is_file() {
            return;
        }
        let archive_bytes = fs::read(&archive_path_on_disk).unwrap();
        let archived = decode_checkout_prefix(&archive_bytes).unwrap();
        assert_eq!(archived.len(), 784);

        // 1. Complete and partial image proofs bound to archived prefix
        {
            let (f, proof) = with_generated_proof();
            let rows: Vec<Value> = archived
                .iter()
                .map(|(name, bytes)| {
                    json!({
                        "path": format!("supabase/migrations/{name}"),
                        "sha256": sha256_hex(bytes)
                    })
                })
                .collect();
            assert_eq!(rows.len(), 784);
            fs::remove_dir_all(f.root.join("supabase/migrations")).unwrap();
            f.put(ARCHIVE_PATH, &archive_bytes);

            let attempt = |name: &str, inv: &[Value]| -> Result<ReleaseManifest, String> {
                let mut p = proof.clone();
                p["migrationInventory"] = Value::Array(inv.to_vec());
                let wire = serde_json::to_string(&p["migrationInventory"]).unwrap();
                p["migrationInventorySha256"] = json!(sha256_hex(wire.as_bytes()));
                f.put(PG_PROOF, serde_json::to_string(&p).unwrap());
                let mut opts = f.options();
                opts.installed_baseline = Some("d9d0bed6".to_owned());
                opts.output_directory = f.root.join(name);
                create_release(opts).map(|r| r.manifest)
            };

            let full = attempt("full", &rows).unwrap();
            let partial = attempt("partial", &rows[..3]).unwrap();
            assert_eq!(
                full.installed_migration_prefix,
                partial.installed_migration_prefix
            );
            assert_eq!(full.installed_migration_prefix.as_ref().unwrap().count, 784);
            assert!(full.migrations.is_empty());
            assert!(partial.migrations.is_empty());
            assert_eq!(full.runtime["requiresLiveDataPreflight"], true);
            assert_eq!(partial.runtime, full.runtime);

            assert!(
                attempt("reordered", &[rows[1].clone(), rows[0].clone()])
                    .unwrap_err()
                    .contains("compatibility evidence")
            );

            fs::remove_file(f.root.join(ARCHIVE_PATH)).unwrap();
            assert_eq!(
                attempt("metadata", &rows)
                    .unwrap()
                    .installed_migration_prefix,
                full.installed_migration_prefix
            );
            let missing_err = attempt("missing", &rows[..3]).unwrap_err();
            assert!(
                missing_err.to_lowercase().contains("migration")
                    || missing_err.contains("Unverified"),
                "{missing_err}"
            );
        }

        // 2. Pinned compact history + tail migrations + delta release
        {
            let f = Fixture::new();
            f.put(ARCHIVE_PATH, &archive_bytes);
            let tracked_empty = BTreeSet::new();
            assert!(
                package_history(&f.root, Some(&tracked_empty))
                    .unwrap_err()
                    .contains("untracked")
            );
            assert!(
                package_history(&f.root, None)
                    .unwrap_err()
                    .contains("overlaps")
            );

            fs::remove_dir_all(f.root.join("supabase/migrations")).unwrap();
            let tracked_archive = BTreeSet::from([ARCHIVE_PATH.to_owned()]);
            let loaded = package_history(&f.root, Some(&tracked_archive)).unwrap();
            assert_eq!(loaded.archived.len(), 784);

            let mut added_tail = false;
            if repo_root().join("supabase/migrations").is_dir() {
                for entry in fs::read_dir(repo_root().join("supabase/migrations")).unwrap() {
                    let entry = entry.unwrap();
                    let name = entry.file_name().into_string().unwrap();
                    if name.get(..14).is_some_and(|v| v > "20261213161000") {
                        let path = format!("supabase/migrations/{name}");
                        f.put(&path, fs::read(entry.path()).unwrap());
                        added_tail = true;
                    }
                }
            }
            if !added_tail {
                f.put(
                    "supabase/migrations/20261214000000_tail_test.sql",
                    concat!("beg", "in;\nselect 1;\ncommit;\n"),
                );
            }

            let manifest = f.release().unwrap().manifest;
            assert!(!manifest.files.iter().any(|file| file.path == ARCHIVE_PATH));
            assert!(manifest.migrations.len() >= 784);

            let mut delta_opts = f.options();
            delta_opts.installed_baseline = Some("d9d0bed6".to_owned());
            delta_opts.output_directory = f.root.join("delta");
            let delta = create_release(delta_opts).unwrap().manifest;
            assert_eq!(
                delta.installed_migration_prefix,
                Some(InstalledMigrationPrefix {
                    count: 784,
                    through: "20261213161000".to_owned(),
                    sha256: "c2024add8f4ad4d00782487dba8aa62aadd6a9ec53df74dedc50f05004b71110"
                        .to_owned(),
                })
            );
            assert_eq!(delta.migrations, manifest.migrations[784..]);
            assert_eq!(delta.runtime, manifest.runtime);
            assert_eq!(
                delta
                    .files
                    .iter()
                    .filter(|file| file.path.starts_with("supabase/migrations/"))
                    .map(|file| file.path.as_str())
                    .collect::<Vec<_>>(),
                delta
                    .migrations
                    .iter()
                    .map(|m| m.path.as_str())
                    .collect::<Vec<_>>()
            );

            let mut bad_opts = f.options();
            bad_opts.installed_baseline = Some("unknown".to_owned());
            bad_opts.output_directory = f.root.join("bad");
            assert!(create_release(bad_opts).unwrap_err().contains("Unverified"));

            // Untrusted gzip payload rejected
            let mut gz = GzEncoder::new(Vec::new(), Compression::default());
            gz.write_all(b"untrusted").unwrap();
            f.put(ARCHIVE_PATH, gz.finish().unwrap());
            assert!(
                package_history(&f.root, None)
                    .unwrap_err()
                    .contains("reviewed release")
            );

            fs::remove_file(f.root.join(ARCHIVE_PATH)).unwrap();
            assert!(
                package_history(&f.root, Some(&tracked_archive))
                    .unwrap_err()
                    .contains("Missing tracked")
            );
        }
    }

    #[test]
    fn storage_only_and_native_profile_switches_enforce_invariants() {
        let mut sw = Switches::default();
        assert!(sw.validate_profile("mixed", None).is_ok());
        assert!(sw.validate_profile("4", None).is_err());

        sw.storage_only = true;
        assert!(sw.validate_profile("storage-edge", Some(false)).is_ok());
        assert!(sw.validate_profile("storage-edge", Some(true)).is_err());
        sw.delivery_only = true;
        assert!(sw.validate_profile("storage-edge", Some(true)).is_ok());
        sw.no_edge = true;
        assert!(sw.validate_profile("4", None).is_ok());
        sw.native_compose = true;
        assert!(sw.validate_profile("5", None).is_ok());

        sw.lti_full_ingress = true;
        assert!(sw.validate_profile("5", None).is_err());
        sw.lti_ingress = true;
        assert!(sw.validate_profile("5", None).is_ok());

        sw.deletions_ingress = true;
        assert!(sw.validate_profile("5", None).is_err());
        sw.removal_worker = true;
        sw.removal_account = true;
        assert!(sw.validate_profile("5", None).is_ok());
    }

    #[test]
    fn cli_argument_validation_rejects_missing_output_odd_and_repeated_flags() {
        let args = |items: &[&str]| -> Vec<OsString> { items.iter().map(OsString::from).collect() };
        assert_eq!(
            run_package(&args(&["--output"])).unwrap_err(),
            "Arguments require explicit values."
        );
        assert_eq!(
            run_package(&args(&["--unknown", "val"])).unwrap_err(),
            "Unknown or repeated release argument."
        );
        assert_eq!(
            run_package(&args(&["--output", "a", "--output", "b"])).unwrap_err(),
            "Unknown or repeated release argument."
        );
        assert_eq!(
            run_package(&args(&["--commit", TEST_COMMIT])).unwrap_err(),
            "A release output directory is required."
        );
    }

    #[test]
    fn pack_archive_writes_0755_mode_for_native_binaries_and_0644_for_configs() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("release.tar.gz");
        let entries = vec![
            ArchiveEntry {
                path: super::super::config::CONTROLLER,
                mode: if is_native_binary_path(super::super::config::CONTROLLER) {
                    0o755
                } else {
                    0o644
                },
                data: b"\x7fELF_UPDATER",
            },
            ArchiveEntry {
                path: "deploy/hostinger/rust/build.json",
                mode: if is_native_binary_path("deploy/hostinger/rust/build.json") {
                    0o755
                } else {
                    0o644
                },
                data: b"{}",
            },
        ];
        let mut out_file = File::create(&out).unwrap();
        write_ustar_gz(&mut out_file, &entries).unwrap();
        let members = read_tar_gz_with_modes(&out);
        assert_eq!(members[super::super::config::CONTROLLER].1, 0o755);
        assert_eq!(members["deploy/hostinger/rust/build.json"].1, 0o644);
    }
}
