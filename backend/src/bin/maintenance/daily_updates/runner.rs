//! Discovery, plan application, candidate export, proof verification, and CLI dispatch.

use super::{
    ALLOWED_FILE_COUNT, API_BASE, BACKEND_COMPOSE, CandidateFile, CandidatePatch, ComponentChange,
    ComponentResult, FILE_TYPE_SOURCE, IMAGE_POLICIES, JOSE_SOURCE, MaintenancePlan,
    MaintenanceQueries, MigrationEntry, MigrationInventoryReceipt, NODE_VERSION, PG_PROOF,
    PlanComponent, REPOSITORY, SDK_FILES, WEB_COMPOSE, compare_versions, compose_images,
    has_exact_import, is_allowed_file, is_semver_3, is_sha64_lower, is_valid_npm_name,
    package_group, percent_encode_component, save_json, sha256_hex, stable_version, validate_plan,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use jiff::Timestamp;
use serde_json::{Value, json};
use std::{
    cmp::Ordering,
    collections::BTreeMap,
    env,
    ffi::OsString,
    fs::{self, OpenOptions},
    future::Future,
    io::Write as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
    time::Duration,
};

const MAX_COMMAND_OUTPUT: usize = 12 * 1024 * 1024;
const DEFAULT_FETCH_LIMIT: usize = 4 * 1024 * 1024;
const NODE_INDEX_LIMIT: usize = 8 * 1024 * 1024;
const MAX_CANDIDATE_FILE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub(crate) struct ProofEnvironment {
    pub(crate) verifier_override: Option<String>,
    pub(crate) gh_token_present: bool,
    pub(crate) portal_rust_storage_only: Option<String>,
    pub(crate) portal_kvm_baseline: Option<String>,
}

impl ProofEnvironment {
    pub(crate) fn from_process() -> Self {
        Self {
            verifier_override: env::var("LUMINOVIA_PG_PROOF_VERIFIER").ok(),
            gh_token_present: env::var_os("GH_TOKEN").is_some()
                || env::var_os("GITHUB_TOKEN").is_some(),
            portal_rust_storage_only: env::var("PORTAL_RUST_STORAGE_ONLY").ok(),
            portal_kvm_baseline: env::var("PORTAL_KVM_BASELINE").ok(),
        }
    }
}

pub(crate) fn storage_only_mode_with(value: Option<&str>) -> Result<bool, String> {
    let mode = value.unwrap_or("0");
    match mode {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err("Invalid PORTAL_RUST_STORAGE_ONLY value.".to_owned()),
    }
}

#[allow(dead_code)]
pub(crate) fn storage_only_mode() -> Result<bool, String> {
    let val = env::var("PORTAL_RUST_STORAGE_ONLY").ok();
    storage_only_mode_with(val.as_deref())
}

pub(crate) fn require_replay_mode_with(value: Option<&str>) -> Result<(), String> {
    if storage_only_mode_with(value)? {
        return Err(
            "Storage-only mode forbids SQL replay. Use a separate isolated rehearsal.".to_owned(),
        );
    }
    Ok(())
}

pub(crate) fn require_replay_mode() -> Result<(), String> {
    let val = env::var("PORTAL_RUST_STORAGE_ONLY").ok();
    require_replay_mode_with(val.as_deref())
}

pub(crate) trait MetadataClient {
    fn fetch_json(
        &self,
        url: &str,
        github: bool,
        limit: usize,
    ) -> impl Future<Output = Result<Value, String>> + Send;
}

pub(crate) struct ReqwestMetadataClient {
    client: reqwest::Client,
    gh_token: Option<String>,
}

impl ReqwestMetadataClient {
    pub(crate) fn new() -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| "Failed to construct upstream metadata client.".to_owned())?;
        let gh_token = env::var("GH_TOKEN").ok().filter(|v| !v.is_empty());
        Ok(Self { client, gh_token })
    }
}

impl MetadataClient for ReqwestMetadataClient {
    async fn fetch_json(&self, url: &str, github: bool, limit: usize) -> Result<Value, String> {
        let mut req = self
            .client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/json")
            .header(reqwest::header::USER_AGENT, "Luminovia-Daily-Maintenance/1");
        if github {
            req = req.header("X-GitHub-Api-Version", "2026-03-10");
            if let Some(token) = &self.gh_token {
                req = req.header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"));
            }
        }
        let mut resp = req
            .send()
            .await
            .map_err(|_| "Official upstream metadata request failed.".to_owned())?;
        if !resp.status().is_success() {
            return Err("Official upstream metadata request failed.".to_owned());
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|_| "Official upstream metadata request failed.".to_owned())?
        {
            if body
                .len()
                .checked_add(chunk.len())
                .is_none_or(|n| n > limit)
            {
                return Err("Upstream metadata exceeded its bound.".to_owned());
            }
            body.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&body)
            .map_err(|_| "Official upstream metadata request failed.".to_owned())
    }
}

pub(crate) trait CommandRunner {
    fn run(&self, root: &Path, executable: &str, args: &[&str]) -> Result<String, String>;
}

pub(crate) struct StdCommandRunner;

impl CommandRunner for StdCommandRunner {
    fn run(&self, root: &Path, executable: &str, args: &[&str]) -> Result<String, String> {
        run_command_stdout(root, executable, args)
    }
}

/// Run a local maintenance command in the candidate checkout and withhold private output.
pub(crate) fn run_command_stdout(
    root: &Path,
    executable: &str,
    args: &[&str],
) -> Result<String, String> {
    let output = Command::new(executable)
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|_| "Maintenance command failed; private command output withheld.".to_owned())?;
    if !output.status.success() || output.stdout.len() > MAX_COMMAND_OUTPUT {
        return Err("Maintenance command failed; private command output withheld.".to_owned());
    }
    String::from_utf8(output.stdout)
        .map(|s| s.trim().to_owned())
        .map_err(|_| "Maintenance command failed; private command output withheld.".to_owned())
}

pub(crate) fn run_command_bytes(
    root: &Path,
    executable: &str,
    args: &[&str],
) -> Result<Vec<u8>, String> {
    let output = Command::new(executable)
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|_| "Maintenance command failed; private command output withheld.".to_owned())?;
    if !output.status.success() || output.stdout.len() > MAX_COMMAND_OUTPUT {
        return Err("Maintenance command failed; private command output withheld.".to_owned());
    }
    Ok(output.stdout)
}

pub(crate) fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn canonical_pinned_verifier(pinned: &str) -> Result<PathBuf, String> {
    let path = Path::new(pinned);
    #[cfg(unix)]
    let starts_valid = pinned.starts_with('/');
    #[cfg(not(unix))]
    let starts_valid = path.is_absolute();
    if !starts_valid {
        return Err("Invalid PostgreSQL proof verifier.".to_owned());
    }
    let normalized = clean_lexically(path);
    if normalized != path {
        return Err("Invalid PostgreSQL proof verifier.".to_owned());
    }
    let meta =
        fs::symlink_metadata(path).map_err(|_| "Invalid PostgreSQL proof verifier.".to_owned())?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err("Invalid PostgreSQL proof verifier.".to_owned());
    }
    Ok(path.to_path_buf())
}

fn clean_lexically(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

static LOCAL_VERIFIER: OnceLock<PathBuf> = OnceLock::new();

pub(crate) fn proof_verifier_path(
    root: &Path,
    proof_env: &ProofEnvironment,
) -> Result<PathBuf, String> {
    if let Some(pinned) = &proof_env.verifier_override {
        return canonical_pinned_verifier(pinned);
    }
    if proof_env.gh_token_present {
        return Err("An isolated prebuilt PostgreSQL proof verifier is required.".to_owned());
    }
    if let Some(cached) = LOCAL_VERIFIER.get() {
        return Ok(cached.clone());
    }
    let target = root.join("scripts/revamp/migration-history/target");
    let mut cmd = Command::new("cargo");
    cmd.args([
        "+1.100.1",
        "build",
        "--locked",
        "--quiet",
        "--bin",
        "migration-history",
        "--manifest-path",
        "scripts/revamp/migration-history/Cargo.toml",
        "--target-dir",
    ])
    .arg(&target)
    .current_dir(root)
    .env_clear()
    .env("CARGO_PROFILE_DEV_DEBUG", "0")
    .env("CARGO_INCREMENTAL", "0")
    .env("CARGO_BUILD_JOBS", "1")
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    for key in ["PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME", "TMPDIR"] {
        if let Some(val) = env::var_os(key) {
            cmd.env(key, val);
        }
    }
    let status = cmd
        .status()
        .map_err(|_| "Failed to build PostgreSQL proof verifier.".to_owned())?;
    if !status.success() {
        return Err("Failed to build PostgreSQL proof verifier.".to_owned());
    }
    let bin = target.join("debug").join(if cfg!(windows) {
        "migration-history.exe"
    } else {
        "migration-history"
    });
    let _ = LOCAL_VERIFIER.set(bin.clone());
    Ok(bin)
}

fn spawn_verifier(
    verifier: &Path,
    cwd: &Path,
    args: &[&str],
    input: Option<&[u8]>,
    max_stdout: usize,
) -> Result<(i32, Vec<u8>, String), String> {
    let mut cmd = Command::new(verifier);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|_| "PostgreSQL proof verifier execution failed.".to_owned())?;
    if let Some(bytes) = input
        && let Some(mut stdin) = child.stdin.take()
    {
        stdin
            .write_all(bytes)
            .map_err(|_| "PostgreSQL proof verifier input write failed.".to_owned())?;
    }
    let out = child
        .wait_with_output()
        .map_err(|_| "PostgreSQL proof verifier execution failed.".to_owned())?;
    if out.stdout.len() > max_stdout {
        return Err("PostgreSQL proof verifier output exceeded its bound.".to_owned());
    }
    let code = out.status.code().unwrap_or(-1);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    Ok((code, out.stdout, stderr))
}

pub(crate) fn maintenance_inventory(
    root: &Path,
    destination: Option<&Path>,
    proof_env: &ProofEnvironment,
) -> Result<MigrationInventoryReceipt, String> {
    require_replay_mode_with(proof_env.portal_rust_storage_only.as_deref())?;
    let repo = repo_root();
    let verifier = proof_verifier_path(&repo, proof_env)?;
    let abs_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let root_str = abs_root.to_string_lossy().into_owned();
    let mut owned_args = vec!["maintenance-inventory".to_owned(), root_str];
    if let Some(dest) = destination {
        let abs_dest = if dest.is_absolute() {
            dest.to_path_buf()
        } else {
            env::current_dir().map_err(|e| e.to_string())?.join(dest)
        };
        owned_args.push(clean_lexically(&abs_dest).to_string_lossy().into_owned());
    }
    let arg_refs: Vec<&str> = owned_args.iter().map(String::as_str).collect();
    let (code, stdout, _) = spawn_verifier(&verifier, &repo, &arg_refs, None, 8 * 1024 * 1024)?;
    if code != 0 {
        return Err("Invalid maintenance migration inventory.".to_owned());
    }
    let receipt: MigrationInventoryReceipt = serde_json::from_slice(&stdout)
        .map_err(|_| "Invalid maintenance migration receipt.".to_owned())?;
    if receipt.migration_inventory.is_empty()
        || !is_sha64_lower(&receipt.migration_inventory_sha256)
    {
        return Err("Invalid maintenance migration receipt.".to_owned());
    }
    Ok(receipt)
}

#[allow(dead_code)]
pub(crate) fn migration_inventory(
    root: &Path,
    proof_env: &ProofEnvironment,
) -> Result<Vec<MigrationEntry>, String> {
    Ok(maintenance_inventory(root, None, proof_env)?.migration_inventory)
}

pub(crate) fn maintenance_queries(
    proof_env: &ProofEnvironment,
) -> Result<MaintenanceQueries, String> {
    require_replay_mode_with(proof_env.portal_rust_storage_only.as_deref())?;
    let repo = repo_root();
    let verifier = proof_verifier_path(&repo, proof_env)?;
    let (code, stdout, _) =
        spawn_verifier(&verifier, &repo, &["maintenance-queries"], None, 16384)?;
    if code != 0 {
        return Err("Invalid maintenance query response.".to_owned());
    }
    let queries: MaintenanceQueries = serde_json::from_slice(&stdout)
        .map_err(|_| "Invalid maintenance query response.".to_owned())?;
    for q in [
        &queries.journal,
        &queries.bootstrap,
        &queries.ready,
        &queries.size,
        &queries.roles,
    ] {
        if !q.trim().ends_with(';') {
            return Err("Invalid maintenance query response.".to_owned());
        }
    }
    Ok(queries)
}

pub(crate) fn migration_with_history(
    filename: &str,
    source: &str,
    transaction_timeout_ms: i64,
    proof_env: &ProofEnvironment,
) -> Result<String, String> {
    require_replay_mode_with(proof_env.portal_rust_storage_only.as_deref())?;
    if transaction_timeout_ms <= 0 {
        return Err("Invalid migration transaction budget.".to_owned());
    }
    if source.len() > 32 * 1024 * 1024 {
        return Err("Invalid migration source.".to_owned());
    }
    let repo = repo_root();
    let verifier = proof_verifier_path(&repo, proof_env)?;
    let timeout_str = transaction_timeout_ms.to_string();
    let (code, stdout, stderr) = spawn_verifier(
        &verifier,
        &repo,
        &["maintenance-replay", filename, &timeout_str],
        Some(source.as_bytes()),
        100 * 1024 * 1024,
    )?;
    if code == 1 {
        if stderr.contains("transaction budget") {
            return Err("Invalid migration transaction budget.".to_owned());
        }
        if stderr.contains("transaction envelope") {
            return Err("Migration requires a transaction envelope.".to_owned());
        }
    }
    let text = String::from_utf8(stdout).map_err(|_| "Invalid migration replay.".to_owned())?;
    if code != 0 || !text.ends_with("COMMIT;\n") {
        return Err("Invalid migration replay.".to_owned());
    }
    Ok(text)
}

pub(crate) fn verified_journal_count(
    expected: &[MigrationEntry],
    records: &[Value],
    complete: bool,
    proof_env: &ProofEnvironment,
) -> Result<usize, String> {
    require_replay_mode_with(proof_env.portal_rust_storage_only.as_deref())?;
    let mode = if complete { "complete" } else { "prefix" };
    let input = serde_json::to_vec(&json!({ "expected": expected, "records": records }))
        .map_err(|_| "Invalid migration journal.".to_owned())?;
    if input.len() > 80 * 1024 * 1024 {
        return Err("Invalid migration journal size.".to_owned());
    }
    let repo = repo_root();
    let verifier = proof_verifier_path(&repo, proof_env)?;
    let (code, stdout, _) = spawn_verifier(
        &verifier,
        &repo,
        &["verify-journal", mode],
        Some(&input),
        4096,
    )?;
    let expected_out = format!("verified:{mode}:{}\n", records.len());
    if code != 0 || stdout != expected_out.as_bytes() {
        return Err("Invalid migration journal.".to_owned());
    }
    Ok(records.len())
}

pub(crate) fn check_proof(
    proof: &Value,
    scope: &str,
    expected: Option<&[MigrationEntry]>,
    root: &Path,
    proof_env: &ProofEnvironment,
) -> Result<(), String> {
    let inventory_wire = serde_json::to_string(
        proof
            .get("migrationInventory")
            .unwrap_or(&Value::Array(Vec::new())),
    )
    .map_err(|_| "Invalid PostgreSQL candidate input.".to_owned())?;
    let input = serde_json::to_vec(&json!({
        "proof": proof,
        "inventoryWire": inventory_wire,
        "expected": expected,
    }))
    .map_err(|_| "Invalid PostgreSQL candidate input.".to_owned())?;
    if input.len() > 16 * 1024 * 1024 {
        return Err("Oversized PostgreSQL candidate input.".to_owned());
    }
    let repo = repo_root();
    let verifier = proof_verifier_path(&repo, proof_env)?;
    let abs_root = fs::canonicalize(root)
        .unwrap_or_else(|_| root.to_path_buf())
        .to_string_lossy()
        .into_owned();
    let baseline = proof_env
        .portal_kvm_baseline
        .as_deref()
        .unwrap_or("d9d0bed6");
    let args: Vec<&str> = if scope == "installed" {
        vec!["verify-installed-proof", &abs_root, baseline]
    } else {
        vec!["verify-pg-proof", scope]
    };
    let (code, stdout, stderr) = spawn_verifier(&verifier, &repo, &args, Some(&input), 4096)?;
    if code == 1 {
        let msg = stderr.trim();
        return Err(if msg.is_empty() {
            "PostgreSQL proof rejected.".to_owned()
        } else {
            msg.to_owned()
        });
    }
    let expected_out = format!("verified:{scope}\n");
    if code != 0 || stdout != expected_out.as_bytes() {
        return Err("PostgreSQL proof verification failed.".to_owned());
    }
    Ok(())
}

pub(crate) fn assert_pg_inventory(
    proof: &Value,
    root: &Path,
    proof_env: &ProofEnvironment,
) -> Result<(), String> {
    if storage_only_mode_with(proof_env.portal_rust_storage_only.as_deref())? {
        return check_proof(proof, "installed", None, root, proof_env);
    }
    let inventory = migration_inventory(root, proof_env)?;
    check_proof(proof, "candidate", Some(&inventory), root, proof_env)
}

pub(crate) fn validate_pg_proof(proof: &Value, proof_env: &ProofEnvironment) -> Result<(), String> {
    let repo = repo_root();
    check_proof(proof, "structure", None, &repo, proof_env)
}

/// Capture only completed source-bound PostgreSQL proof into the candidate.
pub(crate) fn capture_pg_proof(
    plan: &MaintenancePlan,
    input: &Path,
    root: &Path,
    proof_env: &ProofEnvironment,
) -> Result<(), String> {
    let Some(ComponentChange::Image { from, to, .. }) = plan
        .components
        .iter()
        .find(|item| item.id == "docker-db")
        .and_then(|item| item.changes.first())
    else {
        return Ok(());
    };
    let compose_text = fs::read_to_string(root.join(BACKEND_COMPOSE))
        .map_err(|e| format!("Failed to read backend compose: {e}"))?;
    let images = compose_images(&compose_text)?;
    let actual = images
        .get("db")
        .ok_or_else(|| "Missing db service in compose.".to_owned())?;
    if actual == from {
        return Ok(());
    }
    if actual != to {
        return Err("Unplanned PG target.".to_owned());
    }
    let raw = fs::read_to_string(input).map_err(|e| format!("Failed to read PG proof: {e}"))?;
    let proof: Value =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid PG proof JSON: {e}"))?;
    assert_pg_inventory(&proof, root, proof_env)?;
    if proof.get("sourceImage").and_then(Value::as_str) != Some(from.as_str())
        || proof.get("targetImage").and_then(Value::as_str) != Some(to.as_str())
        || proof.get("sourceCommit").and_then(Value::as_str) != Some(plan.base_commit.as_str())
    {
        return Err("PostgreSQL proof does not match candidate change.".to_owned());
    }
    save_json(&root.join(PG_PROOF), &proof)
}

/// Discover stable candidates from registry/upstream metadata within configured compatibility limits.
pub(crate) async fn discover<M: MetadataClient>(
    root: &Path,
    metadata: &M,
) -> Result<MaintenancePlan, String> {
    let pkg_text = fs::read_to_string(root.join("package.json"))
        .map_err(|e| format!("Failed to read package.json: {e}"))?;
    let pkg: Value =
        serde_json::from_str(&pkg_text).map_err(|e| format!("Invalid package.json: {e}"))?;
    let base_commit = run_command_stdout(root, "git", &["rev-parse", "HEAD"])?;
    let mut plan = MaintenancePlan {
        schema_version: 1,
        repository: REPOSITORY.to_owned(),
        base_commit,
        checked_at: Some(Timestamp::now().to_string()),
        components: Vec::new(),
        held: Vec::new(),
        observations: Vec::new(),
    };

    let mut groups: BTreeMap<String, Vec<ComponentChange>> = BTreeMap::new();
    for section in ["dependencies", "devDependencies", "overrides"] {
        let Some(entries) = pkg.get(section).and_then(Value::as_object) else {
            continue;
        };
        for (name, from_val) in entries {
            let from = from_val
                .as_str()
                .ok_or_else(|| "Dependencies must have exact stable versions.".to_owned())?;
            if !is_valid_npm_name(name) || !stable_version(from) {
                return Err("Dependencies must have exact stable versions.".to_owned());
            }
            let url = format!(
                "https://registry.npmjs.org/{}/latest",
                percent_encode_component(name)
            );
            match metadata.fetch_json(&url, false, DEFAULT_FETCH_LIMIT).await {
                Ok(latest) => {
                    let latest_name = latest.get("name").and_then(Value::as_str);
                    let latest_version = latest.get("version").and_then(Value::as_str);
                    if let (Some(ln), Some(lv)) = (latest_name, latest_version)
                        && ln == name
                        && stable_version(lv)
                    {
                        plan.observations.push(json!({
                            "component": format!("npm:{name}"),
                            "current": from,
                            "latest": lv,
                        }));
                        if compare_versions(lv, from) == Ordering::Greater {
                            let key = package_group(name).to_owned();
                            groups.entry(key).or_default().push(ComponentChange::Npm {
                                section: section.to_owned(),
                                name: name.clone(),
                                from: from.to_owned(),
                                to: lv.to_owned(),
                            });
                        }
                    } else {
                        plan.held.push(json!({
                            "component": format!("npm:{name}"),
                            "reason": "stable_registry_metadata_unavailable",
                        }));
                    }
                }
                Err(_) => {
                    plan.held.push(json!({
                        "component": format!("npm:{name}"),
                        "reason": "stable_registry_metadata_unavailable",
                    }));
                }
            }
        }
    }
    for (label, changes) in groups {
        let id = format!("npm-{}", &sha256_hex(label.as_bytes())[..16]);
        plan.components.push(PlanComponent {
            id,
            kind: "npm".to_owned(),
            label: Some(label),
            requires_live_data_preflight: None,
            changes,
        });
    }
    // Refresh compatible transitive ranges even when direct versions did not move.
    plan.components.push(PlanComponent {
        id: "npm-lock".to_owned(),
        kind: "lock".to_owned(),
        label: Some("compatible npm lockfile updates".to_owned()),
        requires_live_data_preflight: None,
        changes: Vec::new(),
    });

    let mut files = BTreeMap::new();
    for file in [BACKEND_COMPOSE, WEB_COMPOSE] {
        let text = fs::read_to_string(root.join(file))
            .map_err(|e| format!("Failed to read {file}: {e}"))?;
        files.insert(file, compose_images(&text)?);
    }

    for policy in IMAGE_POLICIES {
        let current = files
            .get(policy.file)
            .and_then(|map| map.get(policy.service))
            .ok_or_else(|| "Required runtime service is missing.".to_owned())?
            .clone();
        let release_url = format!("{API_BASE}/repos/{}/releases/latest", policy.release);
        let outcome: Result<(), ()> = async {
            let release = metadata
                .fetch_json(&release_url, true, DEFAULT_FETCH_LIMIT)
                .await
                .map_err(|_| ())?;
            let draft = release
                .get("draft")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let prerelease = release
                .get("prerelease")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let tag_name = release.get("tag_name").and_then(Value::as_str).ok_or(())?;
            if draft || prerelease || !tag_name.starts_with(policy.prefix) {
                return Err(());
            }
            let version = &tag_name[policy.prefix.len()..];
            if !stable_version(version) {
                return Err(());
            }
            let tag = format!(
                "{}{version}{}",
                policy.image_prefix.unwrap_or(policy.prefix),
                policy.suffix
            );
            let hub_url = format!(
                "https://hub.docker.com/v2/repositories/{}/tags/{tag}",
                policy.image
            );
            let image = metadata
                .fetch_json(&hub_url, false, DEFAULT_FETCH_LIMIT)
                .await
                .map_err(|_| ())?;
            let digest = image.get("digest").and_then(Value::as_str).ok_or(())?;
            let entries = image.get("images").and_then(Value::as_array).ok_or(())?;
            let valid_digest = digest.strip_prefix("sha256:").is_some_and(is_sha64_lower)
                && entries.iter().any(|entry| {
                    entry.get("os").and_then(Value::as_str) == Some("linux")
                        && entry.get("architecture").and_then(Value::as_str) == Some("amd64")
                });
            if !valid_digest {
                return Err(());
            }
            let repo_name = if policy.image == "library/caddy" {
                "caddy"
            } else {
                policy.image
            };
            let pin = format!("{repo_name}:{tag}@{digest}");
            let html_url = release.get("html_url").cloned().unwrap_or(Value::Null);
            plan.observations.push(json!({
                "component": format!("docker:{}", policy.service),
                "current": current,
                "latest": pin,
                "source": html_url,
            }));
            let current_digest = current.split('@').nth(1).unwrap_or("");
            let already_current = digest == current_digest
                || entries.iter().any(|entry| {
                    entry.get("os").and_then(Value::as_str) == Some("linux")
                        && entry.get("architecture").and_then(Value::as_str) == Some("amd64")
                        && entry.get("digest").and_then(Value::as_str) == Some(current_digest)
                });
            if !already_current {
                plan.components.push(PlanComponent {
                    id: format!("docker-{}", policy.service),
                    kind: "image".to_owned(),
                    label: Some(policy.service.to_owned()),
                    requires_live_data_preflight: None,
                    changes: vec![ComponentChange::Image {
                        file: policy.file.to_owned(),
                        service: policy.service.to_owned(),
                        from: current.clone(),
                        to: pin,
                    }],
                });
            }
            Ok(())
        }
        .await;
        if outcome.is_err() {
            plan.held.push(json!({
                "component": format!("docker:{}", policy.service),
                "reason": "official_stable_image_metadata_unavailable",
            }));
        }
    }

    // PostgreSQL 17 guarded update discovery.
    let pg_outcome: Result<(), ()> = async {
        let releases_url = format!("{API_BASE}/repos/supabase/postgres/releases?per_page=100");
        let releases = metadata
            .fetch_json(&releases_url, true, DEFAULT_FETCH_LIMIT)
            .await
            .map_err(|_| ())?;
        let items = releases.as_array().ok_or(())?;
        let mut stable: Vec<&Value> = items
            .iter()
            .filter(|item| {
                !item.get("draft").and_then(Value::as_bool).unwrap_or(false)
                    && !item
                        .get("prerelease")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    && item
                        .get("tag_name")
                        .and_then(Value::as_str)
                        .is_some_and(stable_version)
            })
            .collect();
        stable.sort_by(|a, b| {
            let ta = a.get("tag_name").and_then(Value::as_str).unwrap_or("");
            let tb = b.get("tag_name").and_then(Value::as_str).unwrap_or("");
            compare_versions(tb, ta)
        });
        let same_major = stable
            .iter()
            .copied()
            .find(|item| {
                item.get("tag_name")
                    .and_then(Value::as_str)
                    .is_some_and(|t| t.starts_with("17."))
            })
            .ok_or(())?;
        let current = files
            .get(BACKEND_COMPOSE)
            .and_then(|map| map.get("db"))
            .ok_or(())?;
        let same_major_tag = same_major
            .get("tag_name")
            .and_then(Value::as_str)
            .ok_or(())?;
        plan.observations.push(json!({
            "component": "docker:db",
            "current": current,
            "latestStableRelease": same_major_tag,
            "source": same_major.get("html_url").cloned().unwrap_or(Value::Null),
        }));
        let tag_url = format!(
            "https://hub.docker.com/v2/repositories/supabase/postgres/tags/{same_major_tag}"
        );
        let tag = metadata
            .fetch_json(&tag_url, false, DEFAULT_FETCH_LIMIT)
            .await
            .map_err(|_| ())?;
        let digest = tag.get("digest").and_then(Value::as_str).ok_or(())?;
        if !digest.strip_prefix("sha256:").is_some_and(is_sha64_lower) {
            return Err(());
        }
        if !current.ends_with(&format!("@{digest}")) {
            plan.components.push(PlanComponent {
                id: "docker-db".to_owned(),
                kind: "image".to_owned(),
                label: Some("PostgreSQL17 guarded data upgrade".to_owned()),
                requires_live_data_preflight: Some(true),
                changes: vec![ComponentChange::Image {
                    file: BACKEND_COMPOSE.to_owned(),
                    service: "db".to_owned(),
                    from: current.clone(),
                    to: format!("supabase/postgres:{same_major_tag}@{digest}"),
                }],
            });
        }
        if let Some(top) = stable.first()
            && let Some(top_tag) = top.get("tag_name").and_then(Value::as_str)
            && !top_tag.starts_with("17.")
        {
            plan.held.push(json!({
                "component": "docker:db-major",
                "candidate": top_tag,
                "reason": "requires_non_destructive_major_migration_path",
            }));
        }
        Ok(())
    }
    .await;
    if pg_outcome.is_err() {
        plan.held.push(json!({
            "component": "docker:db",
            "reason": "official_postgres_metadata_unavailable",
        }));
    }

    // JSR @panva/jose discovery.
    let jsr_outcome: Result<(), ()> = async {
        let text = fs::read_to_string(root.join(JOSE_SOURCE)).map_err(|_| ())?;
        let from = extract_jsr_jose_version(&text).ok_or(())?;
        let registry = metadata
            .fetch_json(
                "https://jsr.io/@panva/jose/meta.json",
                false,
                DEFAULT_FETCH_LIMIT,
            )
            .await
            .map_err(|_| ())?;
        let latest = registry.get("latest").and_then(Value::as_str).ok_or(())?;
        let yanked = registry
            .get("versions")
            .and_then(|v| v.get(latest))
            .and_then(|v| v.get("yanked"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !stable_version(latest) || yanked {
            return Err(());
        }
        plan.observations.push(json!({
            "component": "jsr:@panva/jose",
            "current": from,
            "latest": latest,
        }));
        if from != latest
            && (from.split('.').count() < 3 || compare_versions(latest, from) == Ordering::Greater)
        {
            plan.components.push(PlanComponent {
                id: "jsr-jose".to_owned(),
                kind: "jsr".to_owned(),
                label: Some("@panva/jose".to_owned()),
                requires_live_data_preflight: None,
                changes: vec![ComponentChange::Jsr {
                    file: JOSE_SOURCE.to_owned(),
                    from: from.to_owned(),
                    to: latest.to_owned(),
                }],
            });
        }
        Ok(())
    }
    .await;
    if jsr_outcome.is_err() {
        plan.held.push(json!({
            "component": "jsr:@panva/jose",
            "reason": "stable_jsr_metadata_unavailable",
        }));
    }

    // Node compiler discovery.
    let node_outcome: Result<(), ()> = async {
        let current = fs::read_to_string(root.join(NODE_VERSION))
            .map_err(|_| ())?
            .trim()
            .to_owned();
        if !is_semver_3(&current) {
            return Err(());
        }
        let releases = metadata
            .fetch_json(
                "https://nodejs.org/dist/index.json",
                false,
                NODE_INDEX_LIMIT,
            )
            .await
            .map_err(|_| ())?;
        let arr = releases.as_array().ok_or(())?;
        let mut versions: Vec<String> = arr
            .iter()
            .filter_map(|item| item.get("version").and_then(Value::as_str))
            .filter_map(|v| v.strip_prefix('v'))
            .filter(|v| is_semver_3(v))
            .map(str::to_owned)
            .collect();
        versions.sort_by(|a, b| compare_versions(b, a));
        let latest = versions.first().ok_or(())?;
        plan.observations.push(json!({
            "component": "node:build",
            "current": current,
            "latest": latest,
            "source": "https://nodejs.org/dist/index.json",
        }));
        if compare_versions(latest, &current) == Ordering::Greater {
            plan.components.push(PlanComponent {
                id: "node-build".to_owned(),
                kind: "node".to_owned(),
                label: Some("Node build compiler".to_owned()),
                requires_live_data_preflight: None,
                changes: vec![ComponentChange::Node {
                    file: NODE_VERSION.to_owned(),
                    from: current,
                    to: latest.clone(),
                }],
            });
        }
        Ok(())
    }
    .await;
    if node_outcome.is_err() {
        plan.held.push(json!({
            "component": "node:build",
            "reason": "official_stable_node_metadata_unavailable",
        }));
    }

    if plan.components.len() > 128 {
        return Err("Maintenance candidate count exceeds bound.".to_owned());
    }
    Ok(plan)
}

fn extract_jsr_jose_version(text: &str) -> Option<&str> {
    let prefix = "jsr:@panva/jose@";
    let start = text.find(prefix)? + prefix.len();
    let rest = &text[start..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(rest.len());
    let ver = &rest[..end];
    if super::is_1_to_3_part_version(ver) {
        Some(ver)
    } else {
        None
    }
}

/// Apply only selected validated components and let package resolution update the real lockfile.
pub(crate) fn apply_plan<R: CommandRunner>(
    plan: &MaintenancePlan,
    ids: &[&str],
    root: &Path,
    runner: &R,
) -> Result<Vec<String>, String> {
    validate_plan(plan)?;
    let head = run_command_stdout(root, "git", &["rev-parse", "HEAD"])?;
    if head != plan.base_commit {
        return Err("Candidate base changed.".to_owned());
    }
    let mut selected = Vec::with_capacity(ids.len());
    for id in ids {
        let found = plan
            .components
            .iter()
            .find(|item| item.id == *id)
            .ok_or_else(|| "Unknown component.".to_owned())?;
        selected.push(found);
    }
    let pkg_path = root.join("package.json");
    let pkg_text =
        fs::read_to_string(&pkg_path).map_err(|e| format!("Failed to read package.json: {e}"))?;
    let mut pkg: Value =
        serde_json::from_str(&pkg_text).map_err(|e| format!("Invalid package.json: {e}"))?;
    let mut npm = selected.iter().any(|item| item.kind == "lock");
    let mut manifest_changed = false;

    for item in selected {
        for change in &item.changes {
            match change {
                ComponentChange::Npm {
                    section,
                    name,
                    from,
                    to,
                } => {
                    let current = pkg
                        .get(section)
                        .and_then(|s| s.get(name))
                        .and_then(Value::as_str);
                    if current != Some(from.as_str()) {
                        return Err("npm source version changed.".to_owned());
                    }
                    if let Some(sec_map) = pkg.get_mut(section).and_then(Value::as_object_mut) {
                        sec_map.insert(name.clone(), Value::String(to.clone()));
                    }
                    npm = true;
                    manifest_changed = true;
                    let imports: &[&str] = match name.as_str() {
                        "@supabase/supabase-js" => &SDK_FILES,
                        "file-type" => &[FILE_TYPE_SOURCE],
                        _ => &[],
                    };
                    for file in imports {
                        let path = root.join(file);
                        let text = fs::read_to_string(&path)
                            .map_err(|e| format!("Failed to read {file}: {e}"))?;
                        let previous = format!("npm:{name}@{from}");
                        if !has_exact_import(&text, &previous)
                            || text.matches(&previous).count() != 1
                        {
                            return Err("Edge SDK pin no longer matches frontend SDK.".to_owned());
                        }
                        let next_text = text.replace(&previous, &format!("npm:{name}@{to}"));
                        fs::write(&path, next_text)
                            .map_err(|e| format!("Failed to write {file}: {e}"))?;
                    }
                }
                ComponentChange::Node { from, to, .. } => {
                    let path = root.join(NODE_VERSION);
                    let actual = fs::read_to_string(&path)
                        .map_err(|e| format!("Failed to read .node-version: {e}"))?;
                    if actual.trim() != from {
                        return Err("Node compiler source version changed.".to_owned());
                    }
                    fs::write(&path, format!("{to}\n"))
                        .map_err(|e| format!("Failed to write .node-version: {e}"))?;
                }
                ComponentChange::Jsr { from, to, .. } => {
                    let path = root.join(JOSE_SOURCE);
                    let text = fs::read_to_string(&path)
                        .map_err(|e| format!("Failed to read JSR source: {e}"))?;
                    let old_pin = format!("jsr:@panva/jose@{from}");
                    if !has_exact_import(&text, &old_pin) || text.matches(&old_pin).count() != 1 {
                        return Err("JSR source pin changed.".to_owned());
                    }
                    let next_text = text.replacen(&old_pin, &format!("jsr:@panva/jose@{to}"), 1);
                    fs::write(&path, next_text)
                        .map_err(|e| format!("Failed to write JSR source: {e}"))?;
                }
                ComponentChange::Image { file, from, to, .. } => {
                    let path = root.join(file);
                    let text = fs::read_to_string(&path)
                        .map_err(|e| format!("Failed to read {file}: {e}"))?;
                    if text.matches(from.as_str()).count() != 1 {
                        return Err("Candidate Compose image source changed.".to_owned());
                    }
                    let next_text = text.replacen(from.as_str(), to.as_str(), 1);
                    fs::write(&path, next_text)
                        .map_err(|e| format!("Failed to write {file}: {e}"))?;
                }
            }
        }
    }

    if manifest_changed {
        save_json(&pkg_path, &pkg)?;
    }
    if npm {
        runner.run(
            root,
            "npm",
            &[
                "update",
                "--package-lock-only",
                "--ignore-scripts",
                "--no-audit",
                "--no-fund",
            ],
        )?;
    }
    changed_files(root)
}

/// Read the actual Git diff for bounded promotion.
pub(crate) fn changed_files(root: &Path) -> Result<Vec<String>, String> {
    let tracked = run_command_stdout(root, "git", &["diff", "--name-only", "--no-renames"])?;
    let untracked =
        run_command_stdout(root, "git", &["ls-files", "--others", "--exclude-standard"])?;
    let mut names = Vec::new();
    for line in tracked.lines().chain(untracked.lines()) {
        if !line.is_empty() {
            if !is_allowed_file(line) {
                return Err("Candidate changed a file outside its allowlist.".to_owned());
            }
            names.push(line.to_owned());
        }
    }
    Ok(names)
}

/// Bind candidate changes to their plan, base commit and actual test status.
pub(crate) fn export_candidate(
    plan: &MaintenancePlan,
    component: &str,
    status: &str,
    root: &Path,
) -> Result<CandidatePatch, String> {
    validate_plan(plan)?;
    if component != "combined" && !plan.components.iter().any(|item| item.id == component) {
        return Err("Unknown export component.".to_owned());
    }
    if !matches!(status, "passed" | "failed") {
        return Err("Invalid candidate export status.".to_owned());
    }
    let mut files = Vec::new();
    if status == "passed" {
        for path in changed_files(root)? {
            let full = root.join(&path);
            let meta = fs::symlink_metadata(&full)
                .map_err(|e| format!("Failed to stat candidate file {path}: {e}"))?;
            if !meta.is_file()
                || meta.file_type().is_symlink()
                || meta.len() > MAX_CANDIDATE_FILE_BYTES
            {
                return Err("Candidate file violates size or type bounds.".to_owned());
            }
            let bytes = fs::read(&full)
                .map_err(|e| format!("Failed to read candidate file {path}: {e}"))?;
            let spec = format!("{}:{path}", plan.base_commit);
            let base_sha256 = match run_command_bytes(root, "git", &["show", &spec]) {
                Ok(base_bytes) => Some(sha256_hex(&base_bytes)),
                Err(_) => {
                    if path != PG_PROOF {
                        return Err(
                            "Only a generated PG proof may be a new source file.".to_owned()
                        );
                    }
                    None
                }
            };
            files.push(CandidateFile {
                path,
                contents: STANDARD.encode(&bytes),
                sha256: sha256_hex(&bytes),
                base_sha256,
            });
        }
    }
    if files.len() > ALLOWED_FILE_COUNT {
        return Err("Too many changed candidate files.".to_owned());
    }
    Ok(CandidatePatch {
        schema_version: 1,
        repository: REPOSITORY.to_owned(),
        base_commit: plan.base_commit.clone(),
        component: component.to_owned(),
        status: status.to_owned(),
        files,
    })
}

pub(crate) fn results_in(directory: &Path) -> Result<Vec<ComponentResult>, String> {
    let mut results = Vec::new();
    let entries = match fs::read_dir(directory) {
        Ok(e) => e,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(results),
        Err(err) => return Err(format!("Failed to read results directory: {err}")),
    };
    for entry in entries {
        let entry = entry.map_err(|e| format!("Failed to read result entry: {e}"))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| format!("Failed to stat result entry: {e}"))?;
        if file_type.is_dir() {
            results.extend(results_in(&path)?);
        } else if entry.file_name() == "result.json" {
            let text = fs::read_to_string(&path)
                .map_err(|e| format!("Failed to read result.json: {e}"))?;
            let parsed: ComponentResult =
                serde_json::from_str(&text).map_err(|e| format!("Invalid result.json: {e}"))?;
            results.push(parsed);
        }
    }
    Ok(results)
}

/// Select only components whose required checks actually passed.
pub(crate) fn passed_components(
    plan: &MaintenancePlan,
    results: &[ComponentResult],
    first_only: bool,
) -> Result<Vec<String>, String> {
    validate_plan(plan)?;
    if results.len() > 128 {
        return Err("Result count exceeds bound.".to_owned());
    }
    let mut accepted: Vec<String> = plan
        .components
        .iter()
        .filter(|item| {
            results.iter().any(|result| {
                result.schema_version == 1
                    && result.repository == REPOSITORY
                    && result.base_commit == plan.base_commit
                    && result.component == item.id
                    && result.status == "passed"
                    && !result.files.is_empty()
            })
        })
        .map(|item| item.id.clone())
        .collect();
    if first_only && accepted.len() > 1 {
        accepted.truncate(1);
    }
    Ok(accepted)
}

/// Combine passed candidates from the same source base into a reviewable patch.
pub(crate) fn assemble_candidates<R: CommandRunner>(
    plan: &MaintenancePlan,
    results: &[ComponentResult],
    first_only: bool,
    root: &Path,
    runner: &R,
) -> Result<(Vec<String>, Vec<String>), String> {
    let accepted = passed_components(plan, results, first_only)?;
    let refs: Vec<&str> = accepted.iter().map(String::as_str).collect();
    let names = apply_plan(plan, &refs, root, runner)?;
    Ok((accepted, names))
}

fn append_env_file(path: &Path, content: &str) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("Failed to open output file: {e}"))?;
    file.write_all(content.as_bytes())
        .map_err(|e| format!("Failed to append output file: {e}"))
}

fn parse_flag_pairs(args: &[OsString]) -> Result<BTreeMap<String, String>, String> {
    if args.len() % 2 != 0 {
        return Err("Expected --flag value pairs.".to_owned());
    }
    let mut options = BTreeMap::new();
    for pair in args.chunks_exact(2) {
        let key = pair[0]
            .to_str()
            .ok_or_else(|| "Invalid UTF-8 flag.".to_owned())?;
        let val = pair[1]
            .to_str()
            .ok_or_else(|| "Invalid UTF-8 flag value.".to_owned())?;
        let valid_key = key.starts_with("--")
            && key.len() > 2
            && key[2..]
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'-');
        if !valid_key || options.contains_key(key) {
            return Err(format!("Invalid or duplicate flag: {key}"));
        }
        options.insert(key.to_owned(), val.to_owned());
    }
    Ok(options)
}

pub(super) async fn dispatch(args: &[OsString]) -> Result<(), String> {
    let Some((op_os, rest)) = args.split_first() else {
        return Err("Missing maintenance subcommand.".to_owned());
    };
    let op = op_os
        .to_str()
        .ok_or_else(|| "Invalid subcommand.".to_owned())?;
    let root = repo_root();
    let proof_env = ProofEnvironment::from_process();

    match op {
        "scan" => {
            let opts = parse_flag_pairs(rest)?;
            let output = opts
                .get("--output")
                .ok_or_else(|| "Missing --output path.".to_owned())?;
            let metadata = ReqwestMetadataClient::new()?;
            let plan = discover(&root, &metadata).await?;
            save_json(Path::new(output), &plan)?;
            if let Ok(gh_out) = env::var("GITHUB_OUTPUT")
                && !gh_out.is_empty()
            {
                let matrix = json!({
                    "include": plan.components.iter().map(|item| json!({"id": item.id})).collect::<Vec<_>>()
                });
                let line = format!(
                    "base={}\nhas_candidates={}\nmatrix={}\n",
                    plan.base_commit,
                    !plan.components.is_empty(),
                    matrix
                );
                append_env_file(Path::new(&gh_out), &line)?;
            }
            println!(
                "{}",
                json!({
                    "candidates": plan.components.len(),
                    "held": plan.held,
                })
            );
            Ok(())
        }
        "capture-proof" | "apply" | "export" | "assemble" => {
            let opts = parse_flag_pairs(rest)?;
            let plan_path = opts
                .get("--plan")
                .ok_or_else(|| "Missing --plan path.".to_owned())?;
            let plan_raw =
                fs::read_to_string(plan_path).map_err(|e| format!("Failed to read plan: {e}"))?;
            let plan: MaintenancePlan =
                serde_json::from_str(&plan_raw).map_err(|e| format!("Invalid plan JSON: {e}"))?;
            validate_plan(&plan)?;
            match op {
                "capture-proof" => {
                    let input = opts
                        .get("--input")
                        .ok_or_else(|| "Missing --input path.".to_owned())?;
                    capture_pg_proof(&plan, Path::new(input), &root, &proof_env)
                }
                "apply" => {
                    let component = opts
                        .get("--component")
                        .ok_or_else(|| "Missing --component.".to_owned())?;
                    let names = apply_plan(&plan, &[component.as_str()], &root, &StdCommandRunner)?;
                    if let Ok(gh_out) = env::var("GITHUB_OUTPUT")
                        && !gh_out.is_empty()
                    {
                        append_env_file(
                            Path::new(&gh_out),
                            &format!("changed={}\n", !names.is_empty()),
                        )?;
                    }
                    Ok(())
                }
                "export" => {
                    let component = opts
                        .get("--component")
                        .ok_or_else(|| "Missing --component.".to_owned())?;
                    let output = opts
                        .get("--output")
                        .ok_or_else(|| "Missing --output.".to_owned())?;
                    let status = opts.get("--status").map(String::as_str).unwrap_or("passed");
                    let patch = export_candidate(&plan, component, status, &root)?;
                    save_json(Path::new(output), &patch)
                }
                "assemble" => {
                    let results_dir = opts
                        .get("--results")
                        .ok_or_else(|| "Missing --results directory.".to_owned())?;
                    let selection = opts.get("--selection").map(String::as_str);
                    if selection.is_some_and(|s| s != "first") {
                        return Err("Invalid --selection value.".to_owned());
                    }
                    let first_only = selection == Some("first");
                    let results = results_in(Path::new(results_dir))?;
                    let (accepted, names) =
                        assemble_candidates(&plan, &results, first_only, &root, &StdCommandRunner)?;
                    if let Ok(gh_out) = env::var("GITHUB_OUTPUT")
                        && !gh_out.is_empty()
                    {
                        append_env_file(
                            Path::new(&gh_out),
                            &format!("changed={}\n", !names.is_empty()),
                        )?;
                    }
                    if let Ok(summary_path) = env::var("GITHUB_STEP_SUMMARY")
                        && !summary_path.is_empty()
                    {
                        let mut skipped = plan.held.clone();
                        for item in &plan.components {
                            if !accepted.contains(&item.id) {
                                skipped.push(json!({
                                    "component": item.label,
                                    "reason": if first_only {
                                        "not_selected_for_isolated_fallback"
                                    } else {
                                        "candidate_checks_did_not_pass_or_no_change"
                                    }
                                }));
                            }
                        }
                        let prefix = if first_only {
                            ". Isolated fallback selection: "
                        } else {
                            ". Accepted combination: "
                        };
                        let summary = format!(
                            "Daily stable candidates: {}{prefix}{}. Held/failed/unselected components: {}\n",
                            plan.components.len(),
                            accepted.len(),
                            Value::Array(skipped)
                        );
                        append_env_file(Path::new(&summary_path), &summary)?;
                    }
                    Ok(())
                }
                _ => unreachable!(),
            }
        }
        "promote" => {
            let [file_os] = rest else {
                return Err("Expected promote <patch-file>.".to_owned());
            };
            let raw = fs::read_to_string(Path::new(file_os)).map_err(|_| {
                "Daily promotion or signature probe did not pass; private response withheld."
                    .to_owned()
            })?;
            let patch: CandidatePatch = serde_json::from_str(&raw).map_err(|_| {
                "Daily promotion or signature probe did not pass; private response withheld."
                    .to_owned()
            })?;
            let api = super::promote::ReqwestGitHubApi::from_env().map_err(|_| {
                "Daily promotion or signature probe did not pass; private response withheld."
                    .to_owned()
            })?;
            let result = super::promote::promote(&patch, &root, &api, &proof_env)
                .await
                .map_err(|_| {
                    "Daily promotion or signature probe did not pass; private response withheld."
                        .to_owned()
                })?;
            let line = serde_json::to_string(&result).map_err(|e| e.to_string())?;
            println!("{line}");
            if let Ok(summary) = env::var("GITHUB_STEP_SUMMARY")
                && !summary.is_empty()
            {
                append_env_file(Path::new(&summary), &format!("{line}\n"))?;
            }
            Ok(())
        }
        "signature-probe" => {
            if !rest.is_empty() {
                return Err("signature-probe takes no extra arguments.".to_owned());
            }
            let api = super::promote::ReqwestGitHubApi::from_env().map_err(|_| {
                "Daily promotion or signature probe did not pass; private response withheld."
                    .to_owned()
            })?;
            let result = super::promote::signature_probe(&api).await.map_err(|_| {
                "Daily promotion or signature probe did not pass; private response withheld."
                    .to_owned()
            })?;
            let line = serde_json::to_string(&result).map_err(|e| e.to_string())?;
            println!("{line}");
            if let Ok(summary) = env::var("GITHUB_STEP_SUMMARY")
                && !summary.is_empty()
            {
                append_env_file(Path::new(&summary), &format!("{line}\n"))?;
            }
            Ok(())
        }
        "probe" => super::probe::cli(rest).await,
        "candidate-check" => super::candidate_check::cli(rest).await,
        _ => Err("Unknown maintenance operation.".to_owned()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    pub(crate) struct TestFixture {
        pub(crate) dir: tempfile::TempDir,
        pub(crate) base: String,
    }

    impl TestFixture {
        pub(crate) fn root(&self) -> &Path {
            self.dir.path()
        }
    }

    fn git_fixture(root: &Path, args: &[&str]) -> String {
        run_command_stdout(root, "git", args).expect("git fixture command")
    }

    pub(crate) fn create_maintenance_fixture() -> TestFixture {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let backend_compose = "\
services:
  auth:
    image: supabase/gotrue:v2.170.0@sha256:0000000000000000000000000000000000000000000000000000000000000001
  rest:
    image: postgrest/postgrest:v12.2.3@sha256:0000000000000000000000000000000000000000000000000000000000000002
  realtime:
    image: supabase/realtime:v2.34.0@sha256:0000000000000000000000000000000000000000000000000000000000000003
  storage:
    image: supabase/storage-api:v1.11.0@sha256:0000000000000000000000000000000000000000000000000000000000000004
  functions:
    image: supabase/edge-runtime:v1.67.0@sha256:0000000000000000000000000000000000000000000000000000000000000005
  api-gw:
    image: envoyproxy/envoy:v1.31.0@sha256:0000000000000000000000000000000000000000000000000000000000000006
  mailpit:
    image: axllent/mailpit:v1.21.0@sha256:0000000000000000000000000000000000000000000000000000000000000007
  db:
    image: supabase/postgres:17.12.0.000@sha256:0000000000000000000000000000000000000000000000000000000000000008
";
        let web_compose = "\
services:
  web:
    image: caddy:2.8.4-alpine@sha256:0000000000000000000000000000000000000000000000000000000000000009
";
        for (rel, content) in [
            (BACKEND_COMPOSE, backend_compose),
            (WEB_COMPOSE, web_compose),
            (
                JOSE_SOURCE,
                "import * as jose from \"jsr:@panva/jose@6\";\n",
            ),
            (
                FILE_TYPE_SOURCE,
                "import { fileTypeFromBuffer } from \"npm:file-type@19.6.0\";\n",
            ),
            (NODE_VERSION, "26.13.1\n"),
            ("README.md", "Fixture\n"),
        ] {
            let p = root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, content).unwrap();
        }
        for sdk in SDK_FILES {
            let p = root.join(sdk);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(
                p,
                "import { createClient } from \"npm:@supabase/supabase-js@2.49.1\";\n",
            )
            .unwrap();
        }
        fs::write(
            root.join("package.json"),
            serde_json::to_string_pretty(&json!({
                "name": "fictional-maintenance-fixture",
                "version": "1.0.0",
                "dependencies": {
                    "react": "1.0.0",
                    "@supabase/supabase-js": "2.49.1",
                },
                "devDependencies": {
                    "typescript": "1.0.0",
                    "file-type": "19.6.0",
                },
                "overrides": {},
            }))
            .unwrap()
                + "\n",
        )
        .unwrap();
        fs::write(
            root.join("package-lock.json"),
            serde_json::to_string(&json!({
                "name": "fictional-maintenance-fixture",
                "lockfileVersion": 3,
                "packages": {},
            }))
            .unwrap()
                + "\n",
        )
        .unwrap();
        git_fixture(root, &["init", "--quiet"]);
        git_fixture(root, &["add", "."]);
        git_fixture(
            root,
            &[
                "-c",
                "commit.gpgsign=false",
                "-c",
                "user.name=Maintenance Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "commit",
                "--quiet",
                "-m",
                "fixture",
            ],
        );
        let base = git_fixture(root, &["rev-parse", "HEAD"]);
        TestFixture { dir, base }
    }

    pub(crate) fn image_plan(context: &TestFixture) -> MaintenancePlan {
        let text = fs::read_to_string(context.root().join(BACKEND_COMPOSE)).unwrap();
        let from = compose_images(&text).unwrap().get("rest").unwrap().clone();
        MaintenancePlan {
            schema_version: 1,
            repository: REPOSITORY.to_owned(),
            base_commit: context.base.clone(),
            checked_at: None,
            components: vec![PlanComponent {
                id: "docker-rest".to_owned(),
                kind: "image".to_owned(),
                label: Some("rest".to_owned()),
                requires_live_data_preflight: None,
                changes: vec![ComponentChange::Image {
                    file: BACKEND_COMPOSE.to_owned(),
                    service: "rest".to_owned(),
                    from,
                    to: format!("postgrest/postgrest:v16.5@sha256:{}", "a".repeat(64)),
                }],
            }],
            held: Vec::new(),
            observations: Vec::new(),
        }
    }

    struct MockMetadata<F>(F);
    impl<F> MetadataClient for MockMetadata<F>
    where
        F: Fn(&str) -> Result<Value, String> + Send + Sync,
    {
        async fn fetch_json(
            &self,
            url: &str,
            _github: bool,
            _limit: usize,
        ) -> Result<Value, String> {
            (self.0)(url)
        }
    }

    struct RecordingRunner {
        calls: Arc<Mutex<Vec<(String, Vec<String>)>>>,
    }
    impl CommandRunner for RecordingRunner {
        fn run(&self, _root: &Path, executable: &str, args: &[&str]) -> Result<String, String> {
            self.calls.lock().unwrap().push((
                executable.to_owned(),
                args.iter().map(|s| (*s).to_owned()).collect(),
            ));
            Ok(String::new())
        }
    }

    #[test]
    fn stable_versions_and_ecosystem_grouping_reject_prereleases_and_coordinate_peers() {
        assert!(stable_version("17.12.0.000"));
        assert!(stable_version("16.5"));
        assert!(!stable_version("2.0.0-beta.1"));
        assert!(!stable_version("latest"));
        assert_eq!(
            package_group("@fullcalendar/core"),
            package_group("@fullcalendar/react")
        );
        assert_eq!(package_group("react"), package_group("@types/react-dom"));
        assert_eq!(
            package_group("vitest"),
            package_group("@vitest/coverage-v8")
        );
    }

    #[tokio::test]
    async fn discovery_upgrades_test_runner_and_coverage_provider_together() {
        let context = create_maintenance_fixture();
        let pkg_path = context.root().join("package.json");
        let mut pkg: Value = serde_json::from_str(&fs::read_to_string(&pkg_path).unwrap()).unwrap();
        pkg["devDependencies"]["vitest"] = json!("5.0.0");
        pkg["devDependencies"]["@vitest/coverage-v8"] = json!("5.0.0");
        fs::write(&pkg_path, serde_json::to_string(&pkg).unwrap()).unwrap();

        let metadata = MockMetadata(|url: &str| {
            let parsed = reqwest::Url::parse(url).map_err(|e| e.to_string())?;
            if parsed.host_str() != Some("registry.npmjs.org") {
                return Err("Unrelated upstream is unavailable in this fixture.".to_owned());
            }
            let encoded = parsed
                .path_segments()
                .and_then(|mut s| s.nth_back(1))
                .unwrap_or("");
            let name = encoded.replace("%2F", "/").replace("%40", "@");
            let version = if name == "vitest" || name == "@vitest/coverage-v8" {
                "5.1.0".to_owned()
            } else {
                pkg["dependencies"]
                    .get(&name)
                    .or_else(|| pkg["devDependencies"].get(&name))
                    .and_then(Value::as_str)
                    .unwrap_or("1.0.0")
                    .to_owned()
            };
            Ok(json!({ "name": name, "version": version }))
        });
        let plan = discover(context.root(), &metadata).await.unwrap();
        let npm: Vec<_> = plan
            .components
            .iter()
            .filter(|entry| entry.kind == "npm")
            .collect();
        assert_eq!(npm.len(), 1);
        assert_eq!(npm[0].changes.len(), 2);
        assert!(!plan.held.is_empty());
    }

    #[tokio::test]
    async fn daily_discovery_selects_independent_stable_majors_and_pg17_only() {
        let context = create_maintenance_fixture();
        let mut images =
            compose_images(&fs::read_to_string(context.root().join(BACKEND_COMPOSE)).unwrap())
                .unwrap();
        images.extend(
            compose_images(&fs::read_to_string(context.root().join(WEB_COMPOSE)).unwrap()).unwrap(),
        );

        let metadata = MockMetadata(|url: &str| {
            if url == "https://nodejs.org/dist/index.json" {
                return Ok(json!([
                    { "version": "v99.0.0-alpha.1" },
                    { "version": "v27.0.0" },
                    { "version": "v26.13.1" }
                ]));
            }
            if url == "https://jsr.io/@panva/jose/meta.json" {
                return Ok(json!({ "latest": "6.2.17", "versions": { "6.2.17": {} } }));
            }
            if url.starts_with("https://registry.npmjs.org/") {
                let parsed = reqwest::Url::parse(url).unwrap();
                let encoded = parsed.path_segments().unwrap().nth_back(1).unwrap();
                let name = encoded.replace("%2F", "/").replace("%40", "@");
                let version = if name == "typescript" {
                    "2.0.0"
                } else if name == "@supabase/supabase-js" {
                    "2.49.1"
                } else if name == "file-type" {
                    "19.6.0"
                } else {
                    "1.0.0"
                };
                return Ok(json!({ "name": name, "version": version }));
            }
            if url.ends_with("supabase/postgres/releases?per_page=100") {
                return Ok(json!([
                    { "tag_name": "17.99.0.000-cli" },
                    { "tag_name": "18.1.0.000", "html_url": "https://github.com/supabase/postgres/releases/tag/18.1.0.000" },
                    { "tag_name": "17.13.0.000", "html_url": "https://github.com/supabase/postgres/releases/tag/17.13.0.000" }
                ]));
            }
            if url.contains("supabase/postgres/tags/") {
                return Ok(json!({ "digest": format!("sha256:{}", "f".repeat(64)) }));
            }
            if url.ends_with("/releases/latest") {
                let p = IMAGE_POLICIES
                    .iter()
                    .find(|item| url.contains(&format!("/repos/{}/", item.release)))
                    .unwrap();
                return Ok(json!({
                    "tag_name": format!("{}2.0.0", p.prefix),
                    "html_url": format!("https://github.com/{}/releases/tag/2.0.0", p.release)
                }));
            }
            let p = IMAGE_POLICIES
                .iter()
                .find(|item| url.contains(&format!("/repositories/{}/tags/", item.image)))
                .unwrap();
            let current_digest = images[p.service].split('@').nth(1).unwrap();
            let digest = if p.service == "rest" {
                format!("sha256:{}", "a".repeat(64))
            } else {
                current_digest.to_owned()
            };
            Ok(json!({
                "digest": digest,
                "images": [{ "os": "linux", "architecture": "amd64", "digest": digest }]
            }))
        });

        let plan = discover(context.root(), &metadata).await.unwrap();
        validate_plan(&plan).unwrap();
        assert!(plan.components.iter().any(|c| c.kind == "npm"));
        assert!(plan.components.iter().any(|c| c.id == "docker-rest"));
        let pg = plan
            .components
            .iter()
            .find(|c| c.id == "docker-db")
            .unwrap();
        assert_eq!(pg.requires_live_data_preflight, Some(true));
        assert!(
            matches!(&pg.changes[0], ComponentChange::Image { to, .. } if to.contains("17.13.0.000"))
        );
        assert!(plan.components.iter().any(|c| c.id == "jsr-jose"));
        let node = plan
            .components
            .iter()
            .find(|c| c.id == "node-build")
            .unwrap();
        assert!(matches!(&node.changes[0], ComponentChange::Node { to, .. } if to == "27.0.0"));
        assert!(
            plan.held
                .iter()
                .any(|h| h["component"] == "docker:db-major")
        );
    }

    #[test]
    fn node_compiler_updates_and_export_candidate() {
        let context = create_maintenance_fixture();
        let plan = MaintenancePlan {
            schema_version: 1,
            repository: REPOSITORY.to_owned(),
            base_commit: context.base.clone(),
            checked_at: None,
            components: vec![PlanComponent {
                id: "node-build".to_owned(),
                kind: "node".to_owned(),
                label: None,
                requires_live_data_preflight: None,
                changes: vec![ComponentChange::Node {
                    file: NODE_VERSION.to_owned(),
                    from: "26.13.1".to_owned(),
                    to: "27.0.0".to_owned(),
                }],
            }],
            held: Vec::new(),
            observations: Vec::new(),
        };
        let runner = RecordingRunner {
            calls: Arc::new(Mutex::new(Vec::new())),
        };
        let changed = apply_plan(&plan, &["node-build"], context.root(), &runner).unwrap();
        assert_eq!(changed, vec![NODE_VERSION]);
        let patch = export_candidate(&plan, "combined", "passed", context.root()).unwrap();
        assert_eq!(patch.files.len(), 1);
        assert_eq!(patch.files[0].path, NODE_VERSION);
        assert!(runner.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn npm_candidates_keep_sdk_and_file_type_imports_aligned() {
        let context = create_maintenance_fixture();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let runner = RecordingRunner {
            calls: Arc::clone(&calls),
        };
        let plan = MaintenancePlan {
            schema_version: 1,
            repository: REPOSITORY.to_owned(),
            base_commit: context.base.clone(),
            checked_at: None,
            components: vec![
                PlanComponent {
                    id: "npm-import-pins".to_owned(),
                    kind: "npm".to_owned(),
                    label: None,
                    requires_live_data_preflight: None,
                    changes: vec![
                        ComponentChange::Npm {
                            section: "dependencies".to_owned(),
                            name: "@supabase/supabase-js".to_owned(),
                            from: "2.49.1".to_owned(),
                            to: "999.0.0".to_owned(),
                        },
                        ComponentChange::Npm {
                            section: "devDependencies".to_owned(),
                            name: "file-type".to_owned(),
                            from: "19.6.0".to_owned(),
                            to: "999.0.0".to_owned(),
                        },
                    ],
                },
                PlanComponent {
                    id: "jsr-jose".to_owned(),
                    kind: "jsr".to_owned(),
                    label: None,
                    requires_live_data_preflight: None,
                    changes: vec![ComponentChange::Jsr {
                        file: JOSE_SOURCE.to_owned(),
                        from: "6".to_owned(),
                        to: "6.2.17".to_owned(),
                    }],
                },
            ],
            held: Vec::new(),
            observations: Vec::new(),
        };
        let changed = apply_plan(
            &plan,
            &["npm-import-pins", "jsr-jose"],
            context.root(),
            &runner,
        )
        .unwrap();
        assert!(changed.contains(&"package.json".to_owned()));
        let recorded = calls.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0, "npm");
        assert!(recorded[0].1.iter().any(|a| a == "--ignore-scripts"));
        assert!(!recorded[0].1.iter().any(|a| a == "--force"));
        for file in SDK_FILES {
            assert!(
                fs::read_to_string(context.root().join(file))
                    .unwrap()
                    .contains("npm:@supabase/supabase-js@999.0.0")
            );
        }
        assert!(
            fs::read_to_string(context.root().join(FILE_TYPE_SOURCE))
                .unwrap()
                .contains("npm:file-type@999.0.0")
        );
        assert!(
            fs::read_to_string(context.root().join(JOSE_SOURCE))
                .unwrap()
                .contains("jsr:@panva/jose@6.2.17")
        );
    }

    #[test]
    fn fallback_ignores_failed_stale_and_unchanged_results() {
        let context = create_maintenance_fixture();
        let mut plan = image_plan(&context);
        plan.components.insert(
            0,
            PlanComponent {
                id: "npm-lock".to_owned(),
                kind: "lock".to_owned(),
                label: Some("unchanged lockfile".to_owned()),
                requires_live_data_preflight: None,
                changes: Vec::new(),
            },
        );
        let mk = |component: &str, status: &str, files: Vec<Value>, base: &str| ComponentResult {
            schema_version: 1,
            repository: plan.repository.clone(),
            base_commit: base.to_owned(),
            component: component.to_owned(),
            status: status.to_owned(),
            files,
        };
        let failed = mk("docker-rest", "failed", vec![json!({})], &plan.base_commit);
        let stale = mk("docker-rest", "passed", vec![json!({})], &"c".repeat(40));
        let no_change = mk("npm-lock", "passed", vec![], &plan.base_commit);
        assert_eq!(
            passed_components(&plan, &[failed, stale, no_change.clone()], true).unwrap(),
            Vec::<String>::new()
        );
        let ok = mk("docker-rest", "passed", vec![json!({})], &plan.base_commit);
        assert_eq!(
            passed_components(&plan, &[ok, no_change], true).unwrap(),
            vec!["docker-rest"]
        );
        let empty = MaintenancePlan {
            components: Vec::new(),
            ..plan
        };
        assert_eq!(
            passed_components(&empty, &[], false).unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn failed_combination_reapplies_first_passed_component_deterministically() {
        let context = create_maintenance_fixture();
        let mut plan = image_plan(&context);
        let baseline = fs::read_to_string(context.root().join(BACKEND_COMPOSE)).unwrap();
        let old_storage = compose_images(&baseline)
            .unwrap()
            .get("storage")
            .unwrap()
            .clone();
        let new_storage = format!("supabase/storage-api:v1.95.0@sha256:{}", "b".repeat(64));
        plan.components.push(PlanComponent {
            id: "docker-storage".to_owned(),
            kind: "image".to_owned(),
            label: Some("storage".to_owned()),
            requires_live_data_preflight: None,
            changes: vec![ComponentChange::Image {
                file: BACKEND_COMPOSE.to_owned(),
                service: "storage".to_owned(),
                from: old_storage.clone(),
                to: new_storage,
            }],
        });
        let runner = RecordingRunner {
            calls: Arc::new(Mutex::new(Vec::new())),
        };
        apply_plan(&plan, &["docker-rest"], context.root(), &runner).unwrap();
        let rest_patch = export_candidate(&plan, "docker-rest", "passed", context.root()).unwrap();
        fs::write(context.root().join(BACKEND_COMPOSE), &baseline).unwrap();
        apply_plan(&plan, &["docker-storage"], context.root(), &runner).unwrap();
        let storage_patch =
            export_candidate(&plan, "docker-storage", "passed", context.root()).unwrap();
        fs::write(context.root().join(BACKEND_COMPOSE), &baseline).unwrap();

        let to_res = |p: &CandidatePatch| ComponentResult {
            schema_version: p.schema_version,
            repository: p.repository.clone(),
            base_commit: p.base_commit.clone(),
            component: p.component.clone(),
            status: p.status.clone(),
            files: p
                .files
                .iter()
                .map(|f| serde_json::to_value(f).unwrap())
                .collect(),
        };
        let (accepted, names) = assemble_candidates(
            &plan,
            &[to_res(&storage_patch), to_res(&rest_patch)],
            true,
            context.root(),
            &runner,
        )
        .unwrap();
        assert_eq!(accepted, vec!["docker-rest"]);
        assert_eq!(names, vec![BACKEND_COMPOSE]);
        let applied =
            compose_images(&fs::read_to_string(context.root().join(BACKEND_COMPOSE)).unwrap())
                .unwrap();
        assert_eq!(applied.get("storage"), Some(&old_storage));
    }

    #[test]
    fn verifier_policy_rejects_tokens_and_invalid_storage_mode() {
        let env = ProofEnvironment {
            verifier_override: None,
            gh_token_present: true,
            portal_rust_storage_only: None,
            portal_kvm_baseline: None,
        };
        let err = proof_verifier_path(Path::new("."), &env).unwrap_err();
        assert!(err.contains("isolated prebuilt"));
        assert!(storage_only_mode_with(Some("2")).is_err());
        assert!(require_replay_mode_with(Some("1")).is_err());
        assert!(require_replay_mode_with(Some("0")).is_ok());
    }

    #[test]
    fn validate_plan_rejects_pg18_major_update() {
        let context = create_maintenance_fixture();
        let from =
            compose_images(&fs::read_to_string(context.root().join(BACKEND_COMPOSE)).unwrap())
                .unwrap()
                .get("db")
                .unwrap()
                .clone();
        let to = format!("supabase/postgres:18.0.0.000@sha256:{}", "f".repeat(64));
        let invalid = MaintenancePlan {
            schema_version: 1,
            repository: REPOSITORY.to_owned(),
            base_commit: context.base,
            checked_at: None,
            components: vec![PlanComponent {
                id: "docker-db".to_owned(),
                kind: "image".to_owned(),
                label: None,
                requires_live_data_preflight: Some(true),
                changes: vec![ComponentChange::Image {
                    file: BACKEND_COMPOSE.to_owned(),
                    service: "db".to_owned(),
                    from,
                    to,
                }],
            }],
            held: Vec::new(),
            observations: Vec::new(),
        };
        assert!(validate_plan(&invalid).unwrap_err().contains("same-major"));
    }
}
