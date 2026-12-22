//! Academy CLI A operational subcommands for `luminovia-ops`.

pub mod brand_assets;
pub mod browser_build;
pub mod browser_inventory {
    //! Academy browser SBOM inventory validation and generation CLI.

    use super::AcademyError;
    use super::common::{academy_operator_bin, run_binary_clean};
    use serde_json::json;
    use std::path::{Path, PathBuf};
    use std::process::ExitCode;

    pub const ACADEMY_SBOM_PATH: &str = "api/browser-sbom.cdx.json";
    pub const ACADEMY_NOTICES_PATH: &str = "api/dependency-licenses.txt";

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
}
pub mod browser_package;
pub mod check_public;
pub mod common;
pub mod contract;
pub mod contract_groups;
pub mod crypto_tools {
    //! Offline Ed25519 key parsing, licence validation/signing, and runtime handoff crypto.

    use super::AcademyError;
    use super::common::{academy_operator_bin, decide_registry, run_binary_clean};
    use crate::ops::local_ops::{
        is_valid_uuid, spki_pem_and_der_b64, verify_academy_licence_offline,
    };
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use ed25519_dalek::pkcs8::{DecodePrivateKey, DecodePublicKey};
    use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
    use jiff::Timestamp;
    use luminovia_backend::hex::is_lower_hex;
    use serde_json::{Value, json};

    /// Parse an Ed25519 PKCS#8 PEM private key.
    pub fn ed25519_signing_key_from_pem(bytes: &[u8]) -> Result<SigningKey, AcademyError> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| AcademyError::new("academy_licence_key", "academy_licence_key"))?;
        SigningKey::from_pkcs8_pem(text)
            .map_err(|_| AcademyError::new("academy_licence_key", "academy_licence_key"))
    }

    /// Parse an Ed25519 SPKI PEM public key and return `(key, pem, der_b64url)`.
    pub fn ed25519_verifying_key(
        bytes: &[u8],
    ) -> Result<(VerifyingKey, String, String), AcademyError> {
        let (pem, der_b64) = spki_pem_and_der_b64(bytes)
            .map_err(|_| AcademyError::new("academy_licence_key", "academy_licence_key"))?;
        let key = VerifyingKey::from_public_key_pem(&pem)
            .map_err(|_| AcademyError::new("academy_licence_key", "academy_licence_key"))?;
        Ok((key, pem, der_b64))
    }

    /// Verify licence terms wire JSON via `luminovia-academy --validate-terms`.
    pub fn validate_terms_offline(terms_wire: &str) -> Result<Value, AcademyError> {
        if terms_wire.len() > 12222 {
            return Err(AcademyError::new(
                "academy_licence_terms",
                "academy_licence_terms",
            ));
        }
        let bin = academy_operator_bin()?;
        let (status, stdout, _) = run_binary_clean(
            &bin,
            &["--validate-terms"],
            &[],
            Some(terms_wire.as_bytes()),
        )?;
        if status != 0 {
            return Err(AcademyError::new(
                "academy_licence_terms",
                "academy_licence_terms",
            ));
        }
        let win: Value = serde_json::from_slice(&stdout)
            .map_err(|_| AcademyError::new("academy_licence_terms", "academy_licence_terms"))?;
        if win.get("starts").and_then(Value::as_i64).is_none()
            || win.get("expires").and_then(Value::as_i64).is_none()
            || win.get("grace").and_then(Value::as_i64).is_none()
        {
            return Err(AcademyError::new(
                "academy_licence_terms",
                "academy_licence_terms",
            ));
        }
        Ok(win)
    }

    /// Vendor-only offline licence signing.
    pub fn sign_academy_licence(
        terms_wire: &str,
        signing_key: &SigningKey,
    ) -> Result<String, AcademyError> {
        validate_terms_offline(terms_wire)?;
        let message = URL_SAFE_NO_PAD.encode(terms_wire.as_bytes());
        let payload = format!("Luminovia Academy Licence v1\n{message}");
        let sig = signing_key.sign(payload.as_bytes());
        Ok(format!(
            "{message}.{}",
            URL_SAFE_NO_PAD.encode(sig.to_bytes())
        ))
    }

    /// Verify a single Academy licence offline via `luminovia-academy --verify-licence`.
    pub fn verify_licence_offline(
        envelope: &str,
        public_key_bytes: &[u8],
        installation_id: &str,
        edition: &str,
        release_commit: &str,
        now_ms: Option<i64>,
    ) -> Result<Value, AcademyError> {
        let bin = academy_operator_bin()?;
        let (_, pem, _) = ed25519_verifying_key(public_key_bytes)?;
        let ts = now_ms.unwrap_or_else(|| Timestamp::now().as_millisecond());
        verify_academy_licence_offline(
            &bin,
            envelope,
            &pem,
            installation_id,
            edition,
            release_commit,
            ts,
        )
        .map_err(|e| AcademyError::new("academy_licence_rejected", e))
    }

    /// Verify a renewal pair of licences via `luminovia-academy --verify-renewal`.
    pub fn verify_licence_renewal_offline(
        previous_envelope: &str,
        envelope: &str,
        public_key_bytes: &[u8],
        installation_id: &str,
        edition: &str,
        release_commit: &str,
        now_ms: Option<i64>,
    ) -> Result<Value, AcademyError> {
        if previous_envelope.len() > 16384 || envelope.len() > 16384 {
            return Err(AcademyError::new(
                "academy_licence_encoding",
                "academy_licence_encoding",
            ));
        }
        if !is_valid_uuid(installation_id)
            || !matches!(edition, "customer-self-hosted" | "customer-managed")
            || !is_lower_hex(release_commit, 40)
        {
            return Err(AcademyError::new(
                "academy_licence_binding",
                "academy_licence_binding",
            ));
        }
        let bin = academy_operator_bin()?;
        let (_, pem, _) = ed25519_verifying_key(public_key_bytes)?;
        let ts = now_ms.unwrap_or_else(|| Timestamp::now().as_millisecond());
        let payload = json!({
            "installation_id": installation_id,
            "edition": edition,
            "release_commit": release_commit,
            "envelope": envelope,
            "previous_envelope": previous_envelope,
            "observed_ms": ts,
        })
        .to_string();
        let (status, stdout, stderr) = run_binary_clean(
            &bin,
            &["--verify-renewal"],
            &[("PORTAL_ACADEMY_VERIFY_KEY", &pem)],
            Some(payload.as_bytes()),
        )?;
        if status != 0 {
            let code_str = String::from_utf8_lossy(&stderr);
            let code = code_str.trim();
            if matches!(
                code,
                "academy_install_renewal_inactive" | "academy_install_renewal_issue_time"
            ) {
                let static_code = if code == "academy_install_renewal_inactive" {
                    "academy_install_renewal_inactive"
                } else {
                    "academy_install_renewal_issue_time"
                };
                return Err(AcademyError::new(static_code, static_code));
            }
            return Err(AcademyError::new(
                "academy_licence_rejected",
                "academy_licence_rejected",
            ));
        }
        let parsed: Value = serde_json::from_slice(&stdout).map_err(|_| {
            AcademyError::new("academy_licence_rejected", "academy_licence_rejected")
        })?;
        let state = parsed.get("state").and_then(Value::as_str).unwrap_or("");
        let bound = |v: Option<&Value>| {
            v.is_some_and(|t| {
                t.get("installation_id").and_then(Value::as_str) == Some(installation_id)
                    && t.get("edition").and_then(Value::as_str) == Some(edition)
                    && t.get("release_commit").and_then(Value::as_str) == Some(release_commit)
            })
        };
        if !matches!(state, "active" | "grace" | "expired")
            || !bound(parsed.get("terms"))
            || !bound(parsed.get("previous"))
        {
            return Err(AcademyError::new(
                "academy_licence_binding",
                "academy_licence_binding",
            ));
        }
        Ok(parsed)
    }

    #[derive(serde::Deserialize, serde::Serialize)]
    #[serde(deny_unknown_fields)]
    struct RuntimeHandoffTarget {
        installation_id: String,
        edition: String,
        portal_origin: String,
        runtime_directory: String,
        source_revision: String,
    }

    #[derive(serde::Serialize)]
    struct RuntimeHandoffEnvelope {
        version: u8,
        target: RuntimeHandoffTarget,
        signature: String,
    }

    /// Sign an approved runtime target into a handoff JSON envelope.
    pub fn sign_academy_runtime_handoff(
        target: &Value,
        signing_key: &SigningKey,
    ) -> Result<String, AcademyError> {
        let decided = decide_registry("runtime-target", json!({ "target": target }), None)?;
        let wire = decided.get("wire").and_then(Value::as_str).ok_or_else(|| {
            AcademyError::new(
                "academy_runtime_handoff_signature",
                "academy_runtime_handoff_signature",
            )
        })?;
        let parsed_target: RuntimeHandoffTarget = serde_json::from_str(wire).map_err(|_| {
            AcademyError::new(
                "academy_runtime_handoff_signature",
                "academy_runtime_handoff_signature",
            )
        })?;
        let payload = format!("Luminovia Academy Runtime Handoff v1\n{wire}");
        let sig = URL_SAFE_NO_PAD.encode(signing_key.sign(payload.as_bytes()).to_bytes());
        let envelope = RuntimeHandoffEnvelope {
            version: 1,
            target: parsed_target,
            signature: sig,
        };
        let out = serde_json::to_string(&envelope).map_err(|_| {
            AcademyError::new(
                "academy_runtime_handoff_signature",
                "academy_runtime_handoff_signature",
            )
        })?;
        Ok(format!("{out}\n"))
    }

    /// Verify a signed runtime handoff and return `(target, sha256)`.
    pub fn verify_academy_runtime_handoff(
        bytes: &[u8],
        public_key_bytes: &[u8],
    ) -> Result<(Value, String), AcademyError> {
        let source = std::str::from_utf8(bytes).map_err(|_| {
            AcademyError::new(
                "academy_runtime_handoff_signature",
                "academy_runtime_handoff_signature",
            )
        })?;
        let (_, _, der_b64) = ed25519_verifying_key(public_key_bytes).map_err(|_| {
            AcademyError::new(
                "academy_runtime_handoff_signature",
                "academy_runtime_handoff_signature",
            )
        })?;
        let result = decide_registry(
            "runtime",
            json!({
                "wire": source,
                "public_key": der_b64,
            }),
            None,
        )
        .map_err(|_| {
            AcademyError::new(
                "academy_runtime_handoff_signature",
                "academy_runtime_handoff_signature",
            )
        })?;
        let sha = result
            .get("sha256")
            .and_then(Value::as_str)
            .filter(|s| is_lower_hex(s, 64))
            .ok_or_else(|| {
                AcademyError::new(
                    "academy_runtime_handoff_signature",
                    "academy_runtime_handoff_signature",
                )
            })?
            .to_owned();
        let wire = result.get("wire").and_then(Value::as_str).ok_or_else(|| {
            AcademyError::new(
                "academy_runtime_handoff_signature",
                "academy_runtime_handoff_signature",
            )
        })?;
        let target: Value = serde_json::from_str(wire).map_err(|_| {
            AcademyError::new(
                "academy_runtime_handoff_signature",
                "academy_runtime_handoff_signature",
            )
        })?;
        Ok((target, sha))
    }
}
pub mod customer_draft;
pub mod customer_fulfilment;
pub mod draft_parse;
pub mod draft_registry;
pub mod draft_schema;
pub mod host_preflight;
pub mod install_browser;
pub mod installation;
pub mod maintenance_lock {
    //! Maintenance lock, stopped ingress check, and public browser file writer.

    use super::AcademyError;
    use super::common::{checkout_root, require_private_directory};
    use crate::ops::local_ops::{open_private_new, run_command_capture, set_mode};
    use std::fs::{self, File, OpenOptions};
    use std::io::Write;
    use std::path::{Path, PathBuf};

    pub struct MaintenanceLock {
        pub file: File,
        marker: PathBuf,
    }

    impl MaintenanceLock {
        /// Release the upgrade marker symlink and underlying lock descriptor.
        pub fn release(self) {
            let _ = fs::remove_file(&self.marker);
            drop(self.file);
        }
    }

    /// Hold the kernel flock on `.browser-maintenance.owner` and reserve `.browser-upgrade-lock`.
    pub fn acquire_academy_browser_maintenance_lock(
        root: &Path,
    ) -> Result<MaintenanceLock, AcademyError> {
        require_private_directory(root, "academy_install_private_directory")?;
        let owner_name = ".browser-maintenance.owner";
        let owner_path = root.join(owner_name);
        let marker = root.join(".browser-upgrade-lock");
        #[cfg(unix)]
        let file = {
            use crate::ops::local_ops::current_uid;
            use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
            let f = OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .truncate(false)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .mode(0o600)
                .open(&owner_path)
                .map_err(|_| {
                    AcademyError::new(
                        "academy_install_upgrade_lock_file",
                        "academy_install_upgrade_lock_file",
                    )
                })?;
            let meta = f.metadata().map_err(|_| {
                AcademyError::new(
                    "academy_install_upgrade_lock_file",
                    "academy_install_upgrade_lock_file",
                )
            })?;
            if !meta.is_file()
                || meta.nlink() != 1
                || meta.uid() != current_uid()
                || (meta.mode() & 0o077) != 0
            {
                return Err(AcademyError::new(
                    "academy_install_upgrade_lock_file",
                    "academy_install_upgrade_lock_file",
                ));
            }
            rustix::fs::flock(&f, rustix::fs::FlockOperation::NonBlockingLockExclusive).map_err(
                |err| {
                    if err == rustix::io::Errno::AGAIN || err == rustix::io::Errno::WOULDBLOCK {
                        AcademyError::new(
                            "academy_install_upgrade_in_progress",
                            "academy_install_upgrade_in_progress",
                        )
                    } else {
                        AcademyError::new(
                            "academy_install_upgrade_lock_file",
                            "academy_install_upgrade_lock_file",
                        )
                    }
                },
            )?;
            match std::os::unix::fs::symlink(owner_name, &marker) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let st = fs::symlink_metadata(&marker).map_err(|_| {
                        AcademyError::new(
                            "academy_install_upgrade_in_progress",
                            "academy_install_upgrade_in_progress",
                        )
                    })?;
                    if !st.file_type().is_symlink()
                        || st.uid() != current_uid()
                        || fs::read_link(&marker).ok().as_deref() != Some(Path::new(owner_name))
                    {
                        return Err(AcademyError::new(
                            "academy_install_upgrade_in_progress",
                            "academy_install_upgrade_in_progress",
                        ));
                    }
                }
                Err(_) => {
                    return Err(AcademyError::new(
                        "academy_install_upgrade_lock_file",
                        "academy_install_upgrade_lock_file",
                    ));
                }
            }
            f
        };
        #[cfg(not(unix))]
        let file = {
            OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .truncate(false)
                .open(&owner_path)
                .map_err(|_| {
                    AcademyError::new(
                        "academy_install_upgrade_lock_file",
                        "academy_install_upgrade_lock_file",
                    )
                })?
        };
        Ok(MaintenanceLock { file, marker })
    }

    /// Verify that `web` and `api-ingress` containers are stopped for this Compose project.
    pub fn require_stopped_academy_ingress(
        root: &Path,
        project: &str,
        mail_overlay: &[String],
    ) -> Result<(), AcademyError> {
        let checkout = checkout_root();
        let runtime_env = root.join("runtime.env").to_string_lossy().into_owned();
        let selfhost_compose = checkout
            .join("deploy/hostinger/selfhost/compose.yml")
            .to_string_lossy()
            .into_owned();
        let override_compose = checkout
            .join("deploy/academy/compose.override.yml")
            .to_string_lossy()
            .into_owned();
        let mut args = vec![
            "compose",
            "--env-file",
            &runtime_env,
            "--project-name",
            project,
            "-f",
            &selfhost_compose,
            "-f",
            &override_compose,
        ];
        for item in mail_overlay {
            args.push(item.as_str());
        }
        args.extend([
            "--profile",
            "ingress",
            "ps",
            "--all",
            "--services",
            "--status",
            "running",
            "--status",
            "paused",
            "--status",
            "restarting",
        ]);
        let mut env = Vec::new();
        if let Ok(path) = std::env::var("PATH") {
            env.push(("PATH".to_owned(), path));
        }
        let out = run_command_capture(Path::new("docker"), &args, None, Some(&env), None).map_err(
            |_| {
                AcademyError::new(
                    "academy_install_ingress_must_be_stopped",
                    "academy_install_ingress_must_be_stopped",
                )
            },
        )?;
        if out
            .split_whitespace()
            .any(|svc| svc == "web" || svc == "api-ingress")
        {
            return Err(AcademyError::new(
                "academy_install_ingress_must_be_stopped",
                "academy_install_ingress_must_be_stopped",
            ));
        }
        Ok(())
    }

    /// Write a world-readable (`0o644`) public browser asset file without clobbering.
    pub fn write_public_browser_file(path: &Path, contents: &[u8]) -> Result<(), AcademyError> {
        let mut file = open_private_new(path, 0o644)
            .map_err(|e| AcademyError::new("academy_install_write", e.to_string()))?;
        file.write_all(contents)
            .map_err(|e| AcademyError::new("academy_install_write", e.to_string()))?;
        set_mode(path, 0o644).map_err(|e| AcademyError::new("academy_install_write", e))?;
        Ok(())
    }
}
use std::fmt;
use std::process::ExitCode;

/// Typed error returned by Academy CLI A operations.
#[derive(Debug, Clone)]
pub struct AcademyError {
    pub code: &'static str,
    pub message: String,
    pub exit_code: u8,
}

impl AcademyError {
    /// Construct an error with a fixed machine code, display message, and exit status.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            exit_code: 1,
        }
    }

    /// Construct an error with a custom process exit code (for example exit code 2).
    pub fn with_exit(code: &'static str, message: impl Into<String>, exit_code: u8) -> Self {
        Self {
            code,
            message: message.into(),
            exit_code,
        }
    }
}

impl fmt::Display for AcademyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AcademyError {}

impl From<String> for AcademyError {
    fn from(value: String) -> Self {
        Self::new("academy_error", value)
    }
}

/// Entrypoint for `--academy-browser-inventory`.
pub async fn run_academy_browser_inventory(args: &[String]) -> ExitCode {
    browser_inventory::run_inventory(args).await
}

/// Entrypoint for `--academy-browser-package`.
pub async fn run_academy_browser_package(args: &[String]) -> ExitCode {
    browser_build::run_package(args).await
}

/// Entrypoint for `--academy-check-public`.
pub async fn run_academy_check_public(args: &[String]) -> ExitCode {
    check_public::run(args).await
}

/// Entrypoint for `--academy-customer-draft`.
pub async fn run_academy_customer_draft(args: &[String]) -> ExitCode {
    customer_draft::run(args).await
}

/// Entrypoint for `--academy-host-preflight`.
pub async fn run_academy_host_preflight(args: &[String]) -> ExitCode {
    host_preflight::run(args).await
}

/// Entrypoint for `--academy-install-browser`.
pub async fn run_academy_install_browser(args: &[String]) -> ExitCode {
    install_browser::run(args).await
}
