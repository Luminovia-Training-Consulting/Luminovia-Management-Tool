//! Shared Academy A helpers: binary resolution, bounded private I/O, and config validation.

use super::AcademyError;
use crate::ops::local_ops::{
    academy_mail_profile, check_regular_owned_single_link, metadata_identity, open_private_new,
    parse_env_str, read_academy_operator_input, read_runtime_handoff_file, same_canonical_path,
    sibling_or_env_binary,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const ACADEMY_MAIL_OVERLAY_REL: &str = "deploy/academy/compose.native-mail.yml";
pub const RESERVED_ORIGINS: &[&str] = &[
    "https://cms.luminovia.org",
    "https://portal.luminovia.org",
    "https://lms.luminovia.org",
];
pub const RESERVED_ROOTS: &[&str] = &["/opt/luminovia-portal", "/var/backups/luminovia-complete"];
pub const MAX_REG_BYTES: usize = 4 * 1024 * 1024;

/// Locate the repository checkout root by walking upward from cwd (falling back to manifest parent).
pub fn checkout_root() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors() {
            if ancestor
                .join("deploy/academy/compose.override.yml")
                .is_file()
            {
                return ancestor.to_path_buf();
            }
        }
        return cwd;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Resolve and validate the `luminovia-academy` operator binary.
pub fn academy_operator_bin() -> Result<PathBuf, AcademyError> {
    let mode = std::env::var("PORTAL_RUST_STORAGE_ONLY").unwrap_or_else(|_| "0".to_owned());
    if mode != "0" && mode != "1" {
        return Err(AcademyError::new(
            "academy_native_operator_required",
            "academy_native_operator_required",
        ));
    }
    if mode == "1" && std::env::var_os("PORTAL_ACADEMY_OPERATOR_BIN").is_none() {
        return Err(AcademyError::new(
            "academy_native_operator_required",
            "academy_native_operator_required",
        ));
    }
    sibling_or_env_binary("PORTAL_ACADEMY_OPERATOR_BIN", "luminovia-academy")
        .map_err(|e| AcademyError::new("academy_native_operator_required", e))
}

/// Resolve and validate the `luminovia-maintenance` binary.
pub fn maintenance_bin() -> Result<PathBuf, AcademyError> {
    sibling_or_env_binary("PORTAL_MAINTENANCE_BIN", "luminovia-maintenance")
        .map_err(|e| AcademyError::new("academy_plan_invalid", e))
}

/// Execute a verified binary with an empty (or explicitly provided) environment and stdin bytes.
pub fn run_binary_clean(
    program: &Path,
    args: &[&str],
    env_pairs: &[(&str, &str)],
    stdin_bytes: Option<&[u8]>,
) -> Result<(i32, Vec<u8>, Vec<u8>), AcademyError> {
    let mut cmd = Command::new(program);
    cmd.args(args).env_clear();
    for (k, v) in env_pairs {
        cmd.env(k, v);
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| AcademyError::new("academy_binary_spawn", e.to_string()))?;
    if let Some(bytes) = stdin_bytes
        && let Some(mut stdin) = child.stdin.take()
    {
        stdin
            .write_all(bytes)
            .map_err(|e| AcademyError::new("academy_binary_stdin", e.to_string()))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|e| AcademyError::new("academy_binary_wait", e.to_string()))?;
    Ok((
        output.status.code().unwrap_or(1),
        output.stdout,
        output.stderr,
    ))
}

/// Invoke `luminovia-academy --registry-plan` with bounded JSON payload.
pub fn decide_registry(
    action: &str,
    mut fields: Value,
    licence_key_pem: Option<&str>,
) -> Result<Value, AcademyError> {
    let rejected = || {
        AcademyError::new(
            "academy_registry_rejected",
            "Academy registry decision rejected. Check the approved terms, receipt chain and operator version.",
        )
    };
    let bin = academy_operator_bin().map_err(|_| rejected())?;
    let Some(obj) = fields.as_object_mut() else {
        return Err(rejected());
    };
    obj.insert("action".to_owned(), Value::String(action.to_owned()));
    let wire = serde_json::to_vec(&fields).map_err(|_| rejected())?;
    if wire.len() > 8 * 1024 * 1024 {
        return Err(rejected());
    }
    let env: Vec<(&str, &str)> = licence_key_pem
        .map(|k| vec![("PORTAL_ACADEMY_VERIFY_KEY", k)])
        .unwrap_or_default();
    let (status, stdout, _) =
        run_binary_clean(&bin, &["--registry-plan"], &env, Some(&wire)).map_err(|_| rejected())?;
    if status != 0 {
        return Err(rejected());
    }
    serde_json::from_slice(&stdout).map_err(|_| rejected())
}

/// Invoke `luminovia-maintenance <command>` with bounded JSON stdin.
pub fn academy_plan(command: &str, payload: &Value) -> Result<Value, AcademyError> {
    let allowed = matches!(
        command,
        "--describe-academy-runtime"
            | "--plan-academy-staging"
            | "--academy-capacity"
            | "--academy-host"
            | "--academy-target"
            | "--academy-rate"
            | "--academy-exchange"
            | "--academy-ingress"
    );
    if !allowed {
        return Err(AcademyError::new(
            "academy_plan_invalid",
            "academy_plan_invalid",
        ));
    }
    let limit = match command {
        "--academy-ingress" | "--academy-host" => 2 * 1024 * 1024,
        "--academy-rate" => 32768,
        _ => 16384,
    };
    let wire = serde_json::to_vec(payload)
        .map_err(|_| AcademyError::new("academy_plan_invalid", "academy_plan_invalid"))?;
    if wire.is_empty() || wire.len() > limit {
        return Err(AcademyError::new(
            "academy_plan_invalid",
            "academy_plan_invalid",
        ));
    }
    let bin = maintenance_bin()?;
    let (status, stdout, stderr) = run_binary_clean(&bin, &[command], &[], Some(&wire))
        .map_err(|_| AcademyError::new("academy_plan_invalid", "academy_plan_invalid"))?;
    if status != 0 {
        let err_str = String::from_utf8_lossy(&stderr);
        let reason = err_str.trim().lines().last().unwrap_or("");
        if is_academy_plan_reason(reason) {
            return Err(AcademyError::new("academy_plan_invalid", reason));
        }
        return Err(AcademyError::new(
            "academy_plan_invalid",
            "academy_plan_invalid",
        ));
    }
    serde_json::from_slice(&stdout)
        .map_err(|_| AcademyError::new("academy_plan_invalid", "academy_plan_invalid"))
}

fn is_academy_plan_reason(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("academy_") else {
        return false;
    };
    let ok_prefix = ["runtime_", "staging_", "install_", "database_", "ingress_"]
        .iter()
        .any(|p| rest.starts_with(p));
    ok_prefix && rest.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}

/// Validate public Supabase browser config (HTTPS or loopback HTTP, publishable or anon JWT).
pub fn validate_public_config(
    url: Option<&str>,
    key: Option<&str>,
    required: bool,
) -> Result<(), AcademyError> {
    match (url, key) {
        (None, None) | (Some(""), Some("")) if !required => Ok(()),
        (Some(u), Some(k)) if !u.is_empty() && !k.is_empty() => {
            let parsed = reqwest::Url::parse(u).map_err(|_| {
                AcademyError::new(
                    "academy_public_config",
                    "Supabase URL must be an absolute HTTPS or loopback URL.",
                )
            })?;
            if !parsed.username().is_empty() || parsed.password().is_some() {
                return Err(AcademyError::new(
                    "academy_public_config",
                    "Supabase URL must not contain credentials.",
                ));
            }
            let local = matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
            if parsed.scheme() != "https" && !(local && parsed.scheme() == "http") {
                return Err(AcademyError::new(
                    "academy_public_config",
                    "Supabase must use HTTPS outside loopback development.",
                ));
            }
            if k.starts_with("sb_publishable_") {
                return Ok(());
            }
            let mut parts = k.split('.');
            let _header = parts.next();
            if let Some(payload) = parts.next()
                && parts.next().is_some()
                && parts.next().is_none()
            {
                let padded_b64 = payload.replace('-', "+").replace('_', "/");
                let rem = padded_b64.len() % 4;
                let fixed = if rem == 0 {
                    padded_b64
                } else {
                    format!("{padded_b64}{}", "=".repeat(4 - rem))
                };
                if let Ok(decoded) = STANDARD.decode(&fixed)
                    && let Ok(val) = serde_json::from_slice::<Value>(&decoded)
                    && val.get("role").and_then(Value::as_str) == Some("anon")
                {
                    return Ok(());
                }
            }
            Err(AcademyError::new(
                "academy_public_config",
                "Only a publishable or legacy anon Supabase key may be used by the browser. Server keys are forbidden.",
            ))
        }
        _ => Err(AcademyError::new(
            "academy_public_config",
            "Both public Supabase environment variables are required for a release build.",
        )),
    }
}

/// Return `["-f", path]` when the mail profile in `runtime.env` is configured.
pub fn academy_mail_overlay(
    env: &BTreeMap<String, String>,
    relative: bool,
) -> Result<Vec<String>, AcademyError> {
    let profile = academy_mail_profile(env)
        .map_err(|e| AcademyError::new("academy_mail_profile_invalid", e))?;
    if profile.is_none() {
        return Ok(Vec::new());
    }
    let path = if relative {
        ACADEMY_MAIL_OVERLAY_REL.to_owned()
    } else {
        checkout_root()
            .join(ACADEMY_MAIL_OVERLAY_REL)
            .to_string_lossy()
            .into_owned()
    };
    Ok(vec!["-f".to_owned(), path])
}

/// Check that `path` is an existing private directory owned by the current user with mode `0700`.
pub fn require_private_directory(path: &Path, code: &'static str) -> Result<(), AcademyError> {
    let meta = fs::symlink_metadata(path).map_err(|_| AcademyError::new(code, code))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if !meta.is_dir()
            || meta.uid() != crate::ops::local_ops::current_uid()
            || (meta.mode() & 0o077) != 0
        {
            return Err(AcademyError::new(code, code));
        }
    }
    #[cfg(not(unix))]
    {
        if !meta.is_dir() {
            return Err(AcademyError::new(code, code));
        }
    }
    Ok(())
}

/// Read an operator-private bounded file without following symlinks, verifying ownership & stability.
pub fn read_private_file(
    path: &Path,
    limit: usize,
    code: &'static str,
) -> Result<Vec<u8>, AcademyError> {
    if !path.is_absolute() || !same_canonical_path(path) {
        return Err(AcademyError::new(code, code));
    }
    let before = fs::symlink_metadata(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AcademyError::new("ENOENT", "ENOENT")
        } else {
            AcademyError::new(code, code)
        }
    })?;
    if !check_regular_owned_single_link(&before, true) {
        return Err(AcademyError::new(code, code));
    }
    let bytes =
        read_academy_operator_input(path, limit).map_err(|_| AcademyError::new(code, code))?;
    let after = fs::symlink_metadata(path).map_err(|_| AcademyError::new(code, code))?;
    if metadata_identity(&before) != metadata_identity(&after) {
        return Err(AcademyError::new(code, code));
    }
    Ok(bytes)
}

/// Atomically write a mode-0600 file into `dir`, either replacing or failing with `EEXIST`.
pub fn write_private_file_atomic(
    dir: &Path,
    destination: &Path,
    bytes: &[u8],
    replace: bool,
) -> Result<(), AcademyError> {
    let tmp = tempfile::Builder::new()
        .prefix(".academy-tmp-")
        .tempdir_in(dir)
        .map_err(|e| AcademyError::new("academy_io", e.to_string()))?;
    let staged = tmp.path().join("payload");
    {
        let mut file = open_private_new(&staged, 0o600)
            .map_err(|e| AcademyError::new("academy_io", e.to_string()))?;
        file.write_all(bytes)
            .map_err(|e| AcademyError::new("academy_io", e.to_string()))?;
        file.sync_all()
            .map_err(|e| AcademyError::new("academy_io", e.to_string()))?;
    }
    if replace {
        fs::rename(&staged, destination)
            .map_err(|e| AcademyError::new("academy_io", e.to_string()))?;
    } else {
        fs::hard_link(&staged, destination).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                AcademyError::new("EEXIST", "EEXIST")
            } else {
                AcademyError::new("academy_io", e.to_string())
            }
        })?;
    }
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// Helper to read a `runtime.env` or `runtime.env.public.env` file cleanly.
pub fn parse_env_bytes(bytes: &[u8]) -> Result<BTreeMap<String, String>, AcademyError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| AcademyError::new("academy_env_utf8", "Invalid UTF-8 in env file"))?;
    Ok(parse_env_str(text))
}

/// Read a bounded file using `read_runtime_handoff_file` with typed `AcademyError`.
pub fn read_handoff_bounded(path: &Path, private_file: bool) -> Result<Vec<u8>, AcademyError> {
    read_runtime_handoff_file(path, private_file)
        .map_err(|e| AcademyError::new("academy_runtime_handoff_file", e))
}
