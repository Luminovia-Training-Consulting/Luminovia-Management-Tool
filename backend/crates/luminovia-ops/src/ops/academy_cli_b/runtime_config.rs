//! Port of `academy-runtime-config.mjs`.

use super::licence::verify_academy_runtime_handoff;
use super::tools::{academy_plan, invoke_maintenance};
use super::{
    CliError, open_private_new, read_runtime_handoff_file, repo_root, same_canonical_path,
};
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Write};
use std::net::Ipv4Addr;
use std::path::Path;
use std::process::ExitCode;

#[derive(Debug)]
enum InitError {
    AlreadyExists,
    Cli(CliError),
}

impl From<CliError> for InitError {
    fn from(value: CliError) -> Self {
        Self::Cli(value)
    }
}

/// Derive the exact customer runtime identity without touching the filesystem.
pub async fn describe_academy_runtime(
    root: &str,
    installation_id: &str,
    edition: &str,
    portal_origin: &str,
) -> Result<Value, CliError> {
    academy_plan(
        "--describe-academy-runtime",
        &json!([root, portal_origin, installation_id, edition]),
    )
    .await
}

#[cfg(unix)]
fn mkdir_private(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(path)
}

#[cfg(not(unix))]
fn mkdir_private(path: &Path) -> io::Result<()> {
    fs::create_dir(path)
}

fn write_private_json(path: &Path, value: &Value) -> Result<(), CliError> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|_| CliError::new("academy_runtime_write_failed"))?;
    bytes.push(b'\n');
    let mut file =
        open_private_new(path, 0o600).map_err(|_| CliError::new("academy_runtime_write_failed"))?;
    file.write_all(&bytes)
        .map_err(|_| CliError::new("academy_runtime_write_failed"))?;
    Ok(())
}

async fn initialize_inner(
    root: &str,
    bind_address: &str,
    installation_id: &str,
    edition: &str,
    portal_origin: &str,
    handoff_receipt: Option<&Value>,
) -> Result<Value, InitError> {
    let identity = describe_academy_runtime(root, installation_id, edition, portal_origin).await?;
    let root_path = Path::new(root);
    let parent = root_path
        .parent()
        .ok_or_else(|| CliError::new("academy_runtime_parent"))?;
    if !same_canonical_path(parent) {
        return Err(CliError::new("academy_runtime_parent").into());
    }
    if bind_address.parse::<Ipv4Addr>().is_err() {
        return Err(CliError::new("academy_runtime_bind_address").into());
    }

    if let Err(err) = mkdir_private(root_path) {
        if err.kind() == io::ErrorKind::AlreadyExists {
            return Err(InitError::AlreadyExists);
        }
        return Err(CliError::new(format!("academy_runtime_mkdir: {err}")).into());
    }

    let setup: Result<Value, CliError> = async {
        for key in ["data_directory", "backup_directory", "browser_directory"] {
            let dir = identity
                .get(key)
                .and_then(Value::as_str)
                .ok_or_else(|| CliError::new("academy_runtime_identity"))?;
            mkdir_private(Path::new(dir)).map_err(|_| CliError::new("academy_runtime_mkdir"))?;
        }
        let id = identity["installation_id"]
            .as_str()
            .ok_or_else(|| CliError::new("academy_runtime_identity"))?;
        let ed = identity["edition"]
            .as_str()
            .ok_or_else(|| CliError::new("academy_runtime_identity"))?;
        let origin = identity["portal_origin"]
            .as_str()
            .ok_or_else(|| CliError::new("academy_runtime_origin"))?;
        let (status, _stdout, _stderr) =
            invoke_maintenance(&["--generate-academy-env", root, origin, id, ed, bind_address])
                .await?;
        if status != 0 {
            return Err(CliError::new("academy_runtime_generator"));
        }
        write_private_json(&root_path.join("installation.json"), &identity)?;
        if let Some(receipt) = handoff_receipt {
            write_private_json(&root_path.join("runtime-handoff.json"), receipt)?;
        }
        Ok(identity)
    }
    .await;

    match setup {
        Ok(id) => Ok(id),
        Err(err) => {
            let _ = fs::remove_dir_all(root_path);
            Err(err.into())
        }
    }
}

/// Reserve fresh private paths and generate independent runtime settings.
pub async fn initialize_academy_runtime(
    root: &str,
    bind_address: &str,
    installation_id: &str,
    edition: &str,
    portal_origin: &str,
    handoff_receipt: Option<&Value>,
) -> Result<Value, CliError> {
    initialize_inner(
        root,
        bind_address,
        installation_id,
        edition,
        portal_origin,
        handoff_receipt,
    )
    .await
    .map_err(|err| match err {
        InitError::AlreadyExists => CliError::new("academy_runtime_exists"),
        InitError::Cli(e) => e,
    })
}

fn require_handoff_parent(root: &Path) -> Result<(), CliError> {
    let parent = root
        .parent()
        .ok_or_else(|| CliError::new("academy_runtime_handoff_parent"))?;
    let checkout = repo_root()?;
    if !same_canonical_path(parent) || root.starts_with(&checkout) {
        return Err(CliError::new("academy_runtime_handoff_parent"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let operator = super::current_uid();
        let mut cursor = Some(parent);
        while let Some(dir) = cursor {
            let meta = fs::symlink_metadata(dir)
                .map_err(|_| CliError::new("academy_runtime_handoff_parent"))?;
            let mode = meta.mode();
            let uid = meta.uid();
            if !meta.is_dir()
                || (uid != operator && uid != 0)
                || ((mode & 0o022) != 0 && !(uid == 0 && (mode & 0o1000) != 0))
            {
                return Err(CliError::new("academy_runtime_handoff_parent"));
            }
            cursor = dir.parent();
        }
    }
    Ok(())
}

fn verify_existing_private_dir(path: &Path) -> Result<(), CliError> {
    let meta = fs::symlink_metadata(path)
        .map_err(|_| CliError::new("academy_runtime_handoff_existing_target"))?;
    if !meta.is_dir() {
        return Err(CliError::new("academy_runtime_handoff_existing_target"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != super::current_uid() || (meta.mode() & 0o077) != 0 {
            return Err(CliError::new("academy_runtime_handoff_existing_target"));
        }
    }
    Ok(())
}

fn verify_existing_private_file(path: &Path) -> Result<(), CliError> {
    let meta = fs::symlink_metadata(path)
        .map_err(|_| CliError::new("academy_runtime_handoff_existing_target"))?;
    if !meta.is_file() {
        return Err(CliError::new("academy_runtime_handoff_existing_target"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 || meta.uid() != super::current_uid() || (meta.mode() & 0o077) != 0 {
            return Err(CliError::new("academy_runtime_handoff_existing_target"));
        }
    }
    Ok(())
}

/// Initialize only the path independently confirmed by a signed runtime handoff.
pub async fn initialize_academy_runtime_from_handoff(
    root: &str,
    handoff_path: &Path,
    trusted_key_path: &Path,
    bind_address: &str,
) -> Result<&'static str, CliError> {
    let handoff_bytes = read_runtime_handoff_file(handoff_path, true)?;
    let key_bytes = read_runtime_handoff_file(trusted_key_path, false)?;
    let key_pem = std::str::from_utf8(&key_bytes)
        .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
    let (target, sha256) = verify_academy_runtime_handoff(&handoff_bytes, key_pem).await?;

    if target.get("runtime_directory").and_then(Value::as_str) != Some(root) {
        return Err(CliError::new("academy_runtime_handoff_local_path_mismatch"));
    }
    let installation_id = target
        .get("installation_id")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::new("academy_runtime_handoff_target"))?;
    let edition = target
        .get("edition")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::new("academy_runtime_handoff_target"))?;
    let portal_origin = target
        .get("portal_origin")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::new("academy_runtime_handoff_target"))?;
    let source_revision = target
        .get("source_revision")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::new("academy_runtime_handoff_target"))?;

    let identity = describe_academy_runtime(root, installation_id, edition, portal_origin).await?;
    if identity.get("portal_origin").and_then(Value::as_str) != Some(portal_origin)
        || bind_address.parse::<Ipv4Addr>().is_err()
    {
        return Err(CliError::new("academy_runtime_handoff_target"));
    }
    require_handoff_parent(Path::new(root))?;

    let receipt = json!({
        "version": 1,
        "installation_id": identity["installation_id"],
        "source_revision": source_revision,
        "handoff_sha256": sha256,
        "bind_address": bind_address,
    });

    match initialize_inner(
        root,
        bind_address,
        installation_id,
        edition,
        portal_origin,
        Some(&receipt),
    )
    .await
    {
        Ok(_) => Ok("initialized"),
        Err(InitError::Cli(e)) => Err(e),
        Err(InitError::AlreadyExists) => {
            let root_path = Path::new(root);
            verify_existing_private_dir(root_path)?;
            let stored_handoff: Value = serde_json::from_slice(&read_runtime_handoff_file(
                &root_path.join("runtime-handoff.json"),
                true,
            )?)
            .map_err(|_| CliError::new("academy_runtime_handoff_existing_target"))?;
            let stored_identity: Value = serde_json::from_slice(&read_runtime_handoff_file(
                &root_path.join("installation.json"),
                true,
            )?)
            .map_err(|_| CliError::new("academy_runtime_handoff_existing_target"))?;
            if stored_handoff != receipt || stored_identity != identity {
                return Err(CliError::new("academy_runtime_handoff_existing_target"));
            }
            for name in [
                "runtime.env",
                "runtime.env.public.env",
                "runtime.env.notification.env",
            ] {
                verify_existing_private_file(&root_path.join(name))?;
            }
            for key in ["data_directory", "backup_directory", "browser_directory"] {
                let dir = identity
                    .get(key)
                    .and_then(Value::as_str)
                    .ok_or_else(|| CliError::new("academy_runtime_handoff_existing_target"))?;
                verify_existing_private_dir(Path::new(dir))?;
            }
            Ok("already-initialized")
        }
    }
}

pub async fn run_academy_runtime_config_cli(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage:\n  luminovia-ops --academy-runtime-config <root> <installation_id> <edition> <portal_origin> <bind_address>\n  luminovia-ops --academy-runtime-config from-handoff <root> <handoff> <trusted_key> <bind_address>\n  luminovia-ops --academy-runtime-config describe <root> <installation_id> <edition> <portal_origin>"
        );
        return ExitCode::SUCCESS;
    }
    match args {
        [cmd, root, id, edition, origin] if cmd == "describe" => {
            match describe_academy_runtime(root, id, edition, origin).await {
                Ok(val) => {
                    println!("{val}");
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::FAILURE
                }
            }
        }
        [cmd, root, handoff, key, bind] if cmd == "from-handoff" => {
            match initialize_academy_runtime_from_handoff(
                root,
                Path::new(handoff),
                Path::new(key),
                bind,
            )
            .await
            {
                Ok(status) => {
                    println!("{}", json!({ "status": status }));
                    ExitCode::SUCCESS
                }
                Err(_) => {
                    eprintln!(
                        "Could not initialize the academy runtime. Verify the explicitly selected absolute directory, signed handoff, trusted public key and local IPv4 bind address."
                    );
                    ExitCode::FAILURE
                }
            }
        }
        [root, id, edition, origin, bind] => {
            match initialize_academy_runtime(root, bind, id, edition, origin, None).await {
                Ok(_) => {
                    println!("Created private configuration for an empty academy runtime.");
                    ExitCode::SUCCESS
                }
                Err(_) => {
                    eprintln!(
                        "Could not initialize the academy runtime. Provide a new absolute directory, installation UUID, dedicated edition, HTTPS domain and IPv4 bind address."
                    );
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!(
                "Could not initialize the academy runtime. Provide a new absolute directory, installation UUID, dedicated edition, HTTPS domain and IPv4 bind address."
            );
            ExitCode::FAILURE
        }
    }
}
