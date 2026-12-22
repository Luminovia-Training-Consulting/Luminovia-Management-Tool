//! Customer browser build, packaging writer, and CLI entrypoint for `--academy-browser-package`.

use super::AcademyError;
use super::brand_assets::{extract_git_archive, load_academy_brand, read_bounded_regular};
use super::browser_inventory::write_academy_browser_inventory;
use super::browser_package::{
    ArchiveEntry, BrowserManifest, BrowserMetadata, BrowserReleaseCheck, MANIFEST_NAME,
    MAX_FILE_BYTES, MAX_FILES, MAX_TOTAL_BYTES, PACKAGE_NAME, approved_path, browser_archive,
    inventory, match_browser_key, parse_manifest, sign_academy_browser_release,
    verify_academy_browser_package, verify_academy_browser_release,
};
use super::common::{academy_operator_bin, checkout_root, validate_public_config};
use super::contract::{build_catalogue, normalize_backend_url};
use crate::ops::local_ops::{open_private_new, set_mode};
use luminovia_backend::hex::sha256_hex;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

const MAX_RELEASE_INPUT_BYTES: usize = 16_384;

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), AcademyError> {
    fs::create_dir_all(dst)
        .map_err(|e| AcademyError::new("academy_browser_output", e.to_string()))?;
    for entry in
        fs::read_dir(src).map_err(|e| AcademyError::new("academy_browser_output", e.to_string()))?
    {
        let entry =
            entry.map_err(|e| AcademyError::new("academy_browser_output", e.to_string()))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let meta = fs::symlink_metadata(&from)
            .map_err(|e| AcademyError::new("academy_browser_output", e.to_string()))?;
        if meta.file_type().is_symlink() {
            return Err(AcademyError::new(
                "academy_browser_output",
                "Unexpected symlink in customer browser output.",
            ));
        }
        if meta.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if meta.is_file() {
            fs::copy(&from, &to)
                .map_err(|e| AcademyError::new("academy_browser_output", e.to_string()))?;
        }
    }
    Ok(())
}

fn read_browser_output(root: &Path) -> Result<BTreeMap<String, Vec<u8>>, AcademyError> {
    let mut files = BTreeMap::new();
    let mut total: usize = 0;
    fn walk(
        dir: &Path,
        prefix: &str,
        files: &mut BTreeMap<String, Vec<u8>>,
        total: &mut usize,
    ) -> Result<(), AcademyError> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .map_err(|e| AcademyError::new("academy_browser_output", e.to_string()))?
            .filter_map(|e| e.ok().and_then(|d| d.file_name().into_string().ok()))
            .collect();
        names.sort();
        for name in names {
            let rel = format!("{prefix}{name}");
            let full = dir.join(&name);
            let meta = fs::symlink_metadata(&full)
                .map_err(|e| AcademyError::new("academy_browser_output", e.to_string()))?;
            if meta.is_dir()
                && prefix.is_empty()
                && matches!(name.as_str(), "assets" | "api" | "brand" | "icons")
            {
                walk(&full, &format!("{rel}/"), files, total)?;
            } else {
                if !meta.is_file() || !approved_path(&rel) {
                    return Err(AcademyError::new(
                        "academy_browser_output",
                        "Unexpected path in customer browser output.",
                    ));
                }
                let bytes = read_bounded_regular(&full, MAX_FILE_BYTES)?;
                *total = total.saturating_add(bytes.len());
                if files.len() >= MAX_FILES || *total > MAX_TOTAL_BYTES {
                    return Err(AcademyError::new(
                        "academy_browser_output",
                        "Customer browser output is too large.",
                    ));
                }
                files.insert(rel, bytes);
            }
        }
        Ok(())
    }
    walk(root, "", &mut files, &mut total)?;
    Ok(files)
}

/// Package a built `dist` directory into `output/academy-browser.zip` + `manifest.json`.
pub fn write_academy_browser_package(
    dist: &Path,
    output: &Path,
    metadata: &BrowserMetadata,
    approved_brand_assets: Option<&BTreeMap<String, Vec<u8>>>,
) -> Result<BrowserManifest, AcademyError> {
    if !dist.is_absolute()
        || !output.is_absolute()
        || !fs::symlink_metadata(dist).is_ok_and(|m| m.is_dir())
    {
        return Err(AcademyError::new(
            "academy_browser_package_input",
            "An owned browser build and a new absolute output directory are required.",
        ));
    }
    let files = read_browser_output(dist)?;
    let contract = build_catalogue(
        &metadata.backend,
        Some(&metadata.installation_id),
        &metadata.edition,
        &metadata.name,
        None,
    )?;
    let records = inventory(&files);
    let brand_val = serde_json::to_value(metadata)
        .map_err(|e| AcademyError::new("academy_browser_package", e.to_string()))?;
    let archive = browser_archive(
        "--browser-pack",
        &brand_val,
        &contract,
        Some(&records),
        Some(&files),
        None,
    )?;
    if let Some(approved) = approved_brand_assets {
        for (path, bytes) in approved {
            if files.get(path) != Some(bytes) {
                return Err(AcademyError::new(
                    "academy_browser_brand_mismatch",
                    "Build output does not match the reviewed customer asset bytes.",
                ));
            }
        }
    }
    let manifest_obj = BrowserManifest {
        version: 1,
        kind: "customer-academy-browser".to_owned(),
        source_revision: metadata.source_revision.clone(),
        package_lock_sha256: metadata.package_lock_sha256.clone(),
        edition: metadata.edition.clone(),
        installation_id: metadata.installation_id.clone(),
        customer_ready: false,
        name: metadata.name.clone(),
        short_name: metadata.short_name.clone(),
        default_language: metadata.default_language.clone(),
        theme_color: metadata.theme_color.clone(),
        backend: metadata.backend.clone(),
        archive: ArchiveEntry {
            name: PACKAGE_NAME.to_owned(),
            sha256: sha256_hex(&archive),
        },
        files: records,
    };
    let manifest_wire = serde_json::to_string(&manifest_obj)
        .map_err(|e| AcademyError::new("academy_manifest_invalid", e.to_string()))?;
    let manifest = parse_manifest(&manifest_wire)?;
    fs::create_dir_all(output)
        .map_err(|e| AcademyError::new("academy_browser_output", e.to_string()))?;
    set_mode(output, 0o700).map_err(|e| AcademyError::new("academy_browser_output", e))?;

    {
        let mut zip_file = open_private_new(&output.join(PACKAGE_NAME), 0o600)
            .map_err(|e| AcademyError::new("academy_browser_output", e.to_string()))?;
        zip_file
            .write_all(&archive)
            .map_err(|e| AcademyError::new("academy_browser_output", e.to_string()))?;
    }
    let mut pretty = serde_json::to_string_pretty(&manifest)
        .map_err(|e| AcademyError::new("academy_browser_output", e.to_string()))?;
    pretty.push('\n');
    {
        let mut mf = open_private_new(&output.join(MANIFEST_NAME), 0o600)
            .map_err(|e| AcademyError::new("academy_browser_output", e.to_string()))?;
        mf.write_all(pretty.as_bytes())
            .map_err(|e| AcademyError::new("academy_browser_output", e.to_string()))?;
    }
    Ok(manifest)
}

fn build_academy_browser_package(output: &Path) -> Result<BrowserManifest, AcademyError> {
    if !output.is_absolute() {
        return Err(AcademyError::new(
            "academy_browser_build_output",
            "Provide a new absolute customer package output directory.",
        ));
    }
    let brand_file = std::env::var("PORTAL_ACADEMY_BRAND_FILE").ok();
    let url = std::env::var("VITE_SUPABASE_URL").ok();
    let key = std::env::var("VITE_SUPABASE_PUBLISHABLE_KEY").ok();
    validate_public_config(url.as_deref(), key.as_deref(), true)?;
    let backend = normalize_backend_url(url.as_deref().unwrap_or(""))?;
    let key_str = key.unwrap_or_default();
    let release_root = checkout_root();
    let rev_out = Command::new("git")
        .args(["rev-parse", "--verify", "HEAD^{commit}"])
        .current_dir(&release_root)
        .output()
        .map_err(|e| AcademyError::new("academy_git", e.to_string()))?;
    if !rev_out.status.success() {
        return Err(AcademyError::new(
            "academy_git",
            "Could not resolve HEAD commit.",
        ));
    }
    let source_revision = String::from_utf8_lossy(&rev_out.stdout).trim().to_owned();
    let status_out = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(&release_root)
        .output()
        .map_err(|e| AcademyError::new("academy_git", e.to_string()))?;
    if !status_out.status.success() || !status_out.stdout.is_empty() {
        return Err(AcademyError::new(
            "academy_git_dirty",
            "Commit or revert source changes before building a customer archive.",
        ));
    }
    let stage = tempfile::Builder::new()
        .prefix("academy-browser-build-")
        .tempdir()
        .map_err(|e| AcademyError::new("academy_browser_build", e.to_string()))?;
    let source = stage.path().join("source");
    let dist = stage.path().join("browser");
    let trace_path = stage.path().join("browser-module-trace.json");
    fs::create_dir_all(&source)
        .map_err(|e| AcademyError::new("academy_browser_build", e.to_string()))?;
    extract_git_archive(&release_root, &source_revision, &source)?;
    let public_root = {
        let relocated = source.join("frontend/public");
        if relocated.is_dir() {
            relocated
        } else {
            source.join("public")
        }
    };
    let (brand, assets) = load_academy_brand(brand_file.as_deref().map(Path::new), &public_root)?;
    if brand.edition == "internal" {
        return Err(AcademyError::new(
            "academy_brand_internal",
            "Packaging requires an explicit customer edition.",
        ));
    }
    let frontend_dir = source.join("frontend");
    let modules = fs::canonicalize(release_root.join("frontend/node_modules"))
        .map_err(|e| AcademyError::new("academy_browser_build", e.to_string()))?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(&modules, frontend_dir.join("node_modules"))
        .map_err(|e| AcademyError::new("academy_browser_build", e.to_string()))?;
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&modules, frontend_dir.join("node_modules"))
        .map_err(|e| AcademyError::new("academy_browser_build", e.to_string()))?;

    let operator_bin = academy_operator_bin()?;
    #[cfg(windows)]
    let nuxt_bin = frontend_dir.join("node_modules/.bin/nuxt.cmd");
    #[cfg(not(windows))]
    let nuxt_bin = frontend_dir.join("node_modules/.bin/nuxt");
    let path_env = std::env::var("PATH").unwrap_or_default();
    let nuxt_status = Command::new(&nuxt_bin)
        .arg("generate")
        .current_dir(&frontend_dir)
        .env_clear()
        .env("PATH", &path_env)
        .env("NODE_ENV", "production")
        .env("PORTAL_ACADEMY_OPERATOR_BIN", &operator_bin)
        .env(
            "PORTAL_ACADEMY_BRAND_FILE",
            brand_file.as_deref().unwrap_or(""),
        )
        .env("PORTAL_ACADEMY_DELIVERY_TRACE", &trace_path)
        .env("VITE_SUPABASE_URL", &backend)
        .env("VITE_SUPABASE_PUBLISHABLE_KEY", &key_str)
        .env("NUXT_PUBLIC_SUPABASE_URL", &backend)
        .env("NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", &key_str)
        .env("NUXT_PUBLIC_INSTALLATION_EDITION", &brand.edition)
        .env("NUXT_PUBLIC_INSTALLATION_ID", &brand.installation_id)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .status();
    if !nuxt_status.is_ok_and(|s| s.success()) {
        return Err(AcademyError::new(
            "academy_nuxt_failed",
            "Customer browser compilation failed. Run the customer Nuxt build locally for details.",
        ));
    }
    let sync_script = frontend_dir.join("scripts/sync-dist.ts");
    let built_dir = if sync_script.is_file() {
        let sync_status = Command::new("node")
            .arg(&sync_script)
            .current_dir(&frontend_dir)
            .env_clear()
            .env("PATH", &path_env)
            .env("NODE_ENV", "production")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .status();
        if !sync_status.is_ok_and(|s| s.success()) {
            return Err(AcademyError::new(
                "academy_nuxt_failed",
                "Customer browser output sync failed.",
            ));
        }
        source.join("dist")
    } else {
        frontend_dir.join(".output/public")
    };
    copy_dir_recursive(&built_dir, &dist)?;
    let lock_path = frontend_dir.join("package-lock.json");
    write_academy_browser_inventory(
        &dist,
        &trace_path,
        &modules,
        &lock_path,
        &source_revision,
        &brand.edition,
    )?;
    let lock_sha = sha256_hex(&read_bounded_regular(&lock_path, MAX_FILE_BYTES)?);
    let metadata = BrowserMetadata {
        source_revision,
        package_lock_sha256: lock_sha,
        edition: brand.edition,
        installation_id: brand.installation_id,
        name: brand.name,
        short_name: brand.short_name,
        default_language: brand.default_language,
        theme_color: brand.theme_color,
        backend,
    };
    write_academy_browser_package(&dist, output, &metadata, Some(&assets))
}

/// CLI entrypoint for `--academy-browser-package`.
pub async fn run_package(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --academy-browser-package <build|verify|sign-release|verify-release> <directory> [args...]"
        );
        return ExitCode::SUCCESS;
    }
    let owned = args.to_vec();
    let action = owned.first().cloned().unwrap_or_default();
    let res = tokio::task::spawn_blocking(move || execute_package_cli(&owned)).await;
    match res {
        Ok(Ok(out)) => {
            println!("{out}");
            ExitCode::SUCCESS
        }
        Ok(Err(e)) => {
            if e.exit_code == 2 && !e.message.is_empty() {
                println!("{}", e.message);
                return ExitCode::from(2);
            }
            if matches!(action.as_str(), "sign-release" | "verify-release") {
                eprintln!(
                    "Academy browser release rejected. Check the documented inputs, trusted keys and licence binding."
                );
            } else {
                eprintln!("{e}");
            }
            ExitCode::from(e.exit_code)
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn execute_package_cli(args: &[String]) -> Result<String, AcademyError> {
    let Some((action, rest)) = args.split_first() else {
        return Err(AcademyError::new(
            "academy_browser_usage",
            "Use build, verify, sign-release or verify-release as documented in deploy/academy/README.md.",
        ));
    };
    match (action.as_str(), rest) {
        ("build", [dir]) => {
            let manifest = build_academy_browser_package(Path::new(dir))?;
            Ok(format!(
                "Built static {} browser artefact from {}: {}",
                manifest.edition, manifest.source_revision, manifest.archive.sha256
            ))
        }
        ("verify", [dir]) => {
            let manifest = verify_academy_browser_package(Path::new(dir))?;
            Ok(format!(
                "Verified static {} browser artefact from {}: {}",
                manifest.edition, manifest.source_revision, manifest.archive.sha256
            ))
        }
        ("sign-release", [dir, lic, lic_key, rel_key]) => {
            let licence = String::from_utf8(read_bounded_regular(
                Path::new(lic),
                MAX_RELEASE_INPUT_BYTES,
            )?)
            .map_err(|_| AcademyError::new("academy_utf8", "Invalid licence UTF-8"))?;
            let l_key = read_bounded_regular(Path::new(lic_key), MAX_RELEASE_INPUT_BYTES)?;
            let r_key = read_bounded_regular(Path::new(rel_key), MAX_RELEASE_INPUT_BYTES)?;
            sign_academy_browser_release(Path::new(dir), licence.trim(), &l_key, &r_key, None)
        }
        (
            "verify-release",
            [
                dir,
                sig,
                lic,
                lic_key,
                rel_key,
                inst_id,
                ed,
                commit,
                rest_flags @ ..,
            ],
        ) => {
            let mut match_key: Option<&str> = None;
            let mut include_plan_fields = false;
            match rest_flags {
                [] => {}
                [flag, val] if flag == "--match-browser-key" => {
                    match_key = Some(val.as_str());
                    include_plan_fields = true;
                }
                [flag] if flag == "--include-plan-fields" => {
                    include_plan_fields = true;
                }
                _ => {
                    return Err(AcademyError::new(
                        "academy_browser_usage",
                        "Use build, verify, sign-release or verify-release as documented in deploy/academy/README.md.",
                    ));
                }
            }
            let signature = String::from_utf8(read_bounded_regular(Path::new(sig), 128)?)
                .map_err(|_| AcademyError::new("academy_utf8", "Invalid signature UTF-8"))?;
            let licence = String::from_utf8(read_bounded_regular(
                Path::new(lic),
                MAX_RELEASE_INPUT_BYTES,
            )?)
            .map_err(|_| AcademyError::new("academy_utf8", "Invalid licence UTF-8"))?;
            let l_key = read_bounded_regular(Path::new(lic_key), MAX_RELEASE_INPUT_BYTES)?;
            let r_key = read_bounded_regular(Path::new(rel_key), MAX_RELEASE_INPUT_BYTES)?;
            let verified = verify_academy_browser_release(&BrowserReleaseCheck {
                directory: Path::new(dir),
                licence: licence.trim(),
                licence_public_key: &l_key,
                release_public_key: &r_key,
                signature: signature.trim(),
                expected_installation_id: inst_id,
                expected_edition: ed,
                expected_release_commit: commit,
                now_ms: None,
            })?;
            if let Some(key) = match_key {
                match_browser_key(&verified.files, key)?;
            }
            let mut summary = json!({
                "installationId": verified.manifest.installation_id,
                "edition": verified.manifest.edition,
                "sourceRevision": verified.manifest.source_revision,
                "archiveSha256": verified.manifest.archive.sha256,
                "licenceState": verified.licence_state,
                "customerReady": verified.manifest.customer_ready,
            });
            if include_plan_fields {
                summary["packageLockSha256"] = json!(verified.manifest.package_lock_sha256);
                summary["backend"] = json!(verified.manifest.backend);
                summary["name"] = json!(verified.manifest.name);
                summary["defaultLanguage"] = json!(verified.manifest.default_language);
                summary["limits"] = verified.limits;
                summary["firstModule"] = json!(verified.first_module);
            }
            let json_out = summary.to_string();
            if verified.licence_state != "active" && !include_plan_fields {
                return Err(AcademyError::with_exit(
                    "academy_licence_inactive",
                    json_out,
                    2,
                ));
            }
            Ok(json_out)
        }
        _ => Err(AcademyError::new(
            "academy_browser_usage",
            "Use build, verify, sign-release or verify-release as documented in deploy/academy/README.md.",
        )),
    }
}
