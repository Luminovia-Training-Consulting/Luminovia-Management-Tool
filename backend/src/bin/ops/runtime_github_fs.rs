//! Filesystem ownership, environment sanitization, and planner resolution for GitHub preview.
//!
//! Ported from `scripts/runtime-github.mjs`.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(super) fn owned_directory(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.is_dir() || meta.file_type().is_symlink() {
                return Err("Unowned or symlinked GitHub preview directory refused.".to_owned());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.uid() != rustix::process::getuid().as_raw() {
                    return Err("Unowned or symlinked GitHub preview directory refused.".to_owned());
                }
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(path)
                .map_err(|e| format!("failed to create {}: {e}", path.display()))?;
        }
        Err(err) => return Err(format!("failed to stat {}: {err}", path.display())),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("failed to set mode on {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Validates and reads an opened regular file without following symlinks or blocking on FIFOs.
pub fn regular_file(path: &Path) -> Result<String, String> {
    #[cfg(unix)]
    let mut file = {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        let opened = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path);
        let file = match opened {
            Ok(f) => f,
            Err(err) if matches!(err.raw_os_error(), Some(libc::ELOOP | libc::ENXIO)) => {
                return Err("Unowned or symlinked GitHub preview file refused.".to_owned());
            }
            Err(err) => return Err(format!("failed to open {}: {err}", path.display())),
        };
        let meta = file
            .metadata()
            .map_err(|e| format!("failed to stat {}: {e}", path.display()))?;
        if !meta.is_file() || meta.uid() != rustix::process::getuid().as_raw() {
            return Err("Unowned or symlinked GitHub preview file refused.".to_owned());
        }
        file
    };
    #[cfg(not(unix))]
    let mut file = {
        let meta = fs::symlink_metadata(path)
            .map_err(|e| format!("failed to stat {}: {e}", path.display()))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err("Unowned or symlinked GitHub preview file refused.".to_owned());
        }
        OpenOptions::new()
            .read(true)
            .open(path)
            .map_err(|e| format!("failed to open {}: {e}", path.display()))?
    };

    let mut content = String::new();
    file.read_to_string(&mut content)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    Ok(content)
}

pub(super) fn json_file<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    let source = regular_file(path)?;
    serde_json::from_str(&source)
        .map_err(|_| "Invalid private GitHub preview JSON record.".to_owned())
}

pub(super) fn git_environment() -> BTreeMap<String, String> {
    let mut env: BTreeMap<String, String> = super::local_ops::clean_environment()
        .into_iter()
        .filter(|(k, _)| {
            !matches!(
                k.as_str(),
                "GIT_DIR"
                    | "GIT_WORK_TREE"
                    | "GIT_INDEX_FILE"
                    | "GIT_COMMON_DIR"
                    | "GIT_OBJECT_DIRECTORY"
                    | "GIT_ALTERNATE_OBJECT_DIRECTORIES"
                    | "GIT_CONFIG"
                    | "GIT_TRACE"
                    | "GIT_CURL_VERBOSE"
            )
        })
        .collect();
    env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
    env
}

pub(super) fn runtime_environment() -> BTreeMap<String, String> {
    super::local_ops::clean_environment()
        .into_iter()
        .filter(|(k, _)| {
            !matches!(
                k.as_str(),
                "GH_TOKEN"
                    | "GITHUB_TOKEN"
                    | "GH_ENTERPRISE_TOKEN"
                    | "GITHUB_ENTERPRISE_TOKEN"
                    | "NODE_AUTH_TOKEN"
                    | "NPM_TOKEN"
            ) && !k.starts_with("GIT_")
        })
        .collect()
}

pub(super) fn resolve_migration_planner(checkout: &Path) -> Result<PathBuf, String> {
    if std::env::var("PORTAL_RUST_STORAGE_ONLY").ok().as_deref() == Some("1") {
        return Err(
            "Storage-only mode forbids SQL replay. Use a separate isolated rehearsal.".to_owned(),
        );
    }
    if std::env::var("LUMINOVIA_INSTALLED_READER").ok().as_deref() == Some("1") {
        let binary = PathBuf::from("/opt/luminovia-recovery/bin/migration-history");
        let meta = fs::symlink_metadata(&binary)
            .map_err(|_| "unsafe_installed_recovery_planner".to_owned())?;
        if !meta.is_file() || meta.file_type().is_symlink() {
            return Err("unsafe_installed_recovery_planner".to_owned());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.uid() != 0 || (meta.mode() & 0o022) != 0 || (meta.mode() & 0o100) == 0 {
                return Err("unsafe_installed_recovery_planner".to_owned());
            }
        }
        return Ok(binary);
    }
    let crate_dir = checkout.join("scripts/revamp/migration-history");
    let target_dir = crate_dir.join("target");
    let status = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "--offline",
            "--quiet",
            "--bin",
            "migration-history",
            "--manifest-path",
        ])
        .arg(crate_dir.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(&target_dir)
        .current_dir(checkout)
        .env("CARGO_PROFILE_DEV_DEBUG", "0")
        .env("CARGO_INCREMENTAL", "0")
        .env("CARGO_BUILD_JOBS", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "academy_migration_planner_required".to_owned())?;
    if !status.success() {
        return Err("academy_migration_planner_required".to_owned());
    }
    #[cfg(windows)]
    let bin = target_dir.join("debug/migration-history.exe");
    #[cfg(not(windows))]
    let bin = target_dir.join("debug/migration-history");
    Ok(bin)
}

pub(super) fn extract_major_version(config: &str) -> Option<String> {
    for line in config.lines() {
        if let Some(after) = line.strip_prefix("major_version")
            && let Some(rhs) = after.trim_start().strip_prefix('=')
        {
            let digits: String = rhs
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if !digits.is_empty() {
                return Some(digits);
            }
        }
    }
    None
}
