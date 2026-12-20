//! Native compatibility check of the full selfhost stack in an owned Compose project.
//! Preserve test data across the image switch and exercise Auth/API/Storage with Rust tools only.

mod catalogue;
mod compose;
mod config;
mod diagnostics;
mod migrations;
mod phases;
mod process;
mod suites;
#[cfg(test)]
mod tests;

use super::{
    is_sha40_lower,
    runner::{ProofEnvironment, require_replay_mode},
};
use process::{CleanupTarget, cleanup_owned_resources};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
};

pub(crate) const OWNERSHIP_LABEL: &str = "org.luminovia.candidate";
pub(super) const MIGRATION_TRANSACTION_TIMEOUT_MS: i64 = 240_000;
pub(super) const MIGRATION_BATCH_TIMEOUT_MS: i64 = 900_000;
#[cfg(unix)]
pub(super) const MIGRATION_RESERVE_BYTES: u128 = 2 * 1024 * 1024 * 1024;
pub(super) const LEGACY_CLAMAV_AMD64_IMAGE: &str =
    "clamav/clamav@sha256:cc5dfc094ba3afcec914ce00a860e9263d24ac6625131fc69c943cdd2bae5f56";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CandidateScope {
    pub(crate) project: String,
    pub(crate) network: String,
    pub(crate) directory: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CandidatePorts {
    pub(crate) public: u16,
    pub(crate) api: u16,
    pub(crate) mail: u16,
}

#[derive(Debug, Clone)]
pub(crate) struct CandidateCheckOptions {
    pub(crate) baseline_root: Option<PathBuf>,
    pub(crate) candidate_root: Option<PathBuf>,
    pub(crate) baseline_commit: Option<String>,
    pub(crate) proof_output: Option<PathBuf>,
}

fn host_total_memory_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let meminfo = fs::read_to_string("/proc/meminfo").ok()?;
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
                return kb.checked_mul(1024);
            }
        }
        None
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn service_images_map(configuration: &Value) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(svcs) = configuration["services"].as_object() {
        for (name, svc) in svcs {
            if let Some(img) = svc["image"].as_str() {
                out.insert(name.clone(), img.to_owned());
            }
        }
    }
    out
}

fn link_candidate_www(scratch: &Path) -> Result<(), String> {
    let releases_candidate = scratch.join("www/releases/candidate");
    fs::create_dir_all(&releases_candidate).map_err(|e| e.to_string())?;
    fs::write(
        releases_candidate.join("index.html"),
        "<!doctype html><title>Fictional candidate fixture</title>",
    )
    .map_err(|e| e.to_string())?;
    let current = scratch.join("www/current");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("releases/candidate", &current).map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(&current).map_err(|e| e.to_string())?;
        fs::copy(
            releases_candidate.join("index.html"),
            current.join("index.html"),
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn validate_checkouts_and_proof(
    options: &CandidateCheckOptions,
    repo_root: &Path,
) -> Result<(PathBuf, PathBuf, Option<PathBuf>), String> {
    let baseline_root_raw = options
        .baseline_root
        .as_ref()
        .ok_or_else(|| "An explicit archived baseline checkout is required.".to_owned())?;
    if !baseline_root_raw.is_absolute() {
        return Err("An explicit archived baseline checkout is required.".to_owned());
    }
    let baseline_root = fs::canonicalize(baseline_root_raw)
        .map_err(|_| "Invalid baseline checkout directory.".to_owned())?;
    let candidate_root = fs::canonicalize(options.candidate_root.as_deref().unwrap_or(repo_root))
        .map_err(|_| "Invalid candidate checkout directory.".to_owned())?;

    let proof_output = if let Some(out) = &options.proof_output {
        let commit = options.baseline_commit.as_deref().unwrap_or("");
        if !is_sha40_lower(commit) || !out.is_absolute() {
            return Err("Invalid baselineCommit or non-absolute proofOutput.".to_owned());
        }
        let mut cursor = out.parent();
        while let Some(p) = cursor {
            if p.exists()
                && fs::symlink_metadata(p)
                    .map_err(|e| e.to_string())?
                    .file_type()
                    .is_symlink()
            {
                return Err("Proof output cannot traverse symlinked directories.".to_owned());
            }
            cursor = p.parent().filter(|parent| *parent != p);
        }
        let mut ancestor = out.parent();
        let mut resolved_out = out.clone();
        let mut suffix_parts = Vec::new();
        if let Some(name) = out.file_name() {
            suffix_parts.push(name.to_os_string());
        }
        while let Some(p) = ancestor {
            if let Ok(canon) = fs::canonicalize(p) {
                resolved_out = canon;
                for part in suffix_parts.iter().rev() {
                    resolved_out.push(part);
                }
                break;
            }
            if let Some(name) = p.file_name() {
                suffix_parts.push(name.to_os_string());
            }
            ancestor = p.parent().filter(|parent| *parent != p);
        }
        let repo_canon = fs::canonicalize(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
        for checkout in [repo_canon.as_path(), &candidate_root, &baseline_root] {
            let outside = match config::relative_from(checkout, &resolved_out) {
                Some(r) => {
                    let s = r.to_string_lossy();
                    s == ".." || s.starts_with("../") || s.starts_with("..\\")
                }
                None => true,
            };
            if !outside {
                return Err("Proof output must stay outside source checkouts.".to_owned());
            }
        }
        if fs::symlink_metadata(out).is_ok() {
            return Err("Refusing to overwrite an existing proof.".to_owned());
        }
        Some(out.clone())
    } else {
        None
    };

    for source in [&baseline_root, &candidate_root] {
        let meta = fs::symlink_metadata(source).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() {
            return Err("Checkout root cannot be a symlink.".to_owned());
        }
        for rel in [
            "deploy/hostinger/compose.yml",
            "deploy/hostinger/selfhost/compose.yml",
        ] {
            let fmeta = fs::symlink_metadata(source.join(rel)).map_err(|e| e.to_string())?;
            if !fmeta.is_file() || fmeta.file_type().is_symlink() {
                return Err(format!("Missing required file {rel} in checkout."));
            }
        }
    }
    for rel in ["backend/Cargo.toml", "backend/Cargo.lock"] {
        let fmeta = fs::symlink_metadata(candidate_root.join(rel)).map_err(|e| e.to_string())?;
        if !fmeta.is_file() || fmeta.file_type().is_symlink() {
            return Err(format!(
                "Missing required file {rel} in candidate checkout."
            ));
        }
    }
    Ok((baseline_root, candidate_root, proof_output))
}

fn validated_local_docker_host() -> Result<String, String> {
    let docker_host =
        env::var("DOCKER_HOST").unwrap_or_else(|_| "unix:///var/run/docker.sock".to_owned());
    if !docker_host.starts_with("unix://") && !docker_host.starts_with("npipe://") {
        let parsed = reqwest::Url::parse(&docker_host)
            .map_err(|_| "Docker context is not a supported local endpoint.".to_owned())?;
        if !matches!(parsed.scheme(), "tcp" | "http" | "https")
            || !matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
        {
            return Err("Refusing non-local DOCKER_HOST for candidate check.".to_owned());
        }
    }
    Ok(docker_host)
}

/// Start owned Compose resources, verify data before/after upgrading, and clean up owned resources.
pub(crate) async fn check_candidate(options: CandidateCheckOptions) -> Result<(), String> {
    require_replay_mode()?;
    let proof_env = ProofEnvironment::from_process();
    let repo_root = super::runner::repo_root();
    let (baseline_root, candidate_root, proof_output) =
        validate_checkouts_and_proof(&options, &repo_root)?;

    if let Some(mem) = host_total_memory_bytes()
        && mem < 6 * 1024 * 1024 * 1024
    {
        return Err(
            "Candidate checks require a separate runner with at least 6 GiB of RAM.".to_owned(),
        );
    }
    let docker_host = validated_local_docker_host()?;

    let mut rand_id = [0u8; 12];
    getrandom::fill(&mut rand_id).map_err(|e| e.to_string())?;
    let hex_id: String = rand_id.iter().map(|b| format!("{b:02x}")).collect();
    let project = format!("luminovia-portal-test-{hex_id}");
    let mut builder = tempfile::Builder::new();
    builder.prefix("luminovia-candidate-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let scratch_dir = builder
        .tempdir()
        .map_err(|e| format!("Failed to create candidate scratch: {e}"))?;
    let scratch = scratch_dir.path().to_path_buf();
    let scope = CandidateScope {
        project: project.clone(),
        network: format!("{project}-backend"),
        directory: scratch.clone(),
    };
    let environment = config::clean_candidate_environment(&docker_host);
    let compose_file = scratch.join("candidate-compose.json");
    let mut secrets: Vec<String> = Vec::new();
    let mut network_created = false;
    let mut has_configuration = false;
    let mut web_image_for_cleanup = String::new();

    let run_result = phases::execute_candidate_phases(phases::CandidateRunContext {
        baseline_root: &baseline_root,
        candidate_root: &candidate_root,
        baseline_commit: &options.baseline_commit,
        proof_output: proof_output.as_ref(),
        proof_env: &proof_env,
        scope: &scope,
        scratch: &scratch,
        compose_file: &compose_file,
        environment: &environment,
        secrets: &mut secrets,
        network_created: &mut network_created,
        has_configuration: &mut has_configuration,
        web_image_for_cleanup: &mut web_image_for_cleanup,
    })
    .await;

    if run_result.is_err() {
        diagnostics::collect_failure_diagnostics(
            &project,
            &scratch,
            &compose_file,
            &environment,
            &secrets,
        )
        .await;
    }

    let cleanup_result = cleanup_owned_resources(CleanupTarget {
        project: &project,
        network: &scope.network,
        scratch: &scratch,
        environment: &environment,
        secrets: &secrets,
        network_created,
        has_configuration,
        web_image_for_cleanup: &web_image_for_cleanup,
    })
    .await;

    if env::var("GITHUB_ACTIONS").ok().as_deref() == Some("true") {
        if let Err(ref err) = run_result {
            println!(
                "{}",
                diagnostics::format_github_actions_error_annotation(err, &secrets)
            );
        } else if let Err(ref err) = cleanup_result {
            println!(
                "{}",
                diagnostics::format_github_actions_error_annotation(err, &secrets)
            );
        }
    }

    let (mut summary, pg_proof) = run_result?;
    cleanup_result?;
    summary["cleanupPassed"] = json!(true);

    if let (Some(out_path), Some(proof)) = (proof_output, pg_proof) {
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            config::set_dir_private(parent)?;
        }
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out_path)
            .map_err(|e| format!("Failed to write proof output: {e}"))?;
        let text = serde_json::to_string_pretty(&proof).map_err(|e| e.to_string())? + "\n";
        f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    println!("{summary}");
    Ok(())
}

pub(super) async fn cli(args: &[OsString]) -> Result<(), String> {
    if args.is_empty() || (args.len() == 1 && args[0] == "--help") {
        println!(
            "Read-only by default. --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT tests a real retained-data old-to-candidate eight-service upgrade with fictional data and removes only owned resources. Requires Docker, OpenSSL and Cargo; never run on KVM1."
        );
        return Ok(());
    }
    if args.first().and_then(|s| s.to_str()) == Some("--run") {
        let rest = &args[1..];
        if rest.len() < 2 || !rest.len().is_multiple_of(2) {
            return Err(
                "Use --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT, or --help.".to_owned(),
            );
        }
        let mut baseline_root = None;
        let mut baseline_commit = None;
        let mut proof_output = None;
        let mut seen = BTreeSet::new();
        for pair in rest.as_chunks::<2>().0 {
            let k = pair[0].to_str().ok_or_else(|| "Invalid flag".to_owned())?;
            let v = pair[1].to_str().ok_or_else(|| "Invalid value".to_owned())?;
            if !seen.insert(k) {
                return Err(format!("Duplicate flag {k}"));
            }
            match k {
                "--baseline-root" => baseline_root = Some(PathBuf::from(v)),
                "--baseline-commit" => baseline_commit = Some(v.to_owned()),
                "--proof-output" => proof_output = Some(PathBuf::from(v)),
                _ => {
                    return Err(
                        "Use --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT, or --help."
                            .to_owned(),
                    );
                }
            }
        }
        return check_candidate(CandidateCheckOptions {
            baseline_root,
            candidate_root: None,
            baseline_commit,
            proof_output,
        })
        .await;
    }
    Err("Use --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT, or --help.".to_owned())
}
