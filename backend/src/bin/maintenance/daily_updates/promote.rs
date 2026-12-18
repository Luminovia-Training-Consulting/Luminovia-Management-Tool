//! Publish tested allowlisted maintenance changes as signed, deterministic PRs.
//! Native review/CI rules govern the final merge; no direct main write is used.
//! Verify the tested base and remote contents before resuming a partial publication.

use super::{
    ALLOWED_FILE_COUNT, API_BASE, CandidatePatch, FILE_TYPE_SOURCE, IMAGE_POLICIES, JOSE_SOURCE,
    NODE_VERSION, PG_POLICY, PG_PROOF, REPOSITORY, SDK_FILES, compare_versions, compose_images,
    has_exact_import, is_allowed_file, is_pg17_pin, is_semver_3, is_sha40_lower,
    percent_encode_component,
    probe::random_uuid_v4,
    runner::{
        ProofEnvironment, assert_pg_inventory, run_command_bytes, run_command_stdout,
        validate_pg_proof,
    },
    stable_version,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use luminovia_backend::hex::sha256_hex;
use serde::Serialize;
use serde_json::{Value, json};
use sha1::{Digest as _, Sha1};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    env,
    future::Future,
    path::Path,
    time::Duration,
};

const MAINTENANCE_LABELS: [&str; 3] = ["type:dependencies", "area:devops", "risk:high"];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DigestFileEntry<'a> {
    path: &'a str,
    base_sha256: &'a Option<String>,
    sha256: &'a str,
}

#[derive(Serialize)]
struct PromotionDigestPayload<'a> {
    base: &'a str,
    files: Vec<DigestFileEntry<'a>>,
}

fn normalize_compose_pins(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (idx, raw) in text.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if line.starts_with("    image:") {
            out.push_str("    image: VERIFIED_PIN");
        } else {
            out.push_str(line);
        }
    }
    out
}

fn find_sdk_pins<'a>(text: &'a str, path: &str) -> Vec<&'a str> {
    let prefix = if path == JOSE_SOURCE {
        "jsr:@panva/jose@"
    } else if path == FILE_TYPE_SOURCE {
        "npm:file-type@"
    } else {
        "npm:@supabase/supabase-js@"
    };
    let mut matches = Vec::new();
    let mut offset = 0usize;
    while let Some(pos) = text[offset..].find(prefix) {
        let start = offset + pos;
        let ver_start = start + prefix.len();
        let rest = &text[ver_start..];
        let end_rel = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(rest.len());
        let ver = &rest[..end_rel];
        let valid = if path == JOSE_SOURCE {
            super::is_1_to_3_part_version(ver)
        } else {
            is_semver_3(ver)
        };
        if valid {
            matches.push(&text[start..ver_start + end_rel]);
            offset = ver_start + end_rel;
        } else {
            offset = ver_start;
        }
    }
    matches
}

/// Limit one candidate diff to allowed files and their permitted update values.
pub(crate) fn validate_file_change(
    path: &str,
    before: &str,
    after: &str,
    allow_pg_candidate: bool,
    proof_env: &ProofEnvironment,
) -> Result<(), String> {
    if !is_allowed_file(path) {
        return Err("File path is outside the maintenance allowlist.".to_owned());
    }
    if path == NODE_VERSION {
        let after_trimmed = after.strip_suffix('\n').unwrap_or("");
        let before_trimmed = before.strip_suffix('\n').unwrap_or("");
        if !after.ends_with('\n')
            || !before.ends_with('\n')
            || !is_semver_3(after_trimmed)
            || !is_semver_3(before_trimmed)
            || compare_versions(after_trimmed, before_trimmed) == Ordering::Less
        {
            return Err(
                "Node build compiler must be an exact stable version without downgrade.".to_owned(),
            );
        }
        return Ok(());
    }
    if path == PG_PROOF {
        let proof: Value = serde_json::from_str(after)
            .map_err(|_| "Invalid PostgreSQL candidate proof JSON.".to_owned())?;
        return validate_pg_proof(&proof, proof_env);
    }
    if path == "package.json" {
        let mut old: Value =
            serde_json::from_str(before).map_err(|_| "Invalid base package.json".to_owned())?;
        let mut next: Value =
            serde_json::from_str(after).map_err(|_| "Invalid candidate package.json".to_owned())?;
        let old_obj = old
            .as_object_mut()
            .ok_or_else(|| "Base package.json must be an object".to_owned())?;
        let next_obj = next
            .as_object_mut()
            .ok_or_else(|| "Candidate package.json must be an object".to_owned())?;
        for section in ["dependencies", "devDependencies", "overrides"] {
            let old_sec = old_obj.remove(section);
            let next_sec = next_obj.remove(section);
            let old_map = old_sec.as_ref().and_then(Value::as_object);
            let next_map = next_sec.as_ref().and_then(Value::as_object);
            let mut old_keys: Vec<&str> = old_map
                .map(|m| m.keys().map(String::as_str).collect())
                .unwrap_or_default();
            let mut next_keys: Vec<&str> = next_map
                .map(|m| m.keys().map(String::as_str).collect())
                .unwrap_or_default();
            old_keys.sort_unstable();
            next_keys.sort_unstable();
            if next_keys != old_keys {
                return Err("Maintenance cannot add/remove packages.".to_owned());
            }
            if let (Some(n_map), Some(o_map)) = (next_map, old_map) {
                for (name, val) in n_map {
                    let version = val.as_str().filter(|v| stable_version(v)).ok_or_else(|| {
                        "Only exact stable npm versions may be promoted.".to_owned()
                    })?;
                    let old_version = o_map
                        .get(name)
                        .and_then(Value::as_str)
                        .ok_or_else(|| "Missing base npm version.".to_owned())?;
                    if compare_versions(version, old_version) == Ordering::Less {
                        return Err("Maintenance cannot downgrade an npm dependency.".to_owned());
                    }
                }
            }
        }
        if next_obj != old_obj {
            return Err(
                "Maintenance cannot change npm scripts or project configuration.".to_owned(),
            );
        }
        return Ok(());
    }
    if path == "package-lock.json" {
        let old: Value = serde_json::from_str(before)
            .map_err(|_| "Invalid base package-lock.json".to_owned())?;
        let next: Value = serde_json::from_str(after)
            .map_err(|_| "Invalid candidate package-lock.json".to_owned())?;
        if next.get("name") != old.get("name")
            || next.get("lockfileVersion") != old.get("lockfileVersion")
        {
            return Err("Maintenance cannot change package-lock header.".to_owned());
        }
        let packages = next
            .get("packages")
            .and_then(Value::as_object)
            .ok_or_else(|| "Missing lockfile packages map.".to_owned())?;
        if packages.len() >= 10_000 {
            return Err("Lockfile package count exceeds bound.".to_owned());
        }
        for item in packages.values() {
            if let Some(resolved) = item.get("resolved") {
                let valid = resolved
                    .as_str()
                    .is_some_and(|s| s.starts_with("https://registry.npmjs.org/"));
                if !valid {
                    return Err(
                        "Lockfile dependencies must use the official npm registry.".to_owned()
                    );
                }
            }
        }
        return Ok(());
    }
    if path.ends_with("/compose.yml") {
        if normalize_compose_pins(after) != normalize_compose_pins(before) {
            return Err("Maintenance may only change Compose image pins.".to_owned());
        }
        let old = compose_images(before)?;
        let next = compose_images(after)?;
        let old_keys: Vec<&String> = old.keys().collect();
        let next_keys: Vec<&String> = next.keys().collect();
        if old_keys != next_keys {
            return Err("Maintenance cannot add or remove Compose services.".to_owned());
        }
        for (service, pin) in &next {
            if old.get(service) == Some(pin) {
                continue;
            }
            let policy = if service == "db" && allow_pg_candidate {
                Some(PG_POLICY)
            } else {
                IMAGE_POLICIES
                    .iter()
                    .copied()
                    .find(|item| item.service == service && item.file == path)
            };
            let Some(policy) = policy else {
                return Err("PostgreSQL needs its separate genuine restore gate.".to_owned());
            };
            if service == "db" && (!allow_pg_candidate || !is_pg17_pin(pin)) {
                return Err("PostgreSQL needs its separate genuine restore gate.".to_owned());
            }
            let publisher = if policy.image == "library/caddy" {
                "caddy"
            } else {
                policy.image
            };
            if !pin.starts_with(&format!("{publisher}:")) {
                return Err("Runtime image publisher changed.".to_owned());
            }
        }
        return Ok(());
    }

    let before_pins = find_sdk_pins(before, path);
    let after_pins = find_sdk_pins(after, path);
    if after_pins.len() != 1 || before_pins.len() != 1 {
        return Err("Expected exactly one SDK pin in file.".to_owned());
    }
    if path == JOSE_SOURCE {
        let from = before_pins[0].rsplit('@').next().unwrap_or("");
        let to = after_pins[0].rsplit('@').next().unwrap_or("");
        if !stable_version(to) || compare_versions(to, from) == Ordering::Less {
            return Err("Router JSR pin must be exact stable and cannot downgrade.".to_owned());
        }
    }
    let norm_before = before.replacen(before_pins[0], "VERIFIED_SDK_PIN", 1);
    let norm_after = after.replacen(after_pins[0], "VERIFIED_SDK_PIN", 1);
    if norm_after != norm_before {
        return Err("Maintenance may only change the Edge SDK version.".to_owned());
    }
    Ok(())
}

/// Validate the source base, candidate structure and every change before writing to GitHub.
pub(crate) fn validate_patch(
    patch: &CandidatePatch,
    root: &Path,
    proof_env: &ProofEnvironment,
) -> Result<(), String> {
    if patch.schema_version != 1
        || patch.repository != REPOSITORY
        || patch.component != "combined"
        || patch.status != "passed"
        || !is_sha40_lower(&patch.base_commit)
    {
        return Err("Invalid candidate patch metadata.".to_owned());
    }
    if patch.files.is_empty() || patch.files.len() > ALLOWED_FILE_COUNT {
        return Err("Invalid candidate patch file count.".to_owned());
    }
    let mut seen = BTreeSet::new();
    let mut before_files: BTreeMap<String, String> = BTreeMap::new();
    let mut after_files: BTreeMap<String, String> = BTreeMap::new();
    let has_pg_proof = patch.files.iter().any(|item| item.path == PG_PROOF);

    for item in &patch.files {
        if !is_allowed_file(&item.path) || !seen.insert(item.path.as_str()) {
            return Err("Duplicate or disallowed candidate patch path.".to_owned());
        }
        if item.contents.len() > 12 * 1024 * 1024 {
            return Err("Candidate patch file contents exceed limit.".to_owned());
        }
        let bytes = STANDARD
            .decode(&item.contents)
            .map_err(|_| "Candidate patch contents are not valid base64.".to_owned())?;
        if STANDARD.encode(&bytes) != item.contents {
            return Err("Candidate patch base64 is not canonical.".to_owned());
        }
        if sha256_hex(&bytes) != item.sha256 {
            return Err("Candidate patch file sha256 mismatch.".to_owned());
        }
        let spec = format!("{}:{}", patch.base_commit, item.path);
        let before = match run_command_bytes(root, "git", &["show", &spec]) {
            Ok(raw) => Some(raw),
            Err(_) => {
                if item.path != PG_PROOF || item.base_sha256.is_some() {
                    return Err("Only a genuine PG proof may be a new file.".to_owned());
                }
                None
            }
        };
        let actual_base_sha = before.as_deref().map(sha256_hex);
        if actual_base_sha != item.base_sha256 {
            return Err("Patch source differs from tested base.".to_owned());
        }
        let before_str = before
            .as_deref()
            .map(|b| std::str::from_utf8(b).map_err(|_| "Invalid UTF-8 in base file.".to_owned()))
            .transpose()?
            .unwrap_or("")
            .to_owned();
        let after_str = std::str::from_utf8(&bytes)
            .map_err(|_| "Invalid UTF-8 in candidate file.".to_owned())?
            .to_owned();
        validate_file_change(&item.path, &before_str, &after_str, has_pg_proof, proof_env)?;
        before_files.insert(item.path.clone(), before_str);
        after_files.insert(item.path.clone(), after_str);
    }

    let backend = "deploy/hostinger/selfhost/compose.yml";
    let old_db = before_files
        .get(backend)
        .map(|s| compose_images(s))
        .transpose()?
        .and_then(|m| m.get("db").cloned());
    let new_db = after_files
        .get(backend)
        .map(|s| compose_images(s))
        .transpose()?
        .and_then(|m| m.get("db").cloned());
    if old_db != new_db || has_pg_proof {
        let (Some(old_pin), Some(new_pin)) = (&old_db, &new_db) else {
            return Err(
                "A PostgreSQL image change and its fresh retained-data proof must be promoted together."
                    .to_owned(),
            );
        };
        if old_pin == new_pin || !has_pg_proof {
            return Err(
                "A PostgreSQL image change and its fresh retained-data proof must be promoted together."
                    .to_owned(),
            );
        }
        let proof_raw = after_files
            .get(PG_PROOF)
            .ok_or_else(|| "Missing PG proof contents.".to_owned())?;
        let proof: Value =
            serde_json::from_str(proof_raw).map_err(|_| "Invalid PG proof JSON.".to_owned())?;
        if proof.get("sourceImage").and_then(Value::as_str) != Some(old_pin.as_str())
            || proof.get("targetImage").and_then(Value::as_str) != Some(new_pin.as_str())
            || proof.get("sourceCommit").and_then(Value::as_str) != Some(patch.base_commit.as_str())
        {
            return Err("PostgreSQL proof does not bind source/target/commit.".to_owned());
        }
        assert_pg_inventory(&proof, root, proof_env)?;
    }

    let touches_sdk = patch.files.iter().any(|item| {
        item.path == "package.json"
            || SDK_FILES.contains(&item.path.as_str())
            || item.path == FILE_TYPE_SOURCE
    });
    if touches_sdk {
        let content = |path: &str| -> Result<String, String> {
            if let Some(after) = after_files.get(path) {
                return Ok(after.clone());
            }
            let spec = format!("{}:{path}", patch.base_commit);
            run_command_stdout(root, "git", &["show", &spec])
        };
        let pkg: Value = serde_json::from_str(&content("package.json")?)
            .map_err(|_| "Invalid package.json in alignment check.".to_owned())?;
        let sdk_ver = pkg["dependencies"]["@supabase/supabase-js"]
            .as_str()
            .ok_or_else(|| "Missing @supabase/supabase-js version.".to_owned())?;
        let expected_sdk = format!("npm:@supabase/supabase-js@{sdk_ver}");
        for file in SDK_FILES {
            if !has_exact_import(&content(file)?, &expected_sdk) {
                return Err("Edge and frontend SDK pins differ.".to_owned());
            }
        }
        let file_type_ver = pkg["devDependencies"]["file-type"]
            .as_str()
            .ok_or_else(|| "Missing file-type version.".to_owned())?;
        let expected_ft = format!("npm:file-type@{file_type_ver}");
        if !has_exact_import(&content(FILE_TYPE_SOURCE)?, &expected_ft) {
            return Err("Edge and tested file-type pins differ.".to_owned());
        }
    }

    Ok(())
}

/// Match GitHub's Git blob ID for already validated base64 bytes. SHA-1 is
/// required by this repository's Git object format; this is not a password or
/// authenticity primitive. Parent/signature checks separately bind the commit.
pub(crate) fn git_blob_sha(base64_contents: &str) -> Result<String, String> {
    let bytes = STANDARD
        .decode(base64_contents)
        .map_err(|_| "Invalid base64 for git blob SHA.".to_owned())?;
    let header = format!("blob {}\0", bytes.len());
    let mut hasher = Sha1::new();
    hasher.update(header.as_bytes());
    hasher.update(&bytes);
    Ok(format!("{:x}", hasher.finalize()))
}

pub(crate) trait GitHubApi {
    fn request(
        &self,
        path: &str,
        method: &str,
        body: Option<&Value>,
        allow_missing: bool,
    ) -> impl Future<Output = Result<Option<Value>, String>> + Send;
}

pub(crate) struct ReqwestGitHubApi {
    client: reqwest::Client,
    token: String,
}

impl ReqwestGitHubApi {
    pub(crate) fn from_env() -> Result<Self, String> {
        let token = env::var("GH_TOKEN")
            .ok()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| "Isolated promotion token is required.".to_owned())?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| "Failed to build GitHub API client.".to_owned())?;
        Ok(Self { client, token })
    }
}

impl GitHubApi for ReqwestGitHubApi {
    async fn request(
        &self,
        path: &str,
        method: &str,
        body: Option<&Value>,
        allow_missing: bool,
    ) -> Result<Option<Value>, String> {
        let parsed_method = reqwest::Method::from_bytes(method.as_bytes())
            .map_err(|_| "Unsupported HTTP method.".to_owned())?;
        let url = format!("{API_BASE}{path}");
        let mut req = self
            .client
            .request(parsed_method, url)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .header(reqwest::header::USER_AGENT, "Luminovia-Daily-Maintenance/1")
            .header(
                reqwest::header::AUTHORIZATION,
                format!("Bearer {}", self.token),
            )
            .header("X-GitHub-Api-Version", "2026-03-10");
        if let Some(payload) = body {
            req = req
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .json(payload);
        }
        let resp = req.send().await.map_err(|_| {
            "GitHub promotion operation was refused; no private response printed.".to_owned()
        })?;
        let status = resp.status();
        if allow_missing && status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(
                "GitHub promotion operation was refused; no private response printed.".to_owned(),
            );
        }
        if status == reqwest::StatusCode::NO_CONTENT {
            return Ok(None);
        }
        let parsed: Value = resp.json().await.map_err(|_| {
            "GitHub promotion operation was refused; no private response printed.".to_owned()
        })?;
        Ok(Some(parsed))
    }
}

async fn create_signed_commit<A: GitHubApi>(
    branch: &str,
    base: &str,
    additions: &[Value],
    headline: &str,
    api: &A,
) -> Result<String, String> {
    let mut created = None;
    create_signed_commit_recording(branch, base, additions, headline, &mut created, api).await
}

async fn create_signed_commit_recording<A: GitHubApi>(
    branch: &str,
    base: &str,
    additions: &[Value],
    headline: &str,
    created_commit: &mut Option<String>,
    api: &A,
) -> Result<String, String> {
    let payload = json!({
        "query": "mutation($input:CreateCommitOnBranchInput!){createCommitOnBranch(input:$input){commit{oid}}}",
        "variables": {
            "input": {
                "branch": { "repositoryNameWithOwner": REPOSITORY, "branchName": branch },
                "expectedHeadOid": base,
                "message": { "headline": headline },
                "fileChanges": { "additions": additions },
            }
        }
    });
    let response = api
        .request("/graphql", "POST", Some(&payload), false)
        .await?
        .ok_or_else(|| "Signed commit mutation returned empty response.".to_owned())?;
    if response.get("errors").is_some_and(|e| !e.is_null()) {
        return Err("Signed commit mutation was refused.".to_owned());
    }
    let commit = response["data"]["createCommitOnBranch"]["commit"]["oid"]
        .as_str()
        .filter(|s| is_sha40_lower(s))
        .ok_or_else(|| "Signed commit OID missing or invalid.".to_owned())?
        .to_owned();
    *created_commit = Some(commit.clone());
    let verification = api
        .request(
            &format!("/repos/{REPOSITORY}/git/commits/{commit}"),
            "GET",
            None,
            false,
        )
        .await?
        .ok_or_else(|| "Commit verification response missing.".to_owned())?;
    if verification["verification"]["verified"].as_bool() != Some(true)
        || verification["verification"]["reason"].as_str() != Some("valid")
    {
        return Err("GitHub commit signature was not verified.".to_owned());
    }
    let parents = verification["parents"]
        .as_array()
        .ok_or_else(|| "Commit parents missing.".to_owned())?;
    if parents.len() != 1 || parents[0]["sha"].as_str() != Some(base) {
        return Err("Promotion did not retain its tested parent.".to_owned());
    }
    Ok(commit)
}

async fn verify_maintenance_commit<A: GitHubApi>(
    commit: &str,
    patch: &CandidatePatch,
    api: &A,
) -> Result<(), String> {
    if !is_sha40_lower(commit) {
        return Err("Invalid maintenance commit SHA.".to_owned());
    }
    let prefix = format!("/repos/{REPOSITORY}");
    let verification = api
        .request(
            &format!("{prefix}/git/commits/{commit}"),
            "GET",
            None,
            false,
        )
        .await?
        .ok_or_else(|| "Missing commit verification.".to_owned())?;
    let parents = verification["parents"].as_array();
    if verification["sha"].as_str() != Some(commit)
        || verification["verification"]["verified"].as_bool() != Some(true)
        || verification["verification"]["reason"].as_str() != Some("valid")
        || parents.is_none_or(|p| p.len() != 1 || p[0]["sha"].as_str() != Some(&patch.base_commit))
    {
        return Err("Existing maintenance branch is not the signed tested candidate.".to_owned());
    }
    let comparison = api
        .request(
            &format!("{prefix}/compare/{}...{commit}", patch.base_commit),
            "GET",
            None,
            false,
        )
        .await?
        .ok_or_else(|| "Missing commit comparison.".to_owned())?;
    let files = comparison["files"].as_array().ok_or_else(|| {
        "Maintenance branch changed files outside its tested candidate.".to_owned()
    })?;
    if comparison["total_commits"].as_u64() != Some(1)
        || comparison["status"].as_str() != Some("ahead")
        || files.len() != patch.files.len()
    {
        return Err("Maintenance branch changed files outside its tested candidate.".to_owned());
    }
    let mut expected: BTreeMap<&str, String> = BTreeMap::new();
    for item in &patch.files {
        expected.insert(item.path.as_str(), git_blob_sha(&item.contents)?);
    }
    for file in files {
        let filename = file["filename"].as_str().unwrap_or("");
        let sha = file["sha"].as_str().unwrap_or("");
        let status = file["status"].as_str().unwrap_or("");
        if expected.get(filename).map(String::as_str) != Some(sha)
            || !matches!(status, "added" | "modified")
        {
            return Err("Maintenance branch contents differ from the tested candidate.".to_owned());
        }
        expected.remove(filename);
    }
    if !expected.is_empty() {
        return Err("Maintenance branch comparison omitted candidate files.".to_owned());
    }
    Ok(())
}

fn verify_maintenance_pr(
    pr: &Value,
    branch: &str,
    commit: &str,
    marker: &str,
) -> Result<(), String> {
    let number_ok = pr["number"].as_u64().is_some_and(|n| n > 0);
    let node_id_ok = pr["node_id"].as_str().is_some_and(|s| !s.is_empty());
    let head_ok = pr["head"]["sha"].as_str() == Some(commit)
        && pr["head"]["ref"].as_str() == Some(branch)
        && pr["head"]["repo"]["full_name"].as_str() == Some(REPOSITORY);
    let base_ok = pr["base"]["ref"].as_str() == Some("main")
        && pr["base"]["repo"]["full_name"].as_str() == Some(REPOSITORY);
    let body_ok = pr["body"].as_str().is_some_and(|b| b.contains(marker));
    let state_ok = matches!(pr["state"].as_str(), Some("open" | "closed"));
    let labels_ok = pr["labels"].is_array();
    if !(number_ok && node_id_ok && head_ok && base_ok && body_ok && state_ok && labels_ok) {
        return Err("Maintenance PR identity or tested candidate changed.".to_owned());
    }
    Ok(())
}

async fn label_maintenance_pr<A: GitHubApi>(pr: &Value, api: &A) -> Result<(), String> {
    let pr_labels = pr["labels"]
        .as_array()
        .ok_or_else(|| "PR labels missing.".to_owned())?;
    let mut existing = BTreeSet::new();
    for label in pr_labels {
        let name = label["name"]
            .as_str()
            .ok_or_else(|| "Invalid PR label name.".to_owned())?;
        if (name.starts_with("type:") && name != MAINTENANCE_LABELS[0])
            || (name.starts_with("risk:") && name != MAINTENANCE_LABELS[2])
        {
            return Err(
                "Maintenance PR classification was changed; preserve the reviewed labels."
                    .to_owned(),
            );
        }
        existing.insert(name);
    }
    if MAINTENANCE_LABELS
        .iter()
        .all(|name| existing.contains(name))
    {
        return Ok(());
    }
    let (owner, name) = REPOSITORY
        .split_once('/')
        .ok_or_else(|| "Invalid repository configuration.".to_owned())?;
    let lookup_payload = json!({
        "query": "query($owner:String!,$name:String!){repository(owner:$owner,name:$name){type:label(name:\"type:dependencies\"){id name} area:label(name:\"area:devops\"){id name} risk:label(name:\"risk:high\"){id name}}}",
        "variables": { "owner": owner, "name": name }
    });
    let response = api
        .request("/graphql", "POST", Some(&lookup_payload), false)
        .await?
        .ok_or_else(|| "Maintenance PR label lookup failed.".to_owned())?;
    if response.get("errors").is_some_and(|e| !e.is_null()) {
        return Err("Maintenance PR label lookup failed.".to_owned());
    }
    let mut label_ids = Vec::with_capacity(3);
    for (key, expected_name) in ["type", "area", "risk"]
        .iter()
        .zip(MAINTENANCE_LABELS.iter())
    {
        let label = &response["data"]["repository"][*key];
        let id = label["id"]
            .as_str()
            .filter(|id| !id.is_empty() && label["name"].as_str() == Some(*expected_name))
            .ok_or_else(|| "A required maintenance label is unavailable.".to_owned())?;
        label_ids.push(id.to_owned());
    }
    let node_id = pr["node_id"].as_str().unwrap_or("");
    let add_payload = json!({
        "query": "mutation($input:AddLabelsToLabelableInput!){addLabelsToLabelable(input:$input){labelable{... on PullRequest{id}}}}",
        "variables": { "input": { "labelableId": node_id, "labelIds": label_ids } }
    });
    let labelled = api
        .request("/graphql", "POST", Some(&add_payload), false)
        .await?
        .ok_or_else(|| "Maintenance PR labels were not confirmed.".to_owned())?;
    if labelled.get("errors").is_some_and(|e| !e.is_null())
        || labelled["data"]["addLabelsToLabelable"]["labelable"]["id"].as_str() != Some(node_id)
    {
        return Err("Maintenance PR labels were not confirmed.".to_owned());
    }
    Ok(())
}

/// Publish the tested candidate on an isolated signed branch.
pub(crate) async fn promote<A: GitHubApi>(
    patch: &CandidatePatch,
    root: &Path,
    api: &A,
    proof_env: &ProofEnvironment,
) -> Result<Value, String> {
    validate_patch(patch, root, proof_env)?;
    let prefix = format!("/repos/{REPOSITORY}");
    let main = api
        .request(&format!("{prefix}/branches/main"), "GET", None, false)
        .await?
        .ok_or_else(|| "Main branch missing.".to_owned())?;
    let main_sha = main["commit"]["sha"]
        .as_str()
        .filter(|s| is_sha40_lower(s))
        .ok_or_else(|| "Invalid main branch commit SHA.".to_owned())?;
    if main_sha != patch.base_commit {
        return Ok(json!({ "status": "stale_candidate_main_moved" }));
    }

    let mut sorted_files = patch.files.clone();
    sorted_files.sort_by(|a, b| a.path.cmp(&b.path));
    let digest_payload = PromotionDigestPayload {
        base: &patch.base_commit,
        files: sorted_files
            .iter()
            .map(|f| DigestFileEntry {
                path: &f.path,
                base_sha256: &f.base_sha256,
                sha256: &f.sha256,
            })
            .collect(),
    };
    let digest = sha256_hex(
        &serde_json::to_vec(&digest_payload)
            .map_err(|e| format!("Failed to serialize digest payload: {e}"))?,
    );
    let branch = format!(
        "codex/daily-maintenance-{}-{}",
        &patch.base_commit[..12],
        &digest[..24]
    );
    let marker = format!("<!-- luminovia-maintenance:{digest} -->");

    let open = api
        .request(
            &format!("{prefix}/pulls?state=open&base=main&per_page=100"),
            "GET",
            None,
            false,
        )
        .await?
        .and_then(|v| v.as_array().cloned())
        .ok_or_else(|| {
            "The open PR inventory is incomplete; no maintenance PR was created.".to_owned()
        })?;
    if open.len() >= 100 {
        return Err(
            "The open PR inventory is incomplete; no maintenance PR was created.".to_owned(),
        );
    }
    for pr in &open {
        let is_ours = pr["head"]["repo"]["full_name"].as_str() == Some(REPOSITORY)
            && pr["head"]["ref"]
                .as_str()
                .is_some_and(|r| r.starts_with("codex/daily-maintenance-") && r != branch)
            && pr["body"]
                .as_str()
                .is_some_and(|b| b.contains("<!-- luminovia-maintenance:"));
        if is_ours {
            let num = pr["number"]
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or_else(|| "Invalid open maintenance PR number.".to_owned())?;
            return Ok(json!({
                "status": "maintenance_existing_pr_requires_resolution",
                "pullRequest": num,
            }));
        }
    }

    let mut git_ref = api
        .request(
            &format!("{prefix}/git/ref/heads/{branch}"),
            "GET",
            None,
            true,
        )
        .await?;
    if git_ref.is_none() {
        let body = json!({ "ref": format!("refs/heads/{branch}"), "sha": patch.base_commit });
        git_ref = api
            .request(&format!("{prefix}/git/refs"), "POST", Some(&body), false)
            .await?;
    }
    let ref_obj =
        git_ref.ok_or_else(|| "Maintenance branch identity was not confirmed.".to_owned())?;
    let expected_ref = format!("refs/heads/{branch}");
    let ref_sha = ref_obj["object"]["sha"]
        .as_str()
        .filter(|s| ref_obj["ref"].as_str() == Some(expected_ref.as_str()) && is_sha40_lower(s))
        .ok_or_else(|| "Maintenance branch identity was not confirmed.".to_owned())?
        .to_owned();

    let commit = if ref_sha == patch.base_commit {
        let additions: Vec<Value> = patch
            .files
            .iter()
            .map(|f| json!({ "path": f.path, "contents": f.contents }))
            .collect();
        create_signed_commit(
            &branch,
            &patch.base_commit,
            &additions,
            "chore: publish verified daily stable component updates",
            api,
        )
        .await?
    } else {
        ref_sha
    };
    verify_maintenance_commit(&commit, patch, api).await?;

    let (owner, _) = REPOSITORY
        .split_once('/')
        .ok_or_else(|| "Invalid repository configuration.".to_owned())?;
    let head_param = percent_encode_component(&format!("{owner}:{branch}"));
    let matches = api
        .request(
            &format!("{prefix}/pulls?state=all&head={head_param}&base=main&per_page=100"),
            "GET",
            None,
            false,
        )
        .await?
        .and_then(|v| v.as_array().cloned())
        .ok_or_else(|| {
            "Maintenance PR lookup is ambiguous; no duplicate was created.".to_owned()
        })?;
    if matches.len() > 1 {
        return Err("Maintenance PR lookup is ambiguous; no duplicate was created.".to_owned());
    }
    let mut pr = if let Some(first) = matches.first() {
        let num = first["number"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or_else(|| "Maintenance PR lookup returned an invalid number.".to_owned())?;
        api.request(&format!("{prefix}/pulls/{num}"), "GET", None, false)
            .await?
            .ok_or_else(|| "Maintenance PR disappeared.".to_owned())?
    } else {
        let pr_body = json!({
            "title": "chore: update verified stable components",
            "head": branch,
            "base": "main",
            "draft": false,
            "body": format!(
                "{marker}\n\nPublishes the signed candidate after independent component and combined application/retained-data checks. All required PR CI and independent review must pass before GitHub may merge it. No direct main update or rule bypass is used.\n"
            ),
        });
        api.request(&format!("{prefix}/pulls"), "POST", Some(&pr_body), false)
            .await?
            .ok_or_else(|| "PR creation returned empty response.".to_owned())?
    };

    verify_maintenance_pr(&pr, &branch, &commit, &marker)?;
    let pr_number = pr["number"]
        .as_u64()
        .ok_or_else(|| "Maintenance PR number missing.".to_owned())?;

    if pr["state"].as_str() == Some("closed") {
        let status = if pr["merged"].as_bool() == Some(true) {
            "maintenance_pr_merged"
        } else {
            "maintenance_pr_closed"
        };
        return Ok(json!({
            "branch": branch,
            "commit": commit,
            "pullRequest": pr_number,
            "status": status,
        }));
    }
    if pr["draft"].as_bool() == Some(true) {
        return Ok(json!({
            "branch": branch,
            "commit": commit,
            "pullRequest": pr_number,
            "status": "maintenance_pr_on_hold",
        }));
    }

    label_maintenance_pr(&pr, api).await?;
    pr = api
        .request(&format!("{prefix}/pulls/{pr_number}"), "GET", None, false)
        .await?
        .ok_or_else(|| "Maintenance PR readback missing.".to_owned())?;
    verify_maintenance_pr(&pr, &branch, &commit, &marker)?;
    let labels = pr["labels"]
        .as_array()
        .ok_or_else(|| "Maintenance PR labels missing.".to_owned())?;
    let labels_valid = MAINTENANCE_LABELS
        .iter()
        .all(|req| labels.iter().any(|l| l["name"].as_str() == Some(*req)))
        && labels.iter().all(|l| {
            l["name"].as_str().is_some_and(|n| {
                (!n.starts_with("type:") || n == MAINTENANCE_LABELS[0])
                    && (!n.starts_with("risk:") || n == MAINTENANCE_LABELS[2])
            })
        });
    if !labels_valid {
        return Err("Maintenance PR labels changed before auto-merge.".to_owned());
    }
    if pr["state"].as_str() != Some("open") || pr["draft"].as_bool() == Some(true) {
        return Ok(json!({
            "branch": branch,
            "commit": commit,
            "pullRequest": pr_number,
            "status": "maintenance_pr_on_hold",
        }));
    }
    if !pr["auto_merge"].is_null() {
        if pr["auto_merge"]["merge_method"].as_str() != Some("merge") {
            return Err("Unexpected maintenance merge method.".to_owned());
        }
        return Ok(json!({
            "branch": branch,
            "commit": commit,
            "pullRequest": pr_number,
            "status": "maintenance_pr_waiting_for_required_checks_and_review",
        }));
    }
    if pr["mergeable"].as_bool() == Some(true) && pr["mergeable_state"].as_str() == Some("clean") {
        let merge_body = json!({ "sha": commit, "merge_method": "merge" });
        let merged = api
            .request(
                &format!("{prefix}/pulls/{pr_number}/merge"),
                "PUT",
                Some(&merge_body),
                false,
            )
            .await?
            .ok_or_else(|| "Maintenance PR merge was not confirmed.".to_owned())?;
        let merge_sha = merged["sha"]
            .as_str()
            .filter(|s| merged["merged"].as_bool() == Some(true) && is_sha40_lower(s))
            .ok_or_else(|| "Maintenance PR merge was not confirmed.".to_owned())?;
        return Ok(json!({
            "branch": branch,
            "commit": commit,
            "pullRequest": pr_number,
            "status": "maintenance_pr_merged",
            "mergeCommit": merge_sha,
        }));
    }

    let node_id = pr["node_id"].as_str().unwrap_or("");
    let queue_payload = json!({
        "query": "mutation($input:EnablePullRequestAutoMergeInput!){enablePullRequestAutoMerge(input:$input){pullRequest{id number state headRefOid autoMergeRequest{mergeMethod}}}}",
        "variables": {
            "input": {
                "pullRequestId": node_id,
                "expectedHeadOid": commit,
                "mergeMethod": "MERGE",
            }
        }
    });
    let queued = api
        .request("/graphql", "POST", Some(&queue_payload), false)
        .await?
        .ok_or_else(|| "Maintenance PR auto-merge was not confirmed.".to_owned())?;
    let observed = &queued["data"]["enablePullRequestAutoMerge"]["pullRequest"];
    let state = observed["state"].as_str().unwrap_or("");
    let ok = !queued.get("errors").is_some_and(|e| !e.is_null())
        && observed["id"].as_str() == Some(node_id)
        && observed["number"].as_u64() == Some(pr_number)
        && observed["headRefOid"].as_str() == Some(commit.as_str())
        && (state == "MERGED"
            || (state == "OPEN"
                && observed["autoMergeRequest"]["mergeMethod"].as_str() == Some("MERGE")));
    if !ok {
        return Err("Maintenance PR auto-merge was not confirmed.".to_owned());
    }
    let final_status = if state == "MERGED" {
        "maintenance_pr_merged"
    } else {
        "maintenance_pr_waiting_for_required_checks_and_review"
    };
    Ok(json!({
        "branch": branch,
        "commit": commit,
        "pullRequest": pr_number,
        "status": final_status,
    }))
}

/// Exercise actual signing and PR permissions on an owned draft; never queue or merge it.
pub(crate) async fn signature_probe<A: GitHubApi>(api: &A) -> Result<Value, String> {
    let prefix = format!("/repos/{REPOSITORY}");
    let main = api
        .request(&format!("{prefix}/branches/main"), "GET", None, false)
        .await?
        .ok_or_else(|| "Main branch missing.".to_owned())?;
    let base = main["commit"]["sha"]
        .as_str()
        .filter(|s| is_sha40_lower(s))
        .ok_or_else(|| "Invalid main branch commit SHA.".to_owned())?
        .to_owned();

    let identity = random_uuid_v4()?;
    let branch = format!("codex/maintenance-signature-probe-{identity}");
    let marker = format!("<!-- luminovia-maintenance-pr-probe:{identity} -->");
    let labels = ["type:tests", "area:github", "risk:low"];
    let ref_path = format!("{prefix}/git/ref/heads/{branch}");

    if api.request(&ref_path, "GET", None, true).await?.is_some() {
        return Err("Temporary probe ref already exists; it was left untouched.".to_owned());
    }

    let mut create_attempted = false;
    let mut pr_cleanup_identity_safe = true;
    let mut temporary_branch_cleaned = false;
    let mut pr_attempted = false;
    let mut commit: Option<String> = None;
    let mut probe_pull_request: Option<u64> = None;
    let mut temporary_pr_closed = false;

    let owned_draft = |pr: &Value, expected_commit: Option<&str>| -> bool {
        pr["number"].as_u64().is_some_and(|n| n > 0)
            && pr["draft"].as_bool() == Some(true)
            && matches!(pr["state"].as_str(), Some("open" | "closed"))
            && pr["head"]["ref"].as_str() == Some(branch.as_str())
            && expected_commit.is_some_and(|c| pr["head"]["sha"].as_str() == Some(c))
            && pr["head"]["repo"]["full_name"].as_str() == Some(REPOSITORY)
            && pr["base"]["ref"].as_str() == Some("main")
            && pr["base"]["repo"]["full_name"].as_str() == Some(REPOSITORY)
            && pr["body"].as_str().is_some_and(|b| b.contains(&marker))
    };

    let main_res: Result<(), String> = async {
        create_attempted = true;
        let ref_body = json!({ "ref": format!("refs/heads/{branch}"), "sha": base });
        api.request(&format!("{prefix}/git/refs"), "POST", Some(&ref_body), false)
            .await?;
        let probe_bytes =
            STANDARD.encode(b"Temporary signed maintenance PR probe; main is unchanged.\n");
        let created_commit = create_signed_commit_recording(
            &branch,
            &base,
            &[json!({
                "path": "MAINTENANCE_SIGNATURE_PROBE.txt",
                "contents": probe_bytes,
            })],
            "chore: verify maintenance signing and PR permissions",
            &mut commit,
            api,
        )
        .await?;
        let _ = created_commit;

        pr_attempted = true;
        let pr_body = json!({
            "title": "test: verify temporary maintenance PR capability",
            "head": branch,
            "base": "main",
            "draft": true,
            "body": format!(
                "{marker}\n\nTemporary signing and PR-permission diagnostic. This draft is closed and its branch removed by the diagnostic; it must never be merged.\n"
            ),
        });
        let pr = api
            .request(&format!("{prefix}/pulls"), "POST", Some(&pr_body), false)
            .await?
            .ok_or_else(|| "Temporary draft PR identity was not confirmed.".to_owned())?;
        if !owned_draft(&pr, commit.as_deref()) || pr["state"].as_str() != Some("open") {
            return Err("Temporary draft PR identity was not confirmed.".to_owned());
        }
        let pr_num = pr["number"]
            .as_u64()
            .ok_or_else(|| "Temporary draft PR identity was not confirmed.".to_owned())?;
        probe_pull_request = Some(pr_num);

        api.request(
            &format!("{prefix}/issues/{pr_num}/labels"),
            "POST",
            Some(&json!({ "labels": labels })),
            false,
        )
        .await?;
        let observed = api
            .request(&format!("{prefix}/pulls/{pr_num}"), "GET", None, false)
            .await?
            .ok_or_else(|| "Temporary draft PR and required labels were not confirmed.".to_owned())?;
        let obs_labels = observed["labels"].as_array();
        let labels_ok = obs_labels.is_some_and(|arr| {
            labels
                .iter()
                .all(|req| arr.iter().any(|l| l["name"].as_str() == Some(*req)))
        });
        if !owned_draft(&observed, commit.as_deref())
            || observed["state"].as_str() != Some("open")
            || !labels_ok
        {
            return Err("Temporary draft PR and required labels were not confirmed.".to_owned());
        }
        Ok(())
    }
    .await;

    let pr_cleanup_res: Result<(), String> = if pr_attempted {
        async {
            pr_cleanup_identity_safe = false;
            let pr_opt: Option<Value> = if let Some(num) = probe_pull_request {
                let pr = api
                    .request(&format!("{prefix}/pulls/{num}"), "GET", None, false)
                    .await?
                    .ok_or_else(|| {
                        "Temporary PR changed; no unrelated PR was closed.".to_owned()
                    })?;
                if !owned_draft(&pr, commit.as_deref()) {
                    return Err("Temporary PR changed; no unrelated PR was closed.".to_owned());
                }
                Some(pr)
            } else {
                let (owner, _) = REPOSITORY
                    .split_once('/')
                    .ok_or_else(|| "Invalid repository configuration.".to_owned())?;
                let head_param = percent_encode_component(&format!("{owner}:{branch}"));
                let matches = api
                    .request(
                        &format!(
                            "{prefix}/pulls?state=all&head={head_param}&base=main&per_page=100"
                        ),
                        "GET",
                        None,
                        false,
                    )
                    .await?
                    .and_then(|v| v.as_array().cloned())
                    .ok_or_else(|| "Temporary PR cleanup lookup was incomplete.".to_owned())?;
                if matches.len() >= 100 {
                    return Err("Temporary PR cleanup lookup was incomplete.".to_owned());
                }
                let owned: Vec<Value> = matches
                    .iter()
                    .filter(|p| owned_draft(p, commit.as_deref()))
                    .cloned()
                    .collect();
                if owned.len() > 1 {
                    return Err("Temporary PR cleanup identity was ambiguous.".to_owned());
                }
                if let Some(found) = owned.into_iter().next() {
                    probe_pull_request = found["number"].as_u64();
                    Some(found)
                } else {
                    pr_cleanup_identity_safe = matches.is_empty();
                    None
                }
            };
            if let Some(mut pr) = pr_opt {
                pr_cleanup_identity_safe = true;
                let num = pr["number"].as_u64().ok_or_else(|| {
                    "Temporary PR changed; no unrelated PR was closed.".to_owned()
                })?;
                if pr["state"].as_str() == Some("open") {
                    pr = api
                        .request(
                            &format!("{prefix}/pulls/{num}"),
                            "PATCH",
                            Some(&json!({ "state": "closed" })),
                            false,
                        )
                        .await?
                        .ok_or_else(|| {
                            "Temporary draft PR closure was not confirmed.".to_owned()
                        })?;
                }
                pr_cleanup_identity_safe = owned_draft(&pr, commit.as_deref());
                if !pr_cleanup_identity_safe || pr["state"].as_str() != Some("closed") {
                    return Err("Temporary draft PR closure was not confirmed.".to_owned());
                }
                temporary_pr_closed = true;
            }
            Ok(())
        }
        .await
    } else {
        Ok(())
    };

    let branch_cleanup_res: Result<(), String> = if create_attempted {
        async {
            if let Some(ref_val) = api.request(&ref_path, "GET", None, true).await? {
                let expected_ref = format!("refs/heads/{branch}");
                let obj_sha = ref_val["object"]["sha"].as_str();
                let head_matches = obj_sha == Some(base.as_str())
                    || (commit.is_some() && obj_sha == commit.as_deref());
                if !pr_cleanup_identity_safe
                    || ref_val["ref"].as_str() != Some(expected_ref.as_str())
                    || !head_matches
                {
                    return Err(
                        "Temporary probe identity or head changed; preserve it for inspection."
                            .to_owned(),
                    );
                }
                api.request(
                    &format!("{prefix}/git/refs/heads/{branch}"),
                    "DELETE",
                    None,
                    false,
                )
                .await?;
            }
            temporary_branch_cleaned = true;
            Ok(())
        }
        .await
    } else {
        Ok(())
    };

    pr_cleanup_res?;
    branch_cleanup_res?;
    main_res?;

    if !temporary_pr_closed || !temporary_branch_cleaned || probe_pull_request.is_none() {
        return Err("Temporary probe cleanup did not complete.".to_owned());
    }
    let after = api
        .request(&format!("{prefix}/branches/main"), "GET", None, false)
        .await?
        .ok_or_else(|| "Main branch disappeared.".to_owned())?;
    if after["commit"]["sha"].as_str() != Some(base.as_str()) {
        return Err(
            "Main changed during the diagnostic; no probe acceptance was recorded.".to_owned(),
        );
    }
    Ok(json!({
        "status": "passed",
        "commit": commit,
        "probePullRequest": probe_pull_request,
        "mainUnchanged": true,
        "temporaryPrClosed": true,
        "temporaryBranchCleaned": true,
    }))
}

#[cfg(test)]
mod tests {
    use super::super::runner::{
        StdCommandRunner, apply_plan, export_candidate,
        tests::{create_maintenance_fixture, image_plan},
    };
    use super::super::{BACKEND_COMPOSE, CandidateFile};
    use super::*;
    use std::fs;
    use std::sync::{Arc, Mutex};

    struct RecordedApiCall {
        path: String,
        method: String,
        body: Option<Value>,
    }

    struct PublisherState {
        head: Option<String>,
        pr: Option<Value>,
        branch: Option<String>,
        failure_used: bool,
        calls: Vec<RecordedApiCall>,
    }

    struct MockPublisherApi {
        base: String,
        commit: String,
        patch: CandidatePatch,
        main_override: Option<String>,
        fail_once: Option<&'static str>,
        verified: bool,
        parent_override: Option<String>,
        total_commits: u64,
        stale_pr: bool,
        clean: bool,
        merge_error: bool,
        classification_changed: bool,
        files_override: Option<Vec<Value>>,
        state: Arc<Mutex<PublisherState>>,
    }

    impl MockPublisherApi {
        fn new(base: String, patch: CandidatePatch) -> Self {
            Self {
                base,
                commit: "b".repeat(40),
                patch,
                main_override: None,
                fail_once: None,
                verified: true,
                parent_override: None,
                total_commits: 1,
                stale_pr: false,
                clean: false,
                merge_error: false,
                classification_changed: false,
                files_override: None,
                state: Arc::new(Mutex::new(PublisherState {
                    head: None,
                    pr: None,
                    branch: None,
                    failure_used: false,
                    calls: Vec::new(),
                })),
            }
        }

        fn with_existing_head(self, head: Option<String>) -> Self {
            self.state.lock().unwrap().head = head;
            self
        }

        fn write_calls_count(&self) -> usize {
            self.state
                .lock()
                .unwrap()
                .calls
                .iter()
                .filter(|c| c.method != "GET")
                .count()
        }
    }

    impl GitHubApi for MockPublisherApi {
        async fn request(
            &self,
            path: &str,
            method: &str,
            body: Option<&Value>,
            _allow_missing: bool,
        ) -> Result<Option<Value>, String> {
            let prefix = format!("/repos/{REPOSITORY}");
            let mut st = self.state.lock().unwrap();
            st.calls.push(RecordedApiCall {
                path: path.to_owned(),
                method: method.to_owned(),
                body: body.cloned(),
            });
            let fail_once = |st: &mut PublisherState, step: &str| -> Result<(), String> {
                if self.fail_once == Some(step) && !st.failure_used {
                    st.failure_used = true;
                    return Err(format!("Fictional lost response after {step}"));
                }
                Ok(())
            };

            if path == format!("{prefix}/branches/main") {
                return Ok(Some(json!({
                    "commit": { "sha": self.main_override.as_deref().unwrap_or(&self.base) }
                })));
            }
            if let Some(branch) = path.strip_prefix(&format!("{prefix}/git/ref/heads/")) {
                st.branch = Some(branch.to_owned());
                return Ok(st.head.as_ref().map(
                    |h| json!({ "ref": format!("refs/heads/{branch}"), "object": { "sha": h } }),
                ));
            }
            if path == format!("{prefix}/git/refs") && method == "POST" {
                let req = body.unwrap();
                let branch = st.branch.clone().unwrap();
                assert_eq!(
                    req["ref"].as_str(),
                    Some(format!("refs/heads/{branch}").as_str())
                );
                assert_eq!(req["sha"].as_str(), Some(self.base.as_str()));
                st.head = Some(self.base.clone());
                fail_once(&mut st, "branch-created")?;
                return Ok(Some(json!({
                    "ref": req["ref"],
                    "object": { "sha": self.base }
                })));
            }
            if let Some(head_sha) = &st.head
                && path == format!("{prefix}/git/commits/{head_sha}")
            {
                return Ok(Some(json!({
                    "sha": head_sha,
                    "verification": {
                        "verified": self.verified,
                        "reason": if self.verified { "valid" } else { "unsigned" },
                    },
                    "parents": [{ "sha": self.parent_override.as_deref().unwrap_or(&self.base) }],
                })));
            }
            if let Some(head_sha) = &st.head
                && path == format!("{prefix}/compare/{}...{head_sha}", self.base)
            {
                let files = self.files_override.clone().unwrap_or_else(|| {
                    self.patch
                        .files
                        .iter()
                        .map(|item| {
                            json!({
                                "filename": item.path,
                                "status": "modified",
                                "sha": git_blob_sha(&item.contents).unwrap(),
                            })
                        })
                        .collect()
                });
                return Ok(Some(json!({
                    "status": "ahead",
                    "total_commits": self.total_commits,
                    "files": files,
                })));
            }
            if path == format!("{prefix}/pulls?state=open&base=main&per_page=100") {
                if self.stale_pr {
                    return Ok(Some(json!([{
                        "number": 29,
                        "head": {
                            "ref": "codex/daily-maintenance-older-candidate",
                            "repo": { "full_name": REPOSITORY }
                        },
                        "body": "<!-- luminovia-maintenance:fictional-older-digest -->"
                    }])));
                }
                return Ok(Some(if let Some(pr) = &st.pr {
                    if pr["state"].as_str() == Some("open") {
                        json!([pr])
                    } else {
                        json!([])
                    }
                } else {
                    json!([])
                }));
            }
            if path.starts_with(&format!("{prefix}/pulls?state=all&head=")) {
                return Ok(Some(if let Some(pr) = &st.pr {
                    json!([pr])
                } else {
                    json!([])
                }));
            }
            if path == format!("{prefix}/pulls") && method == "POST" {
                let req = body.unwrap();
                let branch = st.branch.clone().unwrap();
                let head = st.head.clone().unwrap();
                let pr = json!({
                    "number": 31,
                    "node_id": "PR_fictional",
                    "state": "open",
                    "draft": false,
                    "body": req["body"],
                    "head": { "sha": head, "ref": branch, "repo": { "full_name": REPOSITORY } },
                    "base": { "ref": "main", "repo": { "full_name": REPOSITORY } },
                    "labels": [],
                    "mergeable": self.clean,
                    "mergeable_state": if self.clean { "clean" } else { "blocked" },
                });
                st.pr = Some(pr.clone());
                fail_once(&mut st, "pr-created")?;
                return Ok(Some(pr));
            }
            if path == format!("{prefix}/pulls/31") && method == "GET" {
                let mut current = st.pr.clone().unwrap();
                if self.classification_changed && !current["labels"].as_array().unwrap().is_empty()
                {
                    current["labels"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({ "name": "risk:low" }));
                }
                return Ok(Some(current));
            }
            if path == format!("{prefix}/pulls/31/merge") && method == "PUT" {
                if self.merge_error {
                    return Err("Fictional native rule rejection".to_owned());
                }
                let pr = st.pr.as_mut().unwrap();
                pr["state"] = json!("closed");
                pr["merged"] = json!(true);
                return Ok(Some(json!({ "merged": true, "sha": "c".repeat(40) })));
            }
            if path == "/graphql" && method == "POST" {
                let req = body.unwrap();
                let query = req["query"].as_str().unwrap();
                if query.contains("createCommitOnBranch") {
                    st.head = Some(self.commit.clone());
                    fail_once(&mut st, "signed-commit")?;
                    return Ok(Some(json!({
                        "data": { "createCommitOnBranch": { "commit": { "oid": self.commit } } }
                    })));
                }
                if query.contains("repository(owner:") {
                    return Ok(Some(json!({
                        "data": {
                            "repository": {
                                "type": { "id": "L_type", "name": "type:dependencies" },
                                "area": { "id": "L_area", "name": "area:devops" },
                                "risk": { "id": "L_risk", "name": "risk:high" },
                            }
                        }
                    })));
                }
                if query.contains("addLabelsToLabelable") {
                    assert!(query.contains("labelable{... on PullRequest{id}}"));
                    st.pr.as_mut().unwrap()["labels"] = json!([
                        { "name": "type:dependencies" },
                        { "name": "area:devops" },
                        { "name": "risk:high" }
                    ]);
                    fail_once(&mut st, "labels")?;
                    return Ok(Some(json!({
                        "data": { "addLabelsToLabelable": { "labelable": { "id": "PR_fictional" } } }
                    })));
                }
                if query.contains("enablePullRequestAutoMerge") {
                    st.pr.as_mut().unwrap()["auto_merge"] = json!({ "merge_method": "merge" });
                    fail_once(&mut st, "queued")?;
                    return Ok(Some(json!({
                        "data": {
                            "enablePullRequestAutoMerge": {
                                "pullRequest": {
                                    "id": "PR_fictional",
                                    "number": 31,
                                    "state": "OPEN",
                                    "headRefOid": self.commit,
                                    "autoMergeRequest": { "mergeMethod": "MERGE" }
                                }
                            }
                        }
                    })));
                }
            }
            Err(format!(
                "Unexpected publisher API boundary: {method} {path}"
            ))
        }
    }

    #[test]
    fn promotion_refuses_script_source_publisher_pg_and_lockfile_mutations() {
        let context = create_maintenance_fixture();
        let proof_env = ProofEnvironment::default();
        let backend = fs::read_to_string(context.root().join(BACKEND_COMPOSE)).unwrap();

        let err = validate_file_change(
            BACKEND_COMPOSE,
            &backend,
            &format!("{backend}# unrelated config\n"),
            false,
            &proof_env,
        )
        .unwrap_err();
        assert!(err.contains("only change Compose"));

        let images = compose_images(&backend).unwrap();
        let db = &images["db"];
        let err = validate_file_change(
            BACKEND_COMPOSE,
            &backend,
            &backend.replace(
                db,
                &format!("supabase/postgres:17.13.0.000@sha256:{}", "e".repeat(64)),
            ),
            false,
            &proof_env,
        )
        .unwrap_err();
        assert!(err.contains("separate genuine restore gate"));

        let rest = &images["rest"];
        let err = validate_file_change(
            BACKEND_COMPOSE,
            &backend,
            &backend.replace(
                rest,
                &format!("evil/postgrest:v16.5@sha256:{}", "e".repeat(64)),
            ),
            false,
            &proof_env,
        )
        .unwrap_err();
        assert!(err.contains("publisher changed"));

        let err = validate_file_change(
            "package.json",
            r#"{"dependencies":{"react":"1.0.0"}}"#,
            r#"{"dependencies":{"react":"2.0.0"},"scripts":{"postinstall":"malicious"}}"#,
            false,
            &proof_env,
        )
        .unwrap_err();
        assert!(err.contains("scripts"));

        let err = validate_file_change(
            "package-lock.json",
            r#"{"name":"fixture","lockfileVersion":3}"#,
            &json!({
                "name": "fixture",
                "lockfileVersion": 3,
                "packages": { "evil": { "resolved": "https://evil.invalid/package.tgz" } }
            })
            .to_string(),
            false,
            &proof_env,
        )
        .unwrap_err();
        assert!(err.contains("official npm registry"));

        let err = validate_file_change(
            SDK_FILES[0],
            "import 'npm:@supabase/supabase-js@2.1.0';",
            "import 'npm:@supabase/supabase-js@2.2.0';\nconsole.log('unrelated');",
            false,
            &proof_env,
        )
        .unwrap_err();
        assert!(err.contains("only change the Edge SDK"));

        let err = validate_file_change(
            NODE_VERSION,
            "26.13.1\n",
            "27.0.0-alpha.1\n",
            false,
            &proof_env,
        )
        .unwrap_err();
        assert!(err.contains("exact stable"));

        let err = validate_file_change(NODE_VERSION, "26.13.1\n", "22.0.0\n", false, &proof_env)
            .unwrap_err();
        assert!(err.contains("without downgrade"));
    }

    fn publishing_candidate(context: &super::super::runner::tests::TestFixture) -> CandidatePatch {
        let plan = image_plan(context);
        apply_plan(&plan, &["docker-rest"], context.root(), &StdCommandRunner).unwrap();
        export_candidate(&plan, "combined", "passed", context.root()).unwrap()
    }

    #[tokio::test]
    async fn publication_creates_signed_pr_labels_it_and_is_idempotent() {
        let context = create_maintenance_fixture();
        let patch = publishing_candidate(&context);
        let api = MockPublisherApi::new(context.base.clone(), patch.clone());
        let proof_env = ProofEnvironment::default();

        let result = promote(&patch, context.root(), &api, &proof_env)
            .await
            .unwrap();
        assert_eq!(
            result["status"].as_str(),
            Some("maintenance_pr_waiting_for_required_checks_and_review")
        );
        assert_eq!(result["commit"].as_str(), Some("b".repeat(40).as_str()));
        assert_eq!(result["pullRequest"].as_u64(), Some(31));

        let writes_before = api.write_calls_count();
        let mut reversed = patch.clone();
        reversed.files.reverse();
        let repeat = promote(&reversed, context.root(), &api, &proof_env)
            .await
            .unwrap();
        assert_eq!(repeat, result);
        assert_eq!(api.write_calls_count(), writes_before);
    }

    #[tokio::test]
    async fn publication_rejects_stale_and_mismatched_branches_without_writes() {
        let context = create_maintenance_fixture();
        let patch = publishing_candidate(&context);
        let proof_env = ProofEnvironment::default();

        let mut stale = MockPublisherApi::new(context.base.clone(), patch.clone());
        stale.main_override = Some("c".repeat(40));
        let res = promote(&patch, context.root(), &stale, &proof_env)
            .await
            .unwrap();
        assert_eq!(res["status"].as_str(), Some("stale_candidate_main_moved"));
        assert_eq!(stale.write_calls_count(), 0);

        let mut bad_patch = patch.clone();
        bad_patch.files[0] = CandidateFile {
            sha256: "d".repeat(64),
            ..bad_patch.files[0].clone()
        };
        assert!(
            promote(&bad_patch, context.root(), &stale, &proof_env)
                .await
                .is_err()
        );

        let mut unsigned = MockPublisherApi::new(context.base.clone(), patch.clone())
            .with_existing_head(Some("b".repeat(40)));
        unsigned.verified = false;
        assert!(
            promote(&patch, context.root(), &unsigned, &proof_env)
                .await
                .is_err()
        );
        assert_eq!(unsigned.write_calls_count(), 0);

        let mut stale_pr = MockPublisherApi::new(context.base.clone(), patch.clone());
        stale_pr.stale_pr = true;
        let held = promote(&patch, context.root(), &stale_pr, &proof_env)
            .await
            .unwrap();
        assert_eq!(
            held["status"].as_str(),
            Some("maintenance_existing_pr_requires_resolution")
        );
        assert_eq!(held["pullRequest"].as_u64(), Some(29));
        assert_eq!(stale_pr.write_calls_count(), 0);
    }

    #[tokio::test]
    async fn publication_resumes_lost_responses_and_merges_clean_pr() {
        let context = create_maintenance_fixture();
        let patch = publishing_candidate(&context);
        let proof_env = ProofEnvironment::default();

        for step in [
            "branch-created",
            "signed-commit",
            "pr-created",
            "labels",
            "queued",
        ] {
            let mut api = MockPublisherApi::new(context.base.clone(), patch.clone());
            api.fail_once = Some(step);
            assert!(
                promote(&patch, context.root(), &api, &proof_env)
                    .await
                    .is_err()
            );
            let resumed = promote(&patch, context.root(), &api, &proof_env)
                .await
                .unwrap();
            assert_eq!(
                resumed["status"].as_str(),
                Some("maintenance_pr_waiting_for_required_checks_and_review")
            );
        }

        let mut clean_api = MockPublisherApi::new(context.base.clone(), patch.clone());
        clean_api.clean = true;
        let merged = promote(&patch, context.root(), &clean_api, &proof_env)
            .await
            .unwrap();
        assert_eq!(merged["status"].as_str(), Some("maintenance_pr_merged"));

        let mut changed_labels = MockPublisherApi::new(context.base.clone(), patch.clone());
        changed_labels.classification_changed = true;
        changed_labels.clean = true;
        let err = promote(&patch, context.root(), &changed_labels, &proof_env)
            .await
            .unwrap_err();
        assert!(err.contains("labels changed before auto-merge"));
    }

    struct ProbeApiState {
        pr: Option<Value>,
        branch: Option<String>,
        head: Option<String>,
        deleted: bool,
        calls: Vec<(String, String)>,
    }

    struct MockSignatureProbeApi {
        fail_at: Option<&'static str>,
        preflight_existing: bool,
        state: Arc<Mutex<ProbeApiState>>,
    }

    impl MockSignatureProbeApi {
        fn new(fail_at: Option<&'static str>, preflight_existing: bool) -> Self {
            Self {
                fail_at,
                preflight_existing,
                state: Arc::new(Mutex::new(ProbeApiState {
                    pr: None,
                    branch: None,
                    head: None,
                    deleted: false,
                    calls: Vec::new(),
                })),
            }
        }
    }

    impl GitHubApi for MockSignatureProbeApi {
        async fn request(
            &self,
            path: &str,
            method: &str,
            body: Option<&Value>,
            _allow_missing: bool,
        ) -> Result<Option<Value>, String> {
            let prefix = format!("/repos/{REPOSITORY}");
            let base = "a".repeat(40);
            let commit = "b".repeat(40);
            let mut st = self.state.lock().unwrap();
            st.calls.push((method.to_owned(), path.to_owned()));

            if path == format!("{prefix}/branches/main") {
                return Ok(Some(json!({ "commit": { "sha": base } })));
            }
            if let Some(branch) = path.strip_prefix(&format!("{prefix}/git/ref/heads/")) {
                st.branch = Some(branch.to_owned());
                if self.preflight_existing && st.head.is_none() {
                    st.head = Some(base.clone());
                }
                return Ok(st.head.as_ref().map(
                    |h| json!({ "ref": format!("refs/heads/{branch}"), "object": { "sha": h } }),
                ));
            }
            if path == format!("{prefix}/git/refs") && method == "POST" {
                st.head = Some(base);
                return Ok(Some(json!({})));
            }
            if path == "/graphql" && method == "POST" {
                st.head = Some(commit.clone());
                return Ok(Some(json!({
                    "data": { "createCommitOnBranch": { "commit": { "oid": commit } } }
                })));
            }
            if path == format!("{prefix}/git/commits/{commit}") {
                return Ok(Some(json!({
                    "verification": {
                        "verified": self.fail_at != Some("verify"),
                        "reason": if self.fail_at == Some("verify") { "unsigned" } else { "valid" },
                    },
                    "parents": [{ "sha": base }],
                })));
            }
            if path == format!("{prefix}/pulls") && method == "POST" {
                let req = body.unwrap();
                let pr = json!({
                    "number": 47,
                    "state": "open",
                    "draft": true,
                    "body": req["body"],
                    "head": { "ref": st.branch, "sha": commit, "repo": { "full_name": REPOSITORY } },
                    "base": { "ref": "main", "repo": { "full_name": REPOSITORY } },
                    "labels": [],
                });
                st.pr = Some(pr.clone());
                return Ok(Some(pr));
            }
            if path == format!("{prefix}/issues/47/labels") && method == "POST" {
                let labels: Vec<Value> = body.unwrap()["labels"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|name| json!({ "name": name }))
                    .collect();
                st.pr.as_mut().unwrap()["labels"] = Value::Array(labels.clone());
                return Ok(Some(Value::Array(labels)));
            }
            if path == format!("{prefix}/pulls/47") {
                if method == "PATCH" {
                    st.pr.as_mut().unwrap()["state"] = json!("closed");
                }
                return Ok(st.pr.clone());
            }
            if st
                .branch
                .as_ref()
                .is_some_and(|b| path == format!("{prefix}/git/refs/heads/{b}"))
                && method == "DELETE"
            {
                st.deleted = true;
                st.head = None;
                return Ok(None);
            }
            Err(format!("Unexpected probe call: {method} {path}"))
        }
    }

    #[tokio::test]
    async fn signature_probe_confirms_draft_closes_pr_and_deletes_branch() {
        let api = MockSignatureProbeApi::new(None, false);
        let result = signature_probe(&api).await.unwrap();
        assert_eq!(result["status"].as_str(), Some("passed"));
        assert_eq!(result["probePullRequest"].as_u64(), Some(47));
        assert_eq!(result["temporaryPrClosed"].as_bool(), Some(true));
        assert_eq!(result["temporaryBranchCleaned"].as_bool(), Some(true));
        let st = api.state.lock().unwrap();
        assert_eq!(st.pr.as_ref().unwrap()["state"].as_str(), Some("closed"));
        assert!(st.deleted);
    }

    #[tokio::test]
    async fn signature_probe_cleans_up_on_verify_failure_and_preserves_preflight_ref() {
        let verify_fail = MockSignatureProbeApi::new(Some("verify"), false);
        assert!(signature_probe(&verify_fail).await.is_err());
        assert!(verify_fail.state.lock().unwrap().deleted);

        let preflight = MockSignatureProbeApi::new(None, true);
        let err = signature_probe(&preflight).await.unwrap_err();
        assert!(err.contains("ref already exists"));
        let st = preflight.state.lock().unwrap();
        assert!(!st.deleted);
        assert!(st.calls.iter().all(|(m, _)| m == "GET"));
    }

    #[tokio::test]
    async fn missing_pr_number_or_labels_returns_error_instead_of_panicking() {
        let valid_pr = json!({
            "number": 7,
            "node_id": "PR_node",
            "state": "open",
            "body": "marker-1",
            "head": { "sha": "abc", "ref": "br", "repo": { "full_name": REPOSITORY } },
            "base": { "ref": "main", "repo": { "full_name": REPOSITORY } },
            "labels": [],
        });
        assert!(verify_maintenance_pr(&valid_pr, "br", "abc", "marker-1").is_ok());

        let mut no_number = valid_pr.clone();
        no_number.as_object_mut().unwrap().remove("number");
        assert!(verify_maintenance_pr(&no_number, "br", "abc", "marker-1").is_err());

        let mut no_labels = valid_pr;
        no_labels.as_object_mut().unwrap().remove("labels");
        assert!(verify_maintenance_pr(&no_labels, "br", "abc", "marker-1").is_err());
        let api = MockSignatureProbeApi::new(None, false);
        assert_eq!(
            label_maintenance_pr(&no_labels, &api).await.unwrap_err(),
            "PR labels missing."
        );
    }
}
