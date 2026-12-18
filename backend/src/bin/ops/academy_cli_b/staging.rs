//! Port of `academy-staging-plan.mjs` and `validatePublicConfig`.

use super::licence::{ExpectedBinding, public_key_spki_der_b64url, verify_academy_licence};
use super::staging_schema::{
    PublicConfig, StagingConfig, validate_public_config, validate_public_config_schema,
    validate_staging_config,
};
use super::tools::{academy_plan, decide_registry};
use super::{
    CliError, open_nofollow_readonly, read_academy_operator_input, read_bounded_stdin,
    run_clean_cmd,
};
use luminovia_backend::hex::sha256_hex;
use luminovia_backend::sysutil::parse_environment;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;
use std::process::ExitCode;
use zip::{CompressionMethod, ZipArchive};

const SMALL_FILE_BYTES: usize = 16_384;
const MAX_FILE_BYTES: usize = 16 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 64 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: usize = MAX_TOTAL_BYTES + 1024 * 1024;
const MAX_FILES: usize = 1024;

fn read_regular_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, CliError> {
    let mut file = open_nofollow_readonly(path)
        .map_err(|_| CliError::new("Expected a single bounded regular artefact file."))?;
    let meta = file
        .metadata()
        .map_err(|_| CliError::new("Expected a single bounded regular artefact file."))?;
    #[cfg(unix)]
    let single_link = {
        use std::os::unix::fs::MetadataExt;
        meta.nlink() == 1
    };
    #[cfg(not(unix))]
    let single_link = true;
    if !meta.is_file() || !single_link || meta.len() < 1 || meta.len() > limit as u64 {
        return Err(CliError::new(
            "Expected a single bounded regular artefact file.",
        ));
    }
    let mut buf = Vec::with_capacity(meta.len() as usize);
    file.read_to_end(&mut buf)
        .map_err(|_| CliError::new("An artefact file changed during preflight."))?;
    let after = file
        .metadata()
        .map_err(|_| CliError::new("An artefact file changed during preflight."))?;
    if buf.len() != meta.len() as usize
        || super::metadata_identity(&meta) != super::metadata_identity(&after)
    {
        return Err(CliError::new("An artefact file changed during preflight."));
    }
    Ok(buf)
}

pub struct VerifiedRelease {
    pub manifest: Value,
    pub licence_state: String,
    pub limits: Value,
    pub first_module: String,
    pub files: BTreeMap<String, Vec<u8>>,
}

/// Verify a packaged customer browser release (`manifest.json`, `academy-browser.zip`,
/// detached Ed25519 signature, and signed Academy licence).
pub async fn verify_academy_browser_release(
    directory: &Path,
    signature: &str,
    licence: &str,
    licence_public_key_pem: &str,
    release_public_key_pem: &str,
    expected: &ExpectedBinding,
    observed_ms: Option<i64>,
) -> Result<VerifiedRelease, CliError> {
    if !directory.is_absolute() || !directory.is_dir() {
        return Err(CliError::new("An absolute package directory is required."));
    }
    let mut entries = fs::read_dir(directory)
        .map_err(|_| CliError::new("An absolute package directory is required."))?
        .filter_map(|e| {
            e.ok()
                .map(|de| de.file_name().to_string_lossy().into_owned())
        })
        .collect::<Vec<_>>();
    entries.sort();
    if entries != ["academy-browser.zip", "manifest.json"] {
        return Err(CliError::new("Unexpected files in the package directory."));
    }
    let manifest_bytes = read_regular_bounded(&directory.join("manifest.json"), MAX_FILE_BYTES)?;
    let manifest_str = std::str::from_utf8(&manifest_bytes)
        .map_err(|_| CliError::new("Invalid customer browser package metadata."))?;
    let mut manifest_fields = Map::new();
    manifest_fields.insert("wire".to_owned(), Value::String(manifest_str.to_owned()));
    let parsed_manifest = decide_registry("browser-manifest", &manifest_fields, None).await?;
    let wire = parsed_manifest
        .get("wire")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::new("Invalid customer browser package metadata."))?;
    let manifest: Value = serde_json::from_str(wire)
        .map_err(|_| CliError::new("Invalid customer browser package metadata."))?;
    let raw_manifest: Value = serde_json::from_str(manifest_str)
        .map_err(|_| CliError::new("Invalid customer browser package metadata."))?;
    if raw_manifest != manifest {
        return Err(CliError::new("Invalid customer browser package metadata."));
    }

    let verified_licence =
        verify_academy_licence(licence, licence_public_key_pem, expected, observed_ms, None)
            .await?;
    let licence_state = verified_licence["state"]
        .as_str()
        .ok_or_else(|| CliError::new("academy_licence_rejected"))?
        .to_owned();
    let terms = &verified_licence["terms"];
    if terms["installation_id"] != manifest["installationId"]
        || terms["edition"] != manifest["edition"]
        || terms["release_commit"] != manifest["sourceRevision"]
    {
        return Err(CliError::new("academy_browser_release_binding"));
    }
    if signature.len() != 86
        || !signature
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(CliError::new("academy_browser_release_signature"));
    }
    let release_pub_b64 = public_key_spki_der_b64url(release_public_key_pem)
        .map_err(|_| CliError::new("academy_browser_release_key"))?;
    let mut proof_fields = Map::new();
    proof_fields.insert(
        "manifest_sha256".to_owned(),
        Value::String(sha256_hex(&manifest_bytes)),
    );
    proof_fields.insert(
        "licence_sha256".to_owned(),
        Value::String(sha256_hex(licence.as_bytes())),
    );
    proof_fields.insert("signature".to_owned(), Value::String(signature.to_owned()));
    proof_fields.insert("public_key".to_owned(), Value::String(release_pub_b64));
    let proof = decide_registry("browser-release", &proof_fields, None).await?;
    if proof.get("verified").and_then(Value::as_bool) != Some(true) {
        return Err(CliError::new("academy_browser_release_signature"));
    }

    let archive = read_regular_bounded(&directory.join("academy-browser.zip"), MAX_ARCHIVE_BYTES)?;
    if Some(sha256_hex(&archive).as_str()) != manifest["archive"]["sha256"].as_str() {
        return Err(CliError::new(
            "Customer browser archive checksum does not match.",
        ));
    }

    let manifest_files = manifest["files"]
        .as_array()
        .ok_or_else(|| CliError::new("Customer browser inventory does not match."))?;
    let mut zip = ZipArchive::new(Cursor::new(&archive))
        .map_err(|_| CliError::new("Customer browser inventory does not match."))?;
    if zip.len() != manifest_files.len()
        || zip.len() > MAX_FILES
        || zip.has_duplicate_names()
        || zip.has_overlapping_entries().unwrap_or(true)
    {
        return Err(CliError::new("Customer browser inventory does not match."));
    }
    let mut files = BTreeMap::new();
    let mut total_bytes = 0usize;
    let mut seen_lower = HashSet::new();
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|_| CliError::new("Customer browser inventory does not match."))?;
        if entry.compression() != CompressionMethod::Stored
            || entry.encrypted()
            || !entry.is_file()
            || entry.size() < 1
            || entry.size() > MAX_FILE_BYTES as u64
        {
            return Err(CliError::new("Customer browser inventory does not match."));
        }
        let rel = {
            let name = entry
                .name()
                .map_err(|_| CliError::new("Customer browser inventory does not match."))?;
            name.strip_prefix("browser/")
                .ok_or_else(|| CliError::new("Customer browser inventory does not match."))?
                .to_owned()
        };
        if !seen_lower.insert(rel.to_ascii_lowercase()) {
            return Err(CliError::new("Customer browser inventory does not match."));
        }
        let mut buf = Vec::with_capacity(entry.size() as usize);
        entry
            .read_to_end(&mut buf)
            .map_err(|_| CliError::new("Customer browser inventory does not match."))?;
        total_bytes = total_bytes
            .checked_add(buf.len())
            .filter(|t| *t <= MAX_TOTAL_BYTES)
            .ok_or_else(|| CliError::new("Customer browser inventory does not match."))?;
        files.insert(rel, buf);
    }

    let computed_records: Vec<Value> = files
        .iter()
        .map(|(path, bytes)| {
            json!({
                "path": path,
                "sha256": sha256_hex(bytes),
                "bytes": bytes.len(),
            })
        })
        .collect();
    if &Value::Array(computed_records) != manifest.get("files").unwrap_or(&Value::Null) {
        return Err(CliError::new("Customer browser inventory does not match."));
    }

    let first_module = terms["modules"][0]
        .as_str()
        .ok_or_else(|| CliError::new("academy_licence_rejected"))?
        .to_owned();
    Ok(VerifiedRelease {
        manifest,
        licence_state,
        limits: terms["limits"].clone(),
        first_module,
        files,
    })
}

fn match_browser_key(files: &BTreeMap<String, Vec<u8>>, key: &str) -> Result<(), CliError> {
    for (path, bytes) in files {
        if !path.starts_with("assets/") || !path.ends_with(".js") {
            continue;
        }
        let Ok(source) = std::str::from_utf8(bytes) else {
            return Err(CliError::new("academy_staging_browser_key_mismatch"));
        };
        if ['"', '\'', '`']
            .into_iter()
            .any(|delim| source.contains(&format!("{delim}{key}{delim}")))
        {
            return Ok(());
        }
    }
    Err(CliError::new("academy_staging_browser_key_mismatch"))
}

pub struct StagingPlanInput<'a> {
    pub config: StagingConfig,
    pub public_config: PublicConfig,
    pub directory: &'a Path,
    pub signature: &'a str,
    pub licence: &'a str,
    pub licence_public_key_pem: &'a str,
    pub release_public_key_pem: &'a str,
    pub now_ms: Option<i64>,
    pub verify_inactive_renewal: bool,
}

/// Produce the verified offline Academy staging plan without secrets.
pub async fn plan_academy_staging(input: StagingPlanInput<'_>) -> Result<Value, CliError> {
    validate_staging_config(&input.config)?;
    validate_public_config_schema(&input.public_config)?;
    let staging = json!({
        "public_url": input.public_config.vite_supabase_url,
        "config": input.config,
    });
    let infra = academy_plan("--plan-academy-staging", &staging).await?;
    validate_public_config(
        infra.get("api").and_then(Value::as_str),
        Some(&input.public_config.vite_supabase_publishable_key),
        true,
    )?;

    let expected = ExpectedBinding {
        installation_id: input.config.installation_id.clone(),
        edition: input.config.edition.clone(),
        release_commit: input.config.release_commit.clone(),
    };
    let release = verify_academy_browser_release(
        input.directory,
        input.signature,
        input.licence,
        input.licence_public_key_pem,
        input.release_public_key_pem,
        &expected,
        input.now_ms,
    )
    .await?;
    match_browser_key(
        &release.files,
        &input.public_config.vite_supabase_publishable_key,
    )?;

    let payload = json!({
        "public_url": input.public_config.vite_supabase_url,
        "config": input.config,
        "verified": {
            "installation_id": release.manifest["installationId"],
            "edition": release.manifest["edition"],
            "source_revision": release.manifest["sourceRevision"],
            "package_lock_sha256": release.manifest["packageLockSha256"],
            "archive_sha256": release.manifest["archive"]["sha256"],
            "licence_state": release.licence_state,
            "browser_public_key_sha256": sha256_hex(input.public_config.vite_supabase_publishable_key.as_bytes()),
            "backend": release.manifest["backend"],
            "name": release.manifest["name"],
            "language": release.manifest["defaultLanguage"],
            "limits": release.limits,
            "first_module": release.first_module,
            "renewal": input.verify_inactive_renewal,
        },
    });
    let res = academy_plan("--plan-academy-staging", &payload).await?;
    if res["plan"]["state"].as_str() != Some("offline-preflight-verified")
        || !res["standard"].is_boolean()
    {
        return Err(CliError::new("academy_plan_invalid"));
    }
    Ok(res["plan"].clone())
}

async fn run_host_preflight(
    runtime_root: &str,
    target_path: &str,
    public_env_path: &str,
    plan: &Value,
) -> Result<Value, CliError> {
    let ops_bin =
        std::env::current_exe().map_err(|_| CliError::new("academy_staging_host_preflight"))?;
    let plan_bytes =
        serde_json::to_vec(plan).map_err(|_| CliError::new("academy_staging_host_preflight"))?;
    let path_env = std::env::var("PATH").unwrap_or_default();
    let (status, stdout, _) = run_clean_cmd(
        &ops_bin,
        &[
            "--academy-host-preflight",
            "--root",
            runtime_root,
            "--target",
            target_path,
            "--public-env",
            public_env_path,
            "--plan",
            "-",
        ],
        None,
        &[("PATH", &path_env)],
        Some(&plan_bytes),
        60_000,
    )
    .await?;
    let report: Value = serde_json::from_slice(&stdout)
        .map_err(|_| CliError::new("academy_staging_host_preflight"))?;
    if status != 0 && report.get("status").and_then(Value::as_str) != Some("blocked") {
        return Err(CliError::new("academy_staging_host_preflight"));
    }
    Ok(report)
}

// ---------------------------------------------------------------------------
// CLI dispatchers
// ---------------------------------------------------------------------------

pub async fn run_academy_read_operator_input_cli(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --academy-read-operator-input <path> [limit]");
        return ExitCode::SUCCESS;
    }
    let (path, limit) = match args {
        [p] => (p.as_str(), SMALL_FILE_BYTES),
        [p, lim] => match lim.parse::<usize>() {
            Ok(n) if n > 0 && n <= 16 * 1024 * 1024 => (p.as_str(), n),
            _ => {
                eprintln!("academy_staging_input_file");
                return ExitCode::FAILURE;
            }
        },
        _ => {
            eprintln!("academy_staging_input_file");
            return ExitCode::FAILURE;
        }
    };
    match read_academy_operator_input(Path::new(path), limit) {
        Ok(bytes) => {
            use std::io::Write;
            let _ = std::io::stdout().lock().write_all(&bytes);
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

pub async fn run_academy_staging_plan_cli(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --academy-staging-plan <TARGET_JSON> <PUBLIC_ENV> <PACKAGE_DIR> <RELEASE_SIG> <LICENCE> <LICENCE_PUBLIC_KEY> <RELEASE_PUBLIC_KEY> [--check-host <RUNTIME_ROOT>]"
        );
        return ExitCode::SUCCESS;
    }
    if args == ["--stdin-json"] {
        match staging_plan_stdin().await {
            Ok(val) => {
                println!("{val}");
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("{err}");
                return ExitCode::FAILURE;
            }
        }
    }
    match staging_plan_cli_impl(args).await {
        Ok((output, exit_code)) => {
            println!("{output}");
            ExitCode::from(exit_code)
        }
        Err(err) => {
            let reason = if err.code.starts_with("academy_staging_")
                && err.code[16..]
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'_')
            {
                format!(" ({})", err.code)
            } else {
                String::new()
            };
            eprintln!(
                "Academy staging plan rejected{reason}. Check TARGET_JSON PUBLIC_ENV PACKAGE_DIR RELEASE_SIG LICENCE LICENCE_PUBLIC_KEY RELEASE_PUBLIC_KEY [--check-host RUNTIME_ROOT]."
            );
            ExitCode::FAILURE
        }
    }
}

async fn staging_plan_stdin() -> Result<Value, CliError> {
    let bytes = read_bounded_stdin(512 * 1024)?;
    #[derive(Deserialize)]
    struct StdinReq {
        config: StagingConfig,
        #[serde(rename = "publicConfig")]
        public_config: PublicConfig,
        directory: String,
        signature: String,
        licence: String,
        #[serde(rename = "licencePublicKey")]
        licence_public_key: String,
        #[serde(rename = "releasePublicKey")]
        release_public_key: String,
        now: Option<i64>,
        #[serde(rename = "verifyInactiveRenewal", default)]
        verify_inactive_renewal: bool,
    }
    let req: StdinReq =
        serde_json::from_slice(&bytes).map_err(|_| CliError::new("academy_staging_usage"))?;
    plan_academy_staging(StagingPlanInput {
        config: req.config,
        public_config: req.public_config,
        directory: Path::new(&req.directory),
        signature: &req.signature,
        licence: &req.licence,
        licence_public_key_pem: &req.licence_public_key,
        release_public_key_pem: &req.release_public_key,
        now_ms: req.now,
        verify_inactive_renewal: req.verify_inactive_renewal,
    })
    .await
}

async fn staging_plan_cli_impl(args: &[String]) -> Result<(String, u8), CliError> {
    let (positional, check_host) = match args.len() {
        7 => (&args[..7], None),
        9 if args[7] == "--check-host" && Path::new(&args[8]).is_absolute() => {
            (&args[..7], Some(args[8].as_str()))
        }
        _ => return Err(CliError::new("academy_staging_usage")),
    };
    let read_text = |p: &str| -> Result<String, CliError> {
        let bytes = read_academy_operator_input(Path::new(p), SMALL_FILE_BYTES)?;
        String::from_utf8(bytes).map_err(|_| CliError::new("academy_staging_input_file"))
    };
    let config_raw = read_text(&positional[0])?;
    let pub_raw = read_text(&positional[1])?;
    let sig_raw = read_text(&positional[3])?;
    let lic_raw = read_text(&positional[4])?;
    let lic_key = read_text(&positional[5])?;
    let rel_key = read_text(&positional[6])?;

    let config: StagingConfig = serde_json::from_str(&config_raw)
        .map_err(|_| CliError::new("academy_staging_config_invalid"))?;
    let pub_map = parse_environment(&pub_raw, &[])
        .map_err(|_| CliError::new("academy_staging_public_config_invalid"))?;
    if pub_map.len() != 2 {
        return Err(CliError::new("academy_staging_public_config_invalid"));
    }
    let public_config = PublicConfig {
        vite_supabase_url: pub_map
            .get("VITE_SUPABASE_URL")
            .cloned()
            .ok_or_else(|| CliError::new("academy_staging_public_config_invalid"))?,
        vite_supabase_publishable_key: pub_map
            .get("VITE_SUPABASE_PUBLISHABLE_KEY")
            .cloned()
            .ok_or_else(|| CliError::new("academy_staging_public_config_invalid"))?,
    };

    let plan = plan_academy_staging(StagingPlanInput {
        config: config.clone(),
        public_config: public_config.clone(),
        directory: Path::new(&positional[2]),
        signature: sig_raw.trim(),
        licence: lic_raw.trim(),
        licence_public_key_pem: &lic_key,
        release_public_key_pem: &rel_key,
        now_ms: None,
        verify_inactive_renewal: false,
    })
    .await?;

    if let Some(root) = check_host {
        let host = run_host_preflight(root, &positional[0], &positional[1], &plan).await?;
        let blocked = host.get("status").and_then(Value::as_str) == Some("blocked");
        let mut combined = plan
            .as_object()
            .cloned()
            .ok_or_else(|| CliError::new("academy_plan_invalid"))?;
        combined.insert("host".to_owned(), host);
        let out = serde_json::to_string_pretty(&Value::Object(combined))
            .map_err(|_| CliError::new("academy_plan_invalid"))?;
        Ok((out, if blocked { 1 } else { 0 }))
    } else {
        let out = serde_json::to_string_pretty(&plan)
            .map_err(|_| CliError::new("academy_plan_invalid"))?;
        Ok((out, 0))
    }
}
