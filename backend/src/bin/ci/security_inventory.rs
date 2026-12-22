//! Build scanner input from deployable Compose and package dependency inventories.

use super::CiError;
use super::github::encode_purl_npm_name;
use super::github::encode_uri_component;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::ExitCode;

const MANIFESTS: &[&str] = &[
    "deploy/hostinger/selfhost/compose.yml",
    "deploy/hostinger/compose.yml",
    "deploy/academy/compose.override.yml",
];

/// CycloneDX library component descriptor emitted for Trivy Edge audits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SbomComponent {
    pub name: String,
    pub version: String,
    pub purl: String,
}

impl SbomComponent {
    pub fn to_json(&self) -> Value {
        json!({
            "type": "library",
            "name": self.name,
            "version": self.version,
            "purl": self.purl,
        })
    }
}

fn is_service_header(trimmed: &str) -> Option<&str> {
    let name = trimmed.strip_suffix(':')?;
    let bytes = name.as_bytes();
    if bytes.is_empty()
        || !bytes[0].is_ascii_lowercase()
        || !bytes[1..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
    {
        return None;
    }
    Some(name)
}

fn is_immutable_compose_image(value: &str) -> bool {
    let Some((repo, digest)) = value.split_once("@sha256:") else {
        return false;
    };
    !repo.is_empty()
        && repo.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'/' | b':' | b'+' | b'-')
        })
        && luminovia_backend::hex::is_lower_hex(digest, 64)
}

fn compose_images(text: &str) -> Result<BTreeMap<String, String>, CiError> {
    let mut result = BTreeMap::new();
    let mut current_service: Option<String> = None;
    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.starts_with("  ") && !line.starts_with("   ") {
            let trimmed = line[2..].trim_end();
            if let Some(service) = is_service_header(trimmed) {
                current_service = Some(service.to_owned());
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("    image:") {
            let trimmed = rest.trim_start();
            let end = trimmed.find(|c: char| c.is_ascii_whitespace() || c == '#');
            let (value, trailing) = match end {
                Some(idx) => (&trimmed[..idx], &trimmed[idx..]),
                None => (trimmed, ""),
            };
            if !value.is_empty() && trailing.trim().is_empty() {
                let Some(service) = current_service.as_ref() else {
                    return Err(CiError::Policy(
                        "Existing image must be immutable.".to_owned(),
                    ));
                };
                if !is_immutable_compose_image(value) {
                    return Err(CiError::Policy(
                        "Existing image must be immutable.".to_owned(),
                    ));
                }
                result.insert(service.clone(), value.to_owned());
            }
        }
    }
    Ok(result)
}

fn line_has_key(line: &str, key: &str) -> bool {
    line.trim_start()
        .strip_prefix(key)
        .is_some_and(|rest| rest.trim_start().starts_with(':'))
}

/// Refuse unparsed, mutable, locally-built, or repeated image declarations.
pub fn deployed_images(text: &str) -> Result<Vec<String>, CiError> {
    let count = text
        .lines()
        .filter(|line| line_has_key(line, "image"))
        .count();
    let images = compose_images(text)?;
    if count == 0 || images.len() != count {
        return Err(CiError::Policy(
            "Incomplete Compose image inventory".to_owned(),
        ));
    }
    if text.lines().any(|line| line_has_key(line, "build")) {
        return Err(CiError::Policy(
            "Locally built image requires a separate scan".to_owned(),
        ));
    }
    Ok(images.into_values().collect())
}

fn is_valid_semver_version(v: &str) -> bool {
    let (core, rest) = match v.split_once('+') {
        Some((before, build)) => {
            if build.is_empty()
                || !build
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
            {
                return false;
            }
            (before, "")
        }
        None => (v, ""),
    };
    let _ = rest;
    let main = match core.split_once('-') {
        Some((m, pre)) => {
            if pre.is_empty()
                || !pre
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
            {
                return false;
            }
            m
        }
        None => core,
    };
    let mut parts = main.split('.');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(a), Some(b), Some(c), None) => [a, b, c]
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|ch| ch.is_ascii_digit())),
        _ => false,
    }
}

#[cfg(test)]
fn is_valid_npm_name(name: &str) -> bool {
    let is_seg = |s: &str| {
        !s.is_empty()
            && s.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
            })
    };
    if let Some(rest) = name.strip_prefix('@') {
        let Some((scope, pkg)) = rest.split_once('/') else {
            return false;
        };
        is_seg(scope) && is_seg(pkg)
    } else {
        is_seg(name)
    }
}

fn is_sha512_integrity(val: &str) -> bool {
    let Some(rest) = val.strip_prefix("sha512-") else {
        return false;
    };
    !rest.is_empty()
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

fn build_purl(name: &str, version: &str) -> String {
    format!(
        "pkg:npm/{}@{}",
        encode_purl_npm_name(name),
        encode_uri_component(version)
    )
}

/// Convert the locked Deno v5 npm graph to CycloneDX components.
#[cfg(test)]
pub fn deno_npm_components(lock: &Value) -> Result<Vec<SbomComponent>, CiError> {
    let Some(obj) = lock.as_object() else {
        return Err(CiError::Policy(
            "Unsupported Deno lock format or ecosystem".to_owned(),
        ));
    };
    let keys_ok = obj
        .keys()
        .all(|k| matches!(k.as_str(), "version" | "specifiers" | "npm"));
    let Some(npm) = obj.get("npm").and_then(Value::as_object) else {
        return Err(CiError::Policy(
            "Unsupported Deno lock format or ecosystem".to_owned(),
        ));
    };
    if obj.get("version").and_then(Value::as_str) != Some("5") || !keys_ok {
        return Err(CiError::Policy(
            "Unsupported Deno lock format or ecosystem".to_owned(),
        ));
    }
    if let Some(specifiers) = obj.get("specifiers") {
        let spec_obj = specifiers.as_object().ok_or_else(|| {
            CiError::Policy("Deno dependency must have an exact npm version".to_owned())
        })?;
        for (specifier, ver_val) in spec_obj {
            let Some(version) = ver_val.as_str() else {
                return Err(CiError::Policy(
                    "Deno dependency must have an exact npm version".to_owned(),
                ));
            };
            let suffix = format!("@{version}");
            if !specifier.starts_with("npm:")
                || !specifier.ends_with(&suffix)
                || !npm.contains_key(&specifier[4..])
            {
                return Err(CiError::Policy(
                    "Deno dependency must have an exact npm version".to_owned(),
                ));
            }
        }
    }
    if npm.is_empty() {
        return Err(CiError::Policy("Empty Deno npm lock".to_owned()));
    }
    let mut out = Vec::with_capacity(npm.len());
    for (id, details) in npm {
        let Some((name, version)) = id.rsplit_once('@') else {
            return Err(CiError::Policy("Unrecognized Deno package pin".to_owned()));
        };
        let integrity = details
            .get("integrity")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !is_valid_npm_name(name)
            || !is_valid_semver_version(version)
            || !is_sha512_integrity(integrity)
        {
            return Err(CiError::Policy("Unrecognized Deno package pin".to_owned()));
        }
        out.push(SbomComponent {
            name: name.to_owned(),
            version: version.to_owned(),
            purl: build_purl(name, version),
        });
    }
    Ok(out)
}

/// Confirm that a Trivy JSON report accounts for every package in the supplied CycloneDX SBOM.
pub fn verify_edge_inventory(bom: &Value, report: &Value) -> Result<Vec<Value>, CiError> {
    let components = bom
        .get("components")
        .and_then(Value::as_array)
        .ok_or_else(|| CiError::Policy("Empty input SBOM".to_owned()))?;
    let expected: BTreeSet<String> = components
        .iter()
        .filter_map(|c| {
            let name = c.get("name").and_then(Value::as_str)?;
            let version = c.get("version").and_then(Value::as_str)?;
            Some(format!("{name}@{version}"))
        })
        .collect();
    if expected.is_empty() {
        return Err(CiError::Policy("Empty input SBOM".to_owned()));
    }
    let results = report
        .get("Results")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            CiError::Policy("The vulnerability report omits locked Edge packages".to_owned())
        })?;
    let matching: Vec<&Value> = results
        .iter()
        .filter(|r| {
            r.get("Class").and_then(Value::as_str) == Some("lang-pkgs")
                && r.get("Type").and_then(Value::as_str) == Some("node-pkg")
        })
        .collect();
    let mut actual = BTreeSet::new();
    let mut vulns = Vec::new();
    for res in matching {
        if let Some(pkgs) = res.get("Packages").and_then(Value::as_array) {
            for pkg in pkgs {
                let name = pkg.get("Name").and_then(Value::as_str).unwrap_or("");
                let version = pkg.get("Version").and_then(Value::as_str).unwrap_or("");
                actual.insert(format!("{name}@{version}"));
            }
        }
        if let Some(vs) = res.get("Vulnerabilities").and_then(Value::as_array) {
            vulns.extend(vs.iter().cloned());
        }
    }
    if actual != expected {
        return Err(CiError::Policy(
            "The vulnerability report omits locked Edge packages".to_owned(),
        ));
    }
    Ok(vulns)
}

/// Convert a locked npm v3 `package-lock.json` graph to CycloneDX components.
pub fn npm_lock_components(lock: &Value) -> Result<Vec<SbomComponent>, CiError> {
    let packages = lock
        .get("packages")
        .and_then(Value::as_object)
        .filter(|_| lock.get("lockfileVersion").and_then(Value::as_u64) == Some(3))
        .ok_or_else(|| CiError::Policy("Unsupported npm lockfile format".to_owned()))?;
    let pkg_entries: Vec<(&String, &Value)> = packages
        .iter()
        .filter(|(path, _)| path.contains("node_modules/"))
        .collect();
    if pkg_entries.is_empty() {
        return Err(CiError::Policy("Empty npm lockfile".to_owned()));
    }
    let mut out = Vec::with_capacity(pkg_entries.len());
    for (path, details) in pkg_entries {
        let Some((_, name)) = path.rsplit_once("node_modules/") else {
            return Err(CiError::Policy(
                "Unrecognized npm lock package pin".to_owned(),
            ));
        };
        let version = details.get("version").and_then(Value::as_str).unwrap_or("");
        let integrity = details
            .get("integrity")
            .and_then(Value::as_str)
            .unwrap_or("");
        if name.is_empty() || !is_valid_semver_version(version) || !is_sha512_integrity(integrity) {
            return Err(CiError::Policy(
                "Unrecognized npm lock package pin".to_owned(),
            ));
        }
        out.push(SbomComponent {
            name: name.to_owned(),
            version: version.to_owned(),
            purl: build_purl(name, version),
        });
    }
    Ok(out)
}

pub fn run_inventory(root: &Path, args: &[String]) -> Result<Vec<String>, CiError> {
    let Some((inventory, rest)) = args.split_first() else {
        return Err(CiError::InvalidInput(
            "Specify images, edge-sbom or verify-edge-report".to_owned(),
        ));
    };
    match (inventory.as_str(), rest) {
        ("images", []) => {
            let mut unique = BTreeSet::new();
            for rel in MANIFESTS {
                let text = std::fs::read_to_string(root.join(rel))
                    .map_err(|e| CiError::Io(format!("Unable to read {rel}: {e}")))?;
                for img in deployed_images(&text)? {
                    unique.insert(img);
                }
            }
            Ok(unique.into_iter().collect())
        }
        ("edge-sbom", []) => {
            let lock_raw =
                std::fs::read_to_string(root.join("deploy/lms-content/h5p/package-lock.json"))
                    .map_err(|e| CiError::Io(format!("Unable to read edge lockfile: {e}")))?;
            let lock: Value = serde_json::from_str(&lock_raw)
                .map_err(|e| CiError::Json(format!("Invalid edge lockfile JSON: {e}")))?;
            let components = npm_lock_components(&lock)?;
            let mut dedup = BTreeMap::new();
            for item in components {
                dedup
                    .entry(item.purl.clone())
                    .or_insert_with(|| item.to_json());
            }
            let bom = json!({
                "bomFormat": "CycloneDX",
                "specVersion": "1.5",
                "version": 1,
                "components": dedup.into_values().collect::<Vec<Value>>(),
            });
            Ok(vec![bom.to_string()])
        }
        ("verify-edge-report", [bom_path, report_path]) => {
            let bom: Value = serde_json::from_str(
                &std::fs::read_to_string(bom_path)
                    .map_err(|e| CiError::Io(format!("Unable to read {bom_path}: {e}")))?,
            )
            .map_err(|e| CiError::Json(format!("Invalid SBOM JSON: {e}")))?;
            let report: Value = serde_json::from_str(
                &std::fs::read_to_string(report_path)
                    .map_err(|e| CiError::Io(format!("Unable to read {report_path}: {e}")))?,
            )
            .map_err(|e| CiError::Json(format!("Invalid report JSON: {e}")))?;
            let count = bom
                .get("components")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            let vulns = verify_edge_inventory(&bom, &report)?;
            let mut lines = Vec::with_capacity(vulns.len() + 1);
            for v in &vulns {
                lines.push(
                    json!({
                        "VulnerabilityID": v.get("VulnerabilityID").cloned().unwrap_or(Value::Null),
                        "Severity": v.get("Severity").cloned().unwrap_or(Value::Null),
                        "PkgName": v.get("PkgName").cloned().unwrap_or(Value::Null),
                        "InstalledVersion": v.get("InstalledVersion").cloned().unwrap_or(Value::Null),
                    })
                    .to_string(),
                );
            }
            lines.push(format!(
                "Scanned all {count} locked Edge packages. Findings: {}.",
                vulns.len()
            ));
            Ok(lines)
        }
        _ => Err(CiError::InvalidInput(
            "Specify images, edge-sbom or verify-edge-report".to_owned(),
        )),
    }
}

/// CLI entrypoint for `luminovia-ci security-inventory`.
pub fn cli(args: &[String]) -> ExitCode {
    let Ok(root) = std::env::current_dir() else {
        eprintln!("Unable to determine working directory.");
        return ExitCode::FAILURE;
    };
    match run_inventory(&root, args) {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
