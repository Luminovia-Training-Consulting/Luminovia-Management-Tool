//! Read-only public ingress verification for a signed Academy target.
//!
//! Ported from `scripts/academy-check-public.mjs` and staging plan checks from
//! `scripts/academy-staging-plan.mjs` needed by `check-public` & `install-browser`.

use super::AcademyError;
use super::browser_inventory::{ACADEMY_NOTICES_PATH, ACADEMY_SBOM_PATH};
use super::browser_package::{
    BrowserReleaseCheck, VerifiedRelease, match_browser_key, verify_academy_browser_release,
};
use super::common::{
    RESERVED_ORIGINS, academy_operator_bin, academy_plan, parse_env_bytes, read_handoff_bounded,
    run_binary_clean, validate_public_config,
};
use super::crypto_tools::verify_academy_runtime_handoff;
use super::draft_schema::{is_valid_domain_labels, is_valid_reference, is_valid_time_zone};
use jiff::Timestamp;
use luminovia_backend::hex::{is_lower_hex, sha256_hex};
use luminovia_backend::identifiers::is_uuid_any_case;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::ExitCode;

const CLIENT_PATHS: &[&str] = &["api/client.ts", "api/client.py"];
const SHELL_PATHS: &[&str] = &["/", "/auth/callback", "/auth/password"];
const UNCACHED_PATHS: &[&str] = &["/index.html", "/manifest.webmanifest?package=1", "/sw.js"];

pub struct StagingResult {
    pub plan: Value,
    pub files: BTreeMap<String, Vec<u8>>,
    pub standard: bool,
}

fn validate_config_and_public(
    config: &Value,
    public_config: &BTreeMap<String, String>,
) -> Result<(String, String, String), AcademyError> {
    let err = |msg: &'static str| AcademyError::new("academy_staging_trust_inputs", msg);
    let obj = config.as_object().ok_or_else(|| err("invalid config"))?;
    if obj.get("version").and_then(Value::as_u64) != Some(1) {
        return Err(err("invalid config version"));
    }
    let inst_id = obj
        .get("installation_id")
        .and_then(Value::as_str)
        .filter(|id| is_uuid_any_case(id))
        .ok_or_else(|| err("invalid installation_id"))?
        .to_owned();
    let edition = obj
        .get("edition")
        .and_then(Value::as_str)
        .filter(|e| matches!(*e, "customer-self-hosted" | "customer-managed"))
        .ok_or_else(|| err("invalid edition"))?
        .to_owned();
    let commit = obj
        .get("release_commit")
        .and_then(Value::as_str)
        .filter(|c| is_lower_hex(c, 40))
        .ok_or_else(|| err("invalid release_commit"))?
        .to_owned();
    let time_zone = obj
        .get("time_zone")
        .and_then(Value::as_str)
        .ok_or_else(|| err("invalid time_zone"))?;
    if !is_valid_time_zone(time_zone) {
        return Err(err("invalid time_zone"));
    }
    if !matches!(
        obj.get("tls").and_then(Value::as_str),
        Some("acme" | "operator-terminated")
    ) {
        return Err(err("invalid tls"));
    }
    if let Some(smtp) = obj.get("smtp").and_then(Value::as_object)
        && smtp.get("mode").and_then(Value::as_str) == Some("provider")
    {
        let host = smtp.get("host").and_then(Value::as_str).unwrap_or("");
        if host.len() > 253
            || !is_valid_domain_labels(host)
            || ["localhost", "local", "internal", "test", "invalid", "onion"]
                .iter()
                .any(|s| host.ends_with(&format!(".{s}")))
        {
            return Err(err("invalid smtp host"));
        }
    }
    let pub_url = public_config
        .get("VITE_SUPABASE_URL")
        .filter(|s| s.len() <= 300)
        .ok_or_else(|| err("missing VITE_SUPABASE_URL"))?;
    let pub_key = public_config
        .get("VITE_SUPABASE_PUBLISHABLE_KEY")
        .filter(|k| k.len() <= 2048)
        .ok_or_else(|| err("missing VITE_SUPABASE_PUBLISHABLE_KEY"))?;
    let valid_key_shape = pub_key.strip_prefix("sb_publishable_").is_some_and(|r| {
        (16..=128).contains(&r.len())
            && r.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    }) || (pub_key.starts_with("eyJ") && {
        let mut parts = pub_key.split('.');
        (0..3).all(|_| {
            parts.next().is_some_and(|p| {
                !p.is_empty()
                    && p.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            })
        }) && parts.next().is_none()
    });
    if !valid_key_shape {
        return Err(err("invalid publishable key"));
    }
    let _ = is_valid_reference;
    let _ = pub_url;
    Ok((inst_id, edition, commit))
}

/// A staged browser package directory with its detached signature, licence
/// envelope, and the trusted licence/release verification keys.
#[derive(Clone, Copy)]
pub struct SignedRelease<'a> {
    pub directory: &'a Path,
    pub signature: &'a str,
    pub licence: &'a str,
    pub licence_public_key: &'a [u8],
    pub release_public_key: &'a [u8],
}

/// Plan staging and verify the signed browser package against the target config.
pub fn plan_academy_staging(
    config: &Value,
    public_config: &BTreeMap<String, String>,
    release: SignedRelease<'_>,
    now_ms: Option<i64>,
    verify_inactive_renewal: bool,
) -> Result<StagingResult, AcademyError> {
    let SignedRelease {
        directory,
        signature,
        licence,
        licence_public_key,
        release_public_key,
    } = release;
    let (inst_id, edition, commit) = validate_config_and_public(config, public_config)?;
    let pub_url = public_config
        .get("VITE_SUPABASE_URL")
        .map(String::as_str)
        .unwrap_or("");
    let pub_key = public_config
        .get("VITE_SUPABASE_PUBLISHABLE_KEY")
        .map(String::as_str)
        .unwrap_or("");
    let staging = json!({
        "public_url": pub_url,
        "config": config,
    });
    let infra = academy_plan("--plan-academy-staging", &staging)?;
    validate_public_config(
        infra.get("api").and_then(Value::as_str),
        Some(pub_key),
        true,
    )?;
    let VerifiedRelease {
        manifest,
        licence_state,
        files,
        limits,
        first_module,
    } = verify_academy_browser_release(&BrowserReleaseCheck {
        directory,
        licence,
        licence_public_key,
        release_public_key,
        signature,
        expected_installation_id: &inst_id,
        expected_edition: &edition,
        expected_release_commit: &commit,
        now_ms,
    })?;
    match_browser_key(&files, pub_key)?;
    let mut final_req = staging;
    final_req["verified"] = json!({
        "installation_id": manifest.installation_id,
        "edition": manifest.edition,
        "source_revision": manifest.source_revision,
        "package_lock_sha256": manifest.package_lock_sha256,
        "archive_sha256": manifest.archive.sha256,
        "licence_state": licence_state,
        "browser_public_key_sha256": sha256_hex(pub_key.as_bytes()),
        "backend": manifest.backend,
        "name": manifest.name,
        "language": manifest.default_language,
        "limits": limits,
        "first_module": first_module,
        "renewal": verify_inactive_renewal,
    });
    let result = academy_plan("--plan-academy-staging", &final_req)?;
    let plan = result["plan"].clone();
    let standard = result["standard"]
        .as_bool()
        .ok_or_else(|| AcademyError::new("academy_plan_invalid", "academy_plan_invalid"))?;
    if plan.get("state").and_then(Value::as_str) != Some("offline-preflight-verified") {
        return Err(AcademyError::new(
            "academy_plan_invalid",
            "academy_plan_invalid",
        ));
    }
    Ok(StagingResult {
        plan,
        files,
        standard,
    })
}

fn extract_entry_assets(shell_html: &str) -> Result<Vec<String>, AcademyError> {
    let mut assets = BTreeSet::new();
    for attr in ["src=\"/assets/", "href=\"/assets/"] {
        let mut rest = shell_html;
        while let Some(pos) = rest.find(attr) {
            let after = &rest[pos + attr.len() - "assets/".len()..];
            if let Some(end) = after.find('"') {
                assets.insert(after[..end].to_owned());
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
    }
    if assets.is_empty() || assets.len() > 16 {
        return Err(AcademyError::new(
            "entry_assets",
            "academy_public_entry_assets",
        ));
    }
    Ok(assets.into_iter().collect())
}

pub fn build_public_probes(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<Value>, AcademyError> {
    let shell_bytes = files
        .get("index.html")
        .ok_or_else(|| AcademyError::new("trust_inputs", "academy_public_trust_inputs"))?;
    let shell = std::str::from_utf8(shell_bytes)
        .map_err(|_| AcademyError::new("trust_inputs", "academy_public_trust_inputs"))?;
    let entry_assets = extract_entry_assets(shell)?;
    let mut probe_map: BTreeMap<String, &str> = BTreeMap::new();
    for p in SHELL_PATHS {
        probe_map.insert((*p).to_owned(), "index.html");
    }
    for p in UNCACHED_PATHS {
        let name = p.trim_start_matches('/').split('?').next().unwrap_or("");
        probe_map.insert((*p).to_owned(), name);
    }
    probe_map.insert("/api/openapi.json".to_owned(), "api/openapi.json");
    for p in CLIENT_PATHS.iter().copied().chain([
        ACADEMY_SBOM_PATH,
        ACADEMY_NOTICES_PATH,
        "api/workflows.json",
    ]) {
        if files.contains_key(p) {
            probe_map.insert(format!("/{p}"), p);
        }
    }
    for asset in &entry_assets {
        probe_map.insert(format!("/{asset}"), asset.as_str());
    }
    let mut probes = Vec::with_capacity(probe_map.len());
    for (path, file_name) in probe_map {
        let bytes = files
            .get(file_name)
            .ok_or_else(|| AcademyError::new("trust_inputs", "academy_public_trust_inputs"))?;
        probes.push(json!({
            "path": path,
            "size": bytes.len(),
            "digest": sha256_hex(bytes),
        }));
    }
    Ok(probes)
}

pub async fn check_academy_public(
    handoff: &[u8],
    handoff_public_key: &[u8],
    config: &Value,
    public_config: &BTreeMap<String, String>,
    release: SignedRelease<'_>,
) -> Result<Value, AcademyError> {
    let SignedRelease {
        directory,
        signature,
        licence,
        licence_public_key,
        release_public_key,
    } = release;
    let handoff_owned = handoff.to_vec();
    let hk_owned = handoff_public_key.to_vec();
    let config_owned = config.clone();
    let pub_owned = public_config.clone();
    let dir_owned = directory.to_path_buf();
    let sig_owned = signature.to_owned();
    let lic_owned = licence.to_owned();
    let lk_owned = licence_public_key.to_vec();
    let rk_owned = release_public_key.to_vec();

    let (target, handoff_digest, staging) = tokio::task::spawn_blocking(move || {
        let (target, handoff_digest) = verify_academy_runtime_handoff(&handoff_owned, &hk_owned)
            .map_err(|_| AcademyError::new("trust_inputs", "academy_public_trust_inputs"))?;
        let expected = academy_plan(
            "--describe-academy-runtime",
            &json!([
                target["runtime_directory"],
                target["portal_origin"],
                target["installation_id"],
                target["edition"],
            ]),
        )
        .map_err(|_| AcademyError::new("trust_inputs", "academy_public_trust_inputs"))?;
        let origin = expected
            .get("portal_origin")
            .and_then(Value::as_str)
            .unwrap_or("");
        const IDENTITY_FIELDS: &[&str] = &[
            "installation_id",
            "edition",
            "portal_origin",
            "api_base_url",
            "compose_project",
            "backend_network",
            "data_directory",
            "backup_directory",
        ];
        if RESERVED_ORIGINS.contains(&origin)
            || target.get("portal_origin").and_then(Value::as_str) != Some(origin)
            || !IDENTITY_FIELDS
                .iter()
                .all(|f| config_owned.get(*f) == expected.get(*f))
        {
            return Err(AcademyError::new("target", "academy_public_target"));
        }
        let staging = plan_academy_staging(
            &config_owned,
            &pub_owned,
            SignedRelease {
                directory: &dir_owned,
                signature: &sig_owned,
                licence: &lic_owned,
                licence_public_key: &lk_owned,
                release_public_key: &rk_owned,
            },
            None,
            false,
        )
        .map_err(|e| {
            if e.code == "target" {
                e
            } else {
                AcademyError::new("trust_inputs", "academy_public_trust_inputs")
            }
        })?;
        Ok((target, handoff_digest, staging))
    })
    .await
    .map_err(|_| AcademyError::new("trust_inputs", "academy_public_trust_inputs"))??;

    let origin_url = staging
        .plan
        .pointer("/browser/origin")
        .and_then(Value::as_str)
        .ok_or_else(|| AcademyError::new("trust_inputs", "academy_public_trust_inputs"))?
        .to_owned();
    let parsed_origin = reqwest::Url::parse(&origin_url)
        .map_err(|_| AcademyError::new("trust_inputs", "academy_public_trust_inputs"))?;
    let hostname = parsed_origin
        .host_str()
        .ok_or_else(|| AcademyError::new("trust_inputs", "academy_public_trust_inputs"))?
        .to_owned();

    let resolved = tokio::net::lookup_host((hostname.as_str(), 443))
        .await
        .map_err(|_| AcademyError::new("dns", "academy_public_dns"))?;
    let mut unique_ips = Vec::new();
    for addr in resolved {
        let ip_str = addr.ip().to_string();
        if !unique_ips.contains(&ip_str) {
            unique_ips.push(ip_str);
        }
    }
    if unique_ips.is_empty() || unique_ips.len() > 8 {
        return Err(AcademyError::new("addresses", "academy_public_addresses"));
    }

    let probes = build_public_probes(&staging.files)?;
    let addr_count = unique_ips.len();
    let key_val = public_config
        .get("VITE_SUPABASE_PUBLISHABLE_KEY")
        .cloned()
        .unwrap_or_default();
    let tls_mode = staging
        .plan
        .pointer("/infrastructure/tls")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let inst_id = target["installation_id"].as_str().unwrap_or("").to_owned();
    let edition = target["edition"].as_str().unwrap_or("").to_owned();
    let input = json!({
        "host": hostname,
        "addresses": unique_ips,
        "probes": probes,
        "installation_id": inst_id,
        "edition": edition,
        "tls": tls_mode,
        "standard": staging.standard,
        "key": key_val,
    });
    tokio::task::spawn_blocking(move || {
        let bin = academy_operator_bin()
            .map_err(|_| AcademyError::new("transport", "academy_public_transport"))?;
        let wire = serde_json::to_vec(&input)
            .map_err(|_| AcademyError::new("transport", "academy_public_transport"))?;
        let (status, stdout, stderr) =
            run_binary_clean(&bin, &["--check-public"], &[], Some(&wire))
                .map_err(|_| AcademyError::new("transport", "academy_public_transport"))?;
        let expected_out = format!("{addr_count}\n");
        if status != 0 || !stderr.is_empty() || stdout != expected_out.as_bytes() {
            let err_str = String::from_utf8_lossy(&stderr);
            let reason = err_str
                .trim()
                .strip_prefix("academy_public_")
                .filter(|r| {
                    !r.is_empty()
                        && r.len() <= 40
                        && r.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                })
                .unwrap_or("transport");
            return Err(AcademyError::new(
                "academy_public",
                format!("academy_public_{reason}"),
            ));
        }
        Ok(())
    })
    .await
    .map_err(|_| AcademyError::new("transport", "academy_public_transport"))??;

    Ok(json!({
        "version": 1,
        "status": "public_ingress_verified",
        "checked_at": Timestamp::now().to_string(),
        "installation_id": target["installation_id"],
        "edition": target["edition"],
        "portal_origin": origin_url,
        "source_revision": staging.plan["release"]["source_revision"],
        "handoff_sha256": handoff_digest,
        "archive_sha256": staging.plan["release"]["archive_sha256"],
        "public_dns_address_count": addr_count,
        "tls_mode": tls_mode,
        "http_redirect": if tls_mode == "acme" { "verified" } else { "operator_check_required" },
    }))
}

/// CLI entrypoint for `--academy-check-public`.
pub async fn run(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --academy-check-public <handoff> <handoffKey> <config> <publicEnv> <directory> <signature> <licence> <licenceKey> <releaseKey>"
        );
        return ExitCode::SUCCESS;
    }
    if args.len() != 9 {
        eprintln!("Academy public ingress could not be verified (academy_public_usage).");
        return ExitCode::FAILURE;
    }
    let loaded = tokio::task::spawn_blocking({
        let a = args.to_vec();
        move || -> Result<_, AcademyError> {
            let handoff = read_handoff_bounded(Path::new(&a[0]), true)?;
            let handoff_key = read_handoff_bounded(Path::new(&a[1]), false)?;
            let cfg_bytes = read_handoff_bounded(Path::new(&a[2]), true)?;
            let config: Value = serde_json::from_slice(&cfg_bytes)
                .map_err(|_| AcademyError::new("trust_inputs", "academy_public_trust_inputs"))?;
            let public_config = parse_env_bytes(&read_handoff_bounded(Path::new(&a[3]), false)?)?;
            let sig = String::from_utf8(read_handoff_bounded(Path::new(&a[5]), false)?)
                .map_err(|_| AcademyError::new("trust_inputs", "academy_public_trust_inputs"))?;
            let lic = String::from_utf8(read_handoff_bounded(Path::new(&a[6]), true)?)
                .map_err(|_| AcademyError::new("trust_inputs", "academy_public_trust_inputs"))?;
            let lic_key = read_handoff_bounded(Path::new(&a[7]), false)?;
            let rel_key = read_handoff_bounded(Path::new(&a[8]), false)?;
            Ok((
                handoff,
                handoff_key,
                config,
                public_config,
                std::path::PathBuf::from(&a[4]),
                sig.trim().to_owned(),
                lic.trim().to_owned(),
                lic_key,
                rel_key,
            ))
        }
    })
    .await;
    let inputs = match loaded {
        Ok(Ok(v)) => v,
        _ => {
            eprintln!(
                "Academy public ingress could not be verified (academy_public_trust_inputs)."
            );
            return ExitCode::FAILURE;
        }
    };
    match check_academy_public(
        &inputs.0,
        &inputs.1,
        &inputs.2,
        &inputs.3,
        SignedRelease {
            directory: &inputs.4,
            signature: &inputs.5,
            licence: &inputs.6,
            licence_public_key: &inputs.7,
            release_public_key: &inputs.8,
        },
    )
    .await
    {
        Ok(receipt) => {
            if let Ok(pretty) = serde_json::to_string_pretty(&receipt) {
                println!("{pretty}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            let reason = if e.message.starts_with("academy_public_") {
                e.message
            } else {
                "academy_public_trust_inputs".to_owned()
            };
            eprintln!("Academy public ingress could not be verified ({reason}).");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_entry_assets_and_builds_probes() {
        let mut files = BTreeMap::new();
        files.insert(
            "index.html".to_owned(),
            br#"<!doctype html><script src="/assets/index-12345678.js"></script><link href="/assets/app-abcdef12.css">"#.to_vec(),
        );
        files.insert("manifest.webmanifest".to_owned(), b"{}".to_vec());
        files.insert("sw.js".to_owned(), b"//sw".to_vec());
        files.insert("api/openapi.json".to_owned(), b"{}".to_vec());
        files.insert("api/client.ts".to_owned(), b"export {}".to_vec());
        files.insert("assets/index-12345678.js".to_owned(), b"js".to_vec());
        files.insert("assets/app-abcdef12.css".to_owned(), b"css".to_vec());

        let probes = build_public_probes(&files).unwrap();
        let paths: Vec<&str> = probes.iter().filter_map(|p| p["path"].as_str()).collect();
        assert!(paths.contains(&"/"));
        assert!(paths.contains(&"/auth/callback"));
        assert!(paths.contains(&"/auth/password"));
        assert!(paths.contains(&"/manifest.webmanifest?package=1"));
        assert!(paths.contains(&"/api/openapi.json"));
        assert!(paths.contains(&"/api/client.ts"));
        assert!(paths.contains(&"/assets/index-12345678.js"));
        assert!(paths.contains(&"/assets/app-abcdef12.css"));
    }
}
