//! Academy browser SBOM inventory validation and generation CLI.

use super::AcademyError;
use super::common::{academy_operator_bin, run_binary_clean};
use luminovia_backend::hex::sha256_hex;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub const ACADEMY_SBOM_PATH: &str = "api/browser-sbom.cdx.json";
pub const ACADEMY_NOTICES_PATH: &str = "api/dependency-licenses.txt";

/// Validate a shipped browser file map against `luminovia-academy --browser-sbom`.
pub fn validate_academy_browser_inventory(
    files: &BTreeMap<String, Vec<u8>>,
    source_revision: &str,
    edition: &str,
) -> Result<(), AcademyError> {
    let mut records = Vec::with_capacity(files.len());
    let mut total_bytes: usize = 0;
    for (path, bytes) in files {
        total_bytes = total_bytes.checked_add(bytes.len()).ok_or_else(|| {
            AcademyError::new(
                "academy_archive_budget",
                "Customer browser archive exceeds its byte budget.",
            )
        })?;
        records.push(json!({
            "path": path,
            "sha256": sha256_hex(bytes),
            "bytes": bytes.len(),
        }));
    }
    let mut header = serde_json::to_vec(&json!({
        "brand": { "sourceRevision": source_revision, "edition": edition },
        "files": records,
    }))
    .map_err(|e| AcademyError::new("academy_archive_rejected", e.to_string()))?;
    header.push(b'\n');
    if header.len() > 8 * 1024 * 1024 || total_bytes > 65 * 1024 * 1024 {
        return Err(AcademyError::new(
            "academy_archive_budget",
            "Customer browser archive exceeds its byte budget.",
        ));
    }
    let mut payload = Vec::with_capacity(header.len() + total_bytes);
    payload.extend_from_slice(&header);
    for bytes in files.values() {
        payload.extend_from_slice(bytes);
    }
    let bin = academy_operator_bin()?;
    let (status, stdout, stderr) =
        run_binary_clean(&bin, &["--browser-sbom"], &[], Some(&payload))?;
    if status != 0 || stdout.is_empty() {
        let err_text = String::from_utf8_lossy(&stderr);
        let reason = err_text
            .trim()
            .strip_prefix("academy_archive_rejected: ")
            .filter(|s| !s.is_empty() && s.len() <= 160)
            .unwrap_or("Unexpected entry in customer browser archive.");
        return Err(AcademyError::new("academy_archive_rejected", reason));
    }
    if stdout != b"ok" {
        return Err(AcademyError::new(
            "academy_inventory_invalid",
            "Invalid Academy inventory response.",
        ));
    }
    Ok(())
}

/// Generate the dependency inventory entirely via `luminovia-academy --browser-inventory`.
pub fn write_academy_browser_inventory(
    dist: &Path,
    trace_path: &Path,
    modules: &Path,
    package_lock: &Path,
    revision: &str,
    edition: &str,
) -> Result<(), AcademyError> {
    if ![dist, trace_path, modules, package_lock]
        .iter()
        .all(|p| p.is_absolute())
    {
        return Err(AcademyError::new(
            "academy_inventory_rejected",
            "academy_inventory_rejected: absolute paths required",
        ));
    }
    let input = serde_json::to_vec(&json!({
        "dist": dist.to_string_lossy(),
        "tracePath": trace_path.to_string_lossy(),
        "modules": modules.to_string_lossy(),
        "packageLock": package_lock.to_string_lossy(),
        "revision": revision,
        "edition": edition,
    }))
    .map_err(|e| AcademyError::new("academy_inventory_rejected", e.to_string()))?;
    let bin = academy_operator_bin()?;
    let (status, stdout, stderr) =
        run_binary_clean(&bin, &["--browser-inventory"], &[], Some(&input))?;
    if status == 0 && stdout == b"ok\n" {
        return Ok(());
    }
    let err_text = String::from_utf8_lossy(&stderr);
    let reason = err_text
        .trim()
        .strip_prefix("academy_inventory_rejected: ")
        .filter(|s| !s.is_empty() && s.len() <= 160)
        .unwrap_or("academy_inventory_rejected");
    Err(AcademyError::new("academy_inventory_rejected", reason))
}

/// CLI entrypoint for `--academy-browser-inventory`.
pub async fn run_inventory(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --academy-browser-inventory <dist> <tracePath> <modules> <packageLock> <revision> <edition>"
        );
        return ExitCode::SUCCESS;
    }
    if args.len() != 6 {
        eprintln!(
            "Usage: luminovia-ops --academy-browser-inventory <dist> <tracePath> <modules> <packageLock> <revision> <edition>"
        );
        return ExitCode::FAILURE;
    }
    let dist = PathBuf::from(&args[0]);
    let trace = PathBuf::from(&args[1]);
    let modules = PathBuf::from(&args[2]);
    let lock = PathBuf::from(&args[3]);
    let rev = args[4].clone();
    let edition = args[5].clone();
    let res = tokio::task::spawn_blocking(move || {
        write_academy_browser_inventory(&dist, &trace, &modules, &lock, &rev, &edition)
    })
    .await;
    match res {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(e)) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
