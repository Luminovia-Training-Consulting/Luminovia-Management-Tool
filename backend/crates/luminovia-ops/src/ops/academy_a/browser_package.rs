//! Customer browser archive verification and Ed25519 release signing.
//!
//! Ported from `scripts/academy-browser-package.mjs`.

use super::AcademyError;
use super::brand_assets::read_bounded_regular;
use super::browser_inventory::{ACADEMY_NOTICES_PATH, ACADEMY_SBOM_PATH};
use super::common::{academy_operator_bin, decide_registry, run_binary_clean};
use super::contract::build_catalogue;
use super::crypto_tools::{
    ed25519_signing_key_from_pem, ed25519_verifying_key, verify_licence_offline,
};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::Signer;
use luminovia_domain::hex::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const PACKAGE_NAME: &str = "academy-browser.zip";
pub const MANIFEST_NAME: &str = "manifest.json";
pub const MAX_FILE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_ARCHIVE_BYTES: usize = MAX_TOTAL_BYTES + 1024 * 1024;
pub const MAX_FILES: usize = 1024;
const RELEASE_DOMAIN: &str = "Luminovia Academy Browser Release v1\n";
const CLIENT_PATHS: &[&str] = &["api/client.ts", "api/client.py"];
const FIXED_FILES: &[&str] = &[
    "api/openapi.json",
    "brand/academy-logo.png",
    "brand/space-grotesk-OFL.txt",
    "brand/space-grotesk-latin-wght-normal.woff2",
    "icons/apple-touch-icon.png",
    "icons/icon-192.png",
    "icons/icon-512.png",
    "icons/maskable-512.png",
    "index.html",
    "manifest.webmanifest",
    "push-sw.js",
    "sw.js",
    "theme.js",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BrowserMetadata {
    pub source_revision: String,
    pub package_lock_sha256: String,
    pub edition: String,
    pub installation_id: String,
    pub name: String,
    pub short_name: String,
    pub default_language: String,
    pub theme_color: String,
    pub backend: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BrowserManifest {
    pub version: u8,
    pub kind: String,
    pub source_revision: String,
    pub package_lock_sha256: String,
    pub edition: String,
    pub installation_id: String,
    pub customer_ready: bool,
    pub name: String,
    pub short_name: String,
    pub default_language: String,
    pub theme_color: String,
    pub backend: String,
    pub archive: ArchiveEntry,
    pub files: Vec<FileRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub name: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileRecord {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

pub struct VerifiedRelease {
    pub manifest: BrowserManifest,
    pub licence_state: String,
    pub files: BTreeMap<String, Vec<u8>>,
    pub limits: Value,
    pub first_module: String,
}

/// Whether `path` is an approved static browser output entry.
pub fn approved_path(path: &str) -> bool {
    if FIXED_FILES.contains(&path)
        || path == "api/workflows.json"
        || CLIENT_PATHS.contains(&path)
        || path == ACADEMY_SBOM_PATH
        || path == ACADEMY_NOTICES_PATH
    {
        return true;
    }
    if let Some(hex) = path
        .strip_prefix("workbox-")
        .and_then(|s| s.strip_suffix(".js"))
    {
        return hex.len() == 8
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    }
    let Some(rest) = path.strip_prefix("assets/") else {
        return false;
    };
    let Some((stem, ext)) = rest.rsplit_once('.') else {
        return false;
    };
    if !matches!(ext, "js" | "css" | "woff2") || !stem.is_ascii() {
        return false;
    }
    if ext == "js"
        && let Some(hex) = stem.strip_prefix("runtime-config-")
    {
        return hex.len() == 12
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    }
    if ext == "js" && stem.len() == 8 {
        return stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    }
    if !(10..=128).contains(&stem.len()) {
        return false;
    }
    let (name, tail) = stem.split_at(stem.len() - 9);
    let hash = match (ext, tail.as_bytes().first()) {
        ("js" | "css", Some(b'-')) | ("css" | "woff2", Some(b'.')) => &tail[1..],
        _ => return false,
    };
    !name.is_empty()
        && name.len() <= 119
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && hash.len() == 8
        && hash
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn inventory(files: &BTreeMap<String, Vec<u8>>) -> Vec<FileRecord> {
    files
        .iter()
        .map(|(path, bytes)| FileRecord {
            path: path.clone(),
            sha256: sha256_hex(bytes),
            bytes: bytes.len() as u64,
        })
        .collect()
}

pub fn browser_archive(
    mode: &str,
    brand: &Value,
    contract: &Value,
    records: Option<&[FileRecord]>,
    files: Option<&BTreeMap<String, Vec<u8>>>,
    raw_archive: Option<&[u8]>,
) -> Result<Vec<u8>, AcademyError> {
    let mut header = serde_json::to_vec(&json!({
        "brand": brand,
        "contract": contract,
        "files": records.unwrap_or(&[]),
    }))
    .map_err(|e| AcademyError::new("academy_archive_rejected", e.to_string()))?;
    header.push(b'\n');
    let mut payload_len: usize = 0;
    if let (Some(recs), Some(data)) = (records, files) {
        for r in recs {
            let b = data.get(&r.path).ok_or_else(|| {
                AcademyError::new("academy_archive_rejected", "Missing archive file entry.")
            })?;
            payload_len = payload_len.saturating_add(b.len());
        }
    } else if let Some(raw) = raw_archive {
        payload_len = raw.len();
    }
    if header.len() > 8 * 1024 * 1024 || payload_len > 65 * 1024 * 1024 {
        return Err(AcademyError::new(
            "academy_archive_budget",
            "Customer browser archive exceeds its byte budget.",
        ));
    }
    let mut input = Vec::with_capacity(header.len() + payload_len);
    input.extend_from_slice(&header);
    if let (Some(recs), Some(data)) = (records, files) {
        for r in recs {
            if let Some(b) = data.get(&r.path) {
                input.extend_from_slice(b);
            }
        }
    } else if let Some(raw) = raw_archive {
        input.extend_from_slice(raw);
    }
    let bin = academy_operator_bin()?;
    let (status, stdout, stderr) = run_binary_clean(&bin, &[mode], &[], Some(&input))?;
    if status != 0 || stdout.is_empty() {
        let err_text = String::from_utf8_lossy(&stderr);
        let reason = err_text
            .trim()
            .strip_prefix("academy_archive_rejected: ")
            .filter(|s| !s.is_empty() && s.len() <= 160)
            .unwrap_or(if mode == "--browser-pack" {
                "Cannot create customer browser archive."
            } else {
                "Unexpected entry in customer browser archive."
            });
        return Err(AcademyError::new("academy_archive_rejected", reason));
    }
    Ok(stdout)
}

pub fn parse_manifest(source: &str) -> Result<BrowserManifest, AcademyError> {
    let decided = decide_registry("browser-manifest", json!({ "wire": source }), None)?;
    let wire = decided.get("wire").and_then(Value::as_str).ok_or_else(|| {
        AcademyError::new(
            "academy_manifest_invalid",
            "Invalid customer browser package metadata.",
        )
    })?;
    serde_json::from_str::<BrowserManifest>(wire).map_err(|_| {
        AcademyError::new(
            "academy_manifest_invalid",
            "Invalid customer browser package metadata.",
        )
    })
}

fn read_academy_manifest(directory: &Path) -> Result<(BrowserManifest, Vec<u8>), AcademyError> {
    if !directory.is_absolute() || !fs::symlink_metadata(directory).is_ok_and(|m| m.is_dir()) {
        return Err(AcademyError::new(
            "academy_browser_package",
            "An absolute package directory is required.",
        ));
    }
    let mut entries: Vec<String> = fs::read_dir(directory)
        .map_err(|e| AcademyError::new("academy_browser_package", e.to_string()))?
        .filter_map(|e| e.ok().and_then(|d| d.file_name().into_string().ok()))
        .collect();
    entries.sort();
    if entries != [PACKAGE_NAME, MANIFEST_NAME] {
        return Err(AcademyError::new(
            "academy_browser_package",
            "Unexpected files in the package directory.",
        ));
    }
    let bytes = read_bounded_regular(&directory.join(MANIFEST_NAME), MAX_FILE_BYTES)?;
    let source = std::str::from_utf8(&bytes).map_err(|_| {
        AcademyError::new(
            "academy_manifest_invalid",
            "Invalid customer browser package metadata.",
        )
    })?;
    let manifest = parse_manifest(source)?;
    Ok((manifest, bytes))
}

fn verify_academy_archive(
    directory: &Path,
    manifest: &BrowserManifest,
    release: Option<Value>,
) -> Result<BTreeMap<String, Vec<u8>>, AcademyError> {
    let archive = read_bounded_regular(&directory.join(PACKAGE_NAME), MAX_ARCHIVE_BYTES)?;
    if sha256_hex(&archive) != manifest.archive.sha256 {
        return Err(AcademyError::new(
            "academy_archive_checksum",
            "Customer browser archive checksum does not match.",
        ));
    }
    let contract = build_catalogue(
        &manifest.backend,
        Some(&manifest.installation_id),
        &manifest.edition,
        &manifest.name,
        release,
    )?;
    let brand_val = serde_json::to_value(manifest)
        .map_err(|e| AcademyError::new("academy_archive_rejected", e.to_string()))?;
    let idx_bytes = browser_archive(
        "--browser-index",
        &brand_val,
        &contract,
        None,
        None,
        Some(&archive),
    )?;
    let index: Vec<(String, usize, usize)> = serde_json::from_slice(&idx_bytes).map_err(|_| {
        AcademyError::new(
            "academy_archive_inventory",
            "Customer browser inventory does not match.",
        )
    })?;
    if index.len() != manifest.files.len() {
        return Err(AcademyError::new(
            "academy_archive_inventory",
            "Customer browser inventory does not match.",
        ));
    }
    let mut files = BTreeMap::new();
    for (path, offset, length) in index {
        if !(1..=MAX_FILE_BYTES).contains(&length)
            || offset
                .checked_add(length)
                .is_none_or(|end| end > archive.len())
        {
            return Err(AcademyError::new(
                "academy_archive_entry_length",
                "Customer archive entry length does not match.",
            ));
        }
        files.insert(path, archive[offset..offset + length].to_vec());
    }
    if inventory(&files) != manifest.files {
        return Err(AcademyError::new(
            "academy_archive_inventory",
            "Customer browser inventory does not match.",
        ));
    }
    Ok(files)
}

/// Verify an existing customer browser package directory against its manifest.
pub fn verify_academy_browser_package(directory: &Path) -> Result<BrowserManifest, AcademyError> {
    let (manifest, _) = read_academy_manifest(directory)?;
    verify_academy_archive(directory, &manifest, None)?;
    Ok(manifest)
}

/// Sign a verified browser package for an active licence.
pub fn sign_academy_browser_release(
    directory: &Path,
    licence: &str,
    licence_public_key: &[u8],
    release_private_key: &[u8],
    now_ms: Option<i64>,
) -> Result<String, AcademyError> {
    let (manifest, bytes) = read_academy_manifest(directory)?;
    let verified = verify_licence_offline(
        licence,
        licence_public_key,
        &manifest.installation_id,
        &manifest.edition,
        &manifest.source_revision,
        now_ms,
    )?;
    if verified.get("state").and_then(Value::as_str) != Some("active") {
        return Err(AcademyError::new(
            "academy_browser_release_inactive",
            "academy_browser_release_inactive",
        ));
    }
    verify_academy_archive(directory, &manifest, None)?;
    let key = ed25519_signing_key_from_pem(release_private_key).map_err(|_| {
        AcademyError::new("academy_browser_release_key", "academy_browser_release_key")
    })?;
    let msg = format!(
        "{RELEASE_DOMAIN}{}\n{}",
        sha256_hex(&bytes),
        sha256_hex(licence.as_bytes())
    );
    Ok(URL_SAFE_NO_PAD.encode(key.sign(msg.as_bytes()).to_bytes()))
}

/// Inputs for verifying one staged Academy browser release.
pub struct BrowserReleaseCheck<'a> {
    pub directory: &'a Path,
    pub licence: &'a str,
    pub licence_public_key: &'a [u8],
    pub release_public_key: &'a [u8],
    pub signature: &'a str,
    pub expected_installation_id: &'a str,
    pub expected_edition: &'a str,
    pub expected_release_commit: &'a str,
    pub now_ms: Option<i64>,
}

/// Verify the release signature, licence binding, and archive bytes.
pub fn verify_academy_browser_release(
    check: &BrowserReleaseCheck<'_>,
) -> Result<VerifiedRelease, AcademyError> {
    let &BrowserReleaseCheck {
        directory,
        licence,
        licence_public_key,
        release_public_key,
        signature,
        expected_installation_id,
        expected_edition,
        expected_release_commit,
        now_ms,
    } = check;
    let (manifest, bytes) = read_academy_manifest(directory)?;
    let verified = verify_licence_offline(
        licence,
        licence_public_key,
        expected_installation_id,
        expected_edition,
        expected_release_commit,
        now_ms,
    )?;
    let state = verified
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let terms = &verified["terms"];
    if terms.get("installation_id").and_then(Value::as_str)
        != Some(manifest.installation_id.as_str())
        || terms.get("edition").and_then(Value::as_str) != Some(manifest.edition.as_str())
        || terms.get("release_commit").and_then(Value::as_str)
            != Some(manifest.source_revision.as_str())
    {
        return Err(AcademyError::new(
            "academy_browser_release_binding",
            "academy_browser_release_binding",
        ));
    }
    if signature.len() != 86
        || !signature
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(AcademyError::new(
            "academy_browser_release_signature",
            "academy_browser_release_signature",
        ));
    }
    let (_, _, pub_der_b64) = ed25519_verifying_key(release_public_key).map_err(|_| {
        AcademyError::new("academy_browser_release_key", "academy_browser_release_key")
    })?;
    let evidence = json!({
        "manifest_sha256": sha256_hex(&bytes),
        "licence_sha256": sha256_hex(licence.as_bytes()),
        "signature": signature,
        "public_key": pub_der_b64,
    });
    let proof = decide_registry("browser-release", evidence.clone(), None).map_err(|_| {
        AcademyError::new(
            "academy_browser_release_signature",
            "academy_browser_release_signature",
        )
    })?;
    if proof.get("verified").and_then(Value::as_bool) != Some(true) {
        return Err(AcademyError::new(
            "academy_browser_release_signature",
            "academy_browser_release_signature",
        ));
    }
    let manifest_text = std::str::from_utf8(&bytes)
        .map_err(|_| AcademyError::new("academy_manifest_invalid", "Invalid manifest UTF-8"))?;
    let mut release_proof = evidence;
    release_proof["manifest"] = Value::String(manifest_text.to_owned());
    let files = verify_academy_archive(directory, &manifest, Some(release_proof))?;
    let first_module = terms
        .pointer("/modules/0")
        .and_then(Value::as_str)
        .unwrap_or("lms")
        .to_owned();
    Ok(VerifiedRelease {
        manifest,
        licence_state: state,
        files,
        limits: terms["limits"].clone(),
        first_module,
    })
}

/// Confirm the publishable Supabase key appears in a signed JS asset chunk.
pub fn match_browser_key(files: &BTreeMap<String, Vec<u8>>, key: &str) -> Result<(), AcademyError> {
    for (path, bytes) in files {
        if !path.starts_with("assets/") || !path.ends_with(".js") {
            continue;
        }
        let source = std::str::from_utf8(bytes).map_err(|_| {
            AcademyError::new(
                "academy_staging_browser_key_mismatch",
                "academy_staging_browser_key_mismatch",
            )
        })?;
        for delim in ['"', '\'', '`'] {
            let needle = format!("{delim}{key}{delim}");
            if source.contains(&needle) {
                return Ok(());
            }
        }
    }
    Err(AcademyError::new(
        "academy_staging_browser_key_mismatch",
        "academy_staging_browser_key_mismatch",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn approved_path_enforces_whitelist_and_asset_hashes() {
        let mut seen = BTreeSet::new();
        for p in [
            "index.html",
            "manifest.webmanifest",
            "push-sw.js",
            "sw.js",
            "theme.js",
            "api/openapi.json",
            "api/workflows.json",
            "api/client.ts",
            "api/client.py",
            "api/browser-sbom.cdx.json",
            "api/dependency-licenses.txt",
            "workbox-2fbc6a65.js",
            "assets/index-AbCdef90.js",
            "assets/style.main-12345678.css",
            "assets/runtime-config-910d28cd0b9f.js",
            "assets/02cKvoVk.js",
            "assets/-aqAXk9i.js",
            "assets/entry.Bm-ufZQw.css",
            "assets/inter-latin-wght-normal.B-_oQOMI.woff2",
        ] {
            assert!(approved_path(p), "should approve {p}");
            assert!(seen.insert(p));
        }
        for bad in [
            "assets/index.js",
            "assets/index-1234567.js",
            "assets/.hidden-12345678.js",
            "assets/.hidden1.js",
            "assets/.hidden.12345678.css",
            "assets/runtime-config-ZZZZZZZZZZZZ.js",
            "assets/runtime-config-1234567890.js",
            "assets/02cKvoVk.css",
            "assets/02cKvoVk.woff2",
            "assets/index.AbCdef90.js",
            "assets/font-12345678.woff2",
            "workbox-ZZZZZZZZ.js",
            "200.html",
            "404.html",
            "extra.txt",
            "../index.html",
        ] {
            assert!(!approved_path(bad), "should reject {bad}");
        }
    }

    #[test]
    fn match_browser_key_requires_quoted_js_chunk() {
        let mut files = BTreeMap::new();
        files.insert(
            "index.html".to_owned(),
            b"\"sb_publishable_0123456789abcdef\"".to_vec(),
        );
        assert!(match_browser_key(&files, "sb_publishable_0123456789abcdef").is_err());
        files.insert(
            "assets/index-AbCdef90.js".to_owned(),
            b"const k=`sb_publishable_0123456789abcdef`;".to_vec(),
        );
        assert!(match_browser_key(&files, "sb_publishable_0123456789abcdef").is_ok());
    }
}
