//! Source fingerprinting, config rewriting, and binary helpers for isolated QA.
//!
//! Ported from `scripts/runtime-test.mjs`.

use super::runtime_test_lock::allocate_test_service_ports;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn tool_bin(root: &Path, name: &str) -> PathBuf {
    #[cfg(windows)]
    let path = root.join("node_modules/.bin").join(format!("{name}.cmd"));
    #[cfg(not(windows))]
    let path = root.join("node_modules/.bin").join(name);
    if path.exists() {
        path
    } else {
        PathBuf::from(name)
    }
}

pub(super) fn program_name(name: &str) -> PathBuf {
    #[cfg(windows)]
    if matches!(name, "npm" | "npx") {
        return PathBuf::from(format!("{name}.cmd"));
    }
    PathBuf::from(name)
}

/// Computes the deterministic SHA-256 fingerprint over the sanitized source tree.
pub fn hash_source_tree(root: &Path) -> Result<String, String> {
    let mut hasher = Sha256::new();
    fn visit(dir: &Path, prefix: &str, hasher: &mut Sha256) -> Result<(), String> {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .map_err(|e| format!("failed to read {}: {e}", dir.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed to iterate {}: {e}", dir.display()))?;
        entries.sort_by_key(|a| a.file_name());
        for entry in entries {
            let name_os = entry.file_name();
            let name = name_os.to_string_lossy();
            let rel = format!("{prefix}{name}");
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)
                .map_err(|e| format!("failed to stat {}: {e}", path.display()))?;
            if meta.is_dir() {
                visit(&path, &format!("{rel}/"), hasher)?;
            } else {
                let bytes = fs::read(&path)
                    .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
                let header =
                    serde_json::to_string(&(&rel, bytes.len())).map_err(|e| e.to_string())?;
                hasher.update(header.as_bytes());
                hasher.update(b"\n");
                hasher.update(&bytes);
            }
        }
        Ok(())
    }
    visit(root, "", &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// Rewrites `supabase/config.toml` for the isolated test stack.
pub fn rewrite_test_supabase_config(
    raw: &str,
    project: &str,
    random_service_ports: bool,
) -> Result<String, String> {
    let base = raw.replace("543", "553").replace(":5173", ":5273");
    let mut out = Vec::new();
    let mut replaced_project = false;
    for line in base.split('\n') {
        if !replaced_project
            && let Some(after) = line.strip_prefix("project_id")
            && after.trim_start().starts_with('=')
        {
            out.push(format!("project_id = \"{project}\""));
            replaced_project = true;
            continue;
        }
        out.push(line.to_owned());
    }
    let config = out.join("\n");
    if random_service_ports {
        allocate_test_service_ports(&config).map_err(|e| e.to_string())
    } else {
        Ok(config)
    }
}

pub(super) fn collect_e2e_files(dir: &Path, stage: &str) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    fn walk(base: &Path, prefix: &str, stage: &str, out: &mut Vec<String>) -> Result<(), String> {
        let mut entries: Vec<_> = fs::read_dir(base)
            .map_err(|e| format!("failed to read {}: {e}", base.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed to iterate {}: {e}", base.display()))?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let path = entry.path();
            if path.is_dir() {
                walk(&path, &rel, stage, out)?;
            } else if rel.ends_with(".spec.ts")
                && (stage != "application") == (rel == "pwa.spec.ts")
            {
                out.push(rel);
            }
        }
        Ok(())
    }
    walk(dir, "", stage, &mut files)?;
    files.sort();
    Ok(files)
}

pub(super) fn is_valid_age_version(raw: &str) -> bool {
    let trimmed = raw.trim();
    let ver = trimmed.strip_prefix('v').unwrap_or(trimmed);
    let mut parts = ver.split('.');
    let (Some(major), Some(minor), Some(patch), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    major == "1"
        && !minor.is_empty()
        && minor.bytes().all(|b| b.is_ascii_digit())
        && !patch.is_empty()
        && patch.bytes().all(|b| b.is_ascii_digit())
}

pub(super) fn resolve_h5p_binary(scratch: &Path) -> Result<PathBuf, String> {
    if let Ok(explicit) = std::env::var("LUMINOVIA_H5P_BINARY")
        && !explicit.is_empty()
    {
        return Ok(PathBuf::from(explicit));
    }
    let output = std::process::Command::new("cargo")
        .args([
            "build",
            "--locked",
            "--manifest-path",
            "backend/Cargo.toml",
            "--features",
            "h5p-runtime",
            "--bin",
            "luminovia-h5p",
        ])
        .current_dir(scratch)
        .status()
        .map_err(|e| format!("failed to build luminovia-h5p: {e}"))?;
    if !output.success() {
        return Err("failed to compile luminovia-h5p".to_owned());
    }
    #[cfg(windows)]
    let bin = scratch.join("backend/target/debug/luminovia-h5p.exe");
    #[cfg(not(windows))]
    let bin = scratch.join("backend/target/debug/luminovia-h5p");
    Ok(bin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_supabase_config_preserving_project_id_containing_port_prefix() {
        let raw = "project_id = \"luminovia-portal\"\n[api]\nport = 54321\n";
        let out =
            rewrite_test_supabase_config(raw, "luminovia-portal-test-97c54389", false).unwrap();
        assert_eq!(
            out,
            "project_id = \"luminovia-portal-test-97c54389\"\n[api]\nport = 55321\n"
        );
    }

    #[test]
    fn hashes_source_tree_deterministically() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("source.fixture.ts");
        let bytes = b"export const fictionalSource = true;\n";
        fs::write(&src, bytes).unwrap();
        let actual = hash_source_tree(dir.path()).unwrap();
        let mut h = Sha256::new();
        h.update(format!(r#"["source.fixture.ts",{}]"#, bytes.len()).as_bytes());
        h.update(b"\n");
        h.update(bytes);
        assert_eq!(actual, format!("{:x}", h.finalize()));
    }

    #[test]
    fn validates_age_1x_versions() {
        assert!(is_valid_age_version("v1.3.2\n"));
        assert!(is_valid_age_version("1.2.0"));
        assert!(!is_valid_age_version("v2.0.0"));
        assert!(!is_valid_age_version("1.2"));
    }
}
