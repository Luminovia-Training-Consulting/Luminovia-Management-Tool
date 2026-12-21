//! Candidate source staging, loopback port allocation, TLS cert args, and env generation.

use super::{
    CandidatePorts, OWNERSHIP_LABEL,
    process::{ChildCommand, run_child},
};
use crate::maintenance::{
    daily_updates::{
        MigrationInventoryReceipt,
        runner::{ProofEnvironment, maintenance_inventory, require_replay_mode},
    },
    setup,
};
use std::{
    collections::BTreeMap,
    env, fs,
    net::TcpListener,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
enum NormComponent<'a> {
    Drive(u8),
    Root,
    ParentDir,
    Normal(&'a std::ffi::OsStr),
}

fn normalized_components(path: &Path) -> Vec<NormComponent<'_>> {
    use std::path::Prefix;
    let mut out = Vec::new();
    for c in path.components() {
        match c {
            Component::Prefix(p) => match p.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                    out.push(NormComponent::Drive(d.to_ascii_uppercase()));
                }
                _ => out.push(NormComponent::Normal(p.as_os_str())),
            },
            Component::RootDir => out.push(NormComponent::Root),
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.last(), Some(NormComponent::Normal(_))) {
                    out.pop();
                } else {
                    out.push(NormComponent::ParentDir);
                }
            }
            Component::Normal(s) => out.push(NormComponent::Normal(s)),
        }
    }
    out
}

pub(super) fn relative_from(base: &Path, target: &Path) -> Option<PathBuf> {
    let base_comps = normalized_components(base);
    let target_comps = normalized_components(target);
    if base_comps.first() != target_comps.first() {
        return None;
    }
    let mut common = 0usize;
    while common < base_comps.len()
        && common < target_comps.len()
        && base_comps[common] == target_comps[common]
    {
        common += 1;
    }
    let mut out = PathBuf::new();
    for _ in common..base_comps.len() {
        out.push("..");
    }
    for comp in &target_comps[common..] {
        match comp {
            NormComponent::ParentDir => out.push(".."),
            NormComponent::Normal(s) => out.push(s),
            NormComponent::Drive(_) | NormComponent::Root => {}
        }
    }
    Some(out)
}

#[cfg(unix)]
pub(super) fn write_private_file(path: &Path, contents: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, contents).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("Failed to chmod {}: {e}", path.display()))?;
    Ok(())
}

#[cfg(not(unix))]
pub(super) fn write_private_file(path: &Path, contents: &str) -> Result<(), String> {
    fs::write(path, contents).map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

#[cfg(unix)]
pub(super) fn set_dir_private(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("Failed to chmod {}: {e}", path.display()))
}

#[cfg(not(unix))]
pub(super) fn set_dir_private(_path: &Path) -> Result<(), String> {
    Ok(())
}

/// Build the owned one-day loopback HTTPS leaf and private-key arguments.
pub(crate) fn candidate_certificate_arguments(directory: &Path) -> Vec<String> {
    vec![
        "req".to_owned(),
        "-x509".to_owned(),
        "-newkey".to_owned(),
        "ec".to_owned(),
        "-pkeyopt".to_owned(),
        "ec_paramgen_curve:P-256".to_owned(),
        "-nodes".to_owned(),
        "-days".to_owned(),
        "1".to_owned(),
        "-subj".to_owned(),
        "/CN=Luminovia Candidate".to_owned(),
        "-addext".to_owned(),
        "subjectAltName=IP:127.0.0.1".to_owned(),
        "-addext".to_owned(),
        "basicConstraints=critical,CA:FALSE".to_owned(),
        "-keyout".to_owned(),
        directory.join("key.pem").to_string_lossy().into_owned(),
        "-out".to_owned(),
        directory.join("cert.pem").to_string_lossy().into_owned(),
    ]
}

fn copy_source_filtered(
    source: &Path,
    target: &Path,
    exclude: Option<&Path>,
) -> Result<(), String> {
    let info = fs::symlink_metadata(source)
        .map_err(|e| format!("Failed to stat {}: {e}", source.display()))?;
    if info.file_type().is_symlink() {
        return Err("Candidate source symlinks are refused.".to_owned());
    }
    if info.is_dir() {
        fs::create_dir_all(target)
            .map_err(|e| format!("Failed to create {}: {e}", target.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(target, fs::Permissions::from_mode(0o755))
                .map_err(|e| format!("Failed to set permissions on {}: {e}", target.display()))?;
        }
        for entry in fs::read_dir(source)
            .map_err(|e| format!("Failed to read dir {}: {e}", source.display()))?
        {
            let entry = entry.map_err(|e| e.to_string())?;
            let entry_path = entry.path();
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if exclude.is_some_and(|ex| ex == entry_path.as_path())
                || name_str.starts_with(".env")
                || matches!(
                    name_str.as_ref(),
                    ".local" | ".git" | "private" | "node_modules"
                )
            {
                continue;
            }
            copy_source_filtered(&entry_path, &target.join(&name), exclude)?;
        }
    } else if info.is_file() {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::copy(source, target).map_err(|e| {
            format!(
                "Failed to copy {} to {}: {e}",
                source.display(),
                target.display()
            )
        })?;
    } else {
        return Err("Candidate source contains non-regular entry.".to_owned());
    }
    Ok(())
}

/// Create an owned candidate tree from actual source for the native probe.
pub(crate) fn stage_candidate_source(
    source_root: &Path,
    scratch: &Path,
    proof_env: &ProofEnvironment,
) -> Result<MigrationInventoryReceipt, String> {
    require_replay_mode()?;
    let exclude = source_root.join("scripts/revamp/migration-history/target");
    for item in [
        "supabase/templates",
        "deploy/hostinger/selfhost",
        "deploy/hostinger/supabase/upstream/volumes",
    ] {
        let dst = scratch.join(item);
        if dst.exists() {
            fs::remove_dir_all(&dst).map_err(|e| e.to_string())?;
        }
        copy_source_filtered(&source_root.join(item), &dst, Some(&exclude))?;
    }
    let functions_dst = scratch.join("supabase/functions");
    if functions_dst.exists() {
        fs::remove_dir_all(&functions_dst).map_err(|e| e.to_string())?;
    }
    let functions_src = source_root.join("supabase/functions");
    match fs::symlink_metadata(&functions_src) {
        Ok(_) => copy_source_filtered(&functions_src, &functions_dst, Some(&exclude))?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(format!("Failed to stat {}: {err}", functions_src.display()));
        }
    }

    let mig_dir = scratch.join("supabase/migrations");
    if mig_dir.exists() {
        fs::remove_dir_all(&mig_dir).map_err(|e| e.to_string())?;
    }
    let inventory = maintenance_inventory(source_root, Some(&mig_dir), proof_env)?;

    let new_data_dst = scratch.join("backend/data");
    if new_data_dst.exists() {
        fs::remove_dir_all(&new_data_dst).map_err(|e| e.to_string())?;
    }
    let data_dst = scratch.join("data");
    if data_dst.exists() {
        fs::remove_dir_all(&data_dst).map_err(|e| e.to_string())?;
    }
    let new_data_src = source_root.join("backend/data");
    let data_src = source_root.join("data");
    if new_data_src.exists() {
        fs::create_dir_all(scratch.join("backend")).map_err(|e| e.to_string())?;
        copy_source_filtered(&new_data_src, &new_data_dst, None)?;
    } else if data_src.exists() {
        copy_source_filtered(&data_src, &data_dst, None)?;
    }
    let hostinger_dst = scratch.join("deploy/hostinger");
    fs::create_dir_all(&hostinger_dst).map_err(|e| e.to_string())?;
    for name in ["compose.yml", "Caddyfile"] {
        fs::copy(
            source_root.join("deploy/hostinger").join(name),
            hostinger_dst.join(name),
        )
        .map_err(|e| e.to_string())?;
    }
    let legacy_scanner = source_root.join("deploy/hostinger/clamd.conf");
    let staged_scanner = hostinger_dst.join("clamd.conf");
    if legacy_scanner.exists() {
        copy_source_filtered(&legacy_scanner, &staged_scanner, None)?;
    } else if staged_scanner.exists() {
        fs::remove_file(&staged_scanner).map_err(|e| e.to_string())?;
    }
    Ok(inventory)
}

/// Hold all three loopback reservations together so the OS cannot return a released port.
pub(crate) fn allocate_candidate_ports() -> Result<CandidatePorts, String> {
    let mut listeners = Vec::with_capacity(3);
    let mut ports = [0u16; 3];
    for slot in &mut ports {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Failed to reserve candidate loopback port: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Failed to read reserved candidate port: {e}"))?
            .port();
        *slot = port;
        listeners.push(listener);
    }
    drop(listeners);
    Ok(CandidatePorts {
        public: ports[0],
        api: ports[1],
        mail: ports[2],
    })
}

pub(crate) fn clean_candidate_environment(docker_host: &str) -> BTreeMap<String, String> {
    let mut env_map = BTreeMap::new();
    for (k, v) in env::vars() {
        let strip_prefix = k.starts_with("SUPABASE_")
            || k.starts_with("VITE_")
            || k.starts_with("E2E_")
            || k.starts_with("PORTAL_")
            || k.starts_with("S3_")
            || k.starts_with("AWS_")
            || k.starts_with("SMTP_")
            || k.starts_with("OPENAI_")
            || k.starts_with("RESEND_")
            || k.starts_with("POSTGRES_")
            || k.starts_with("JWT_")
            || k.starts_with("PG")
            || k.starts_with("DATABASE_")
            || k.starts_with("GH_")
            || k.starts_with("ACTIONS_ID_TOKEN");
        let strip_exact = matches!(
            k.as_str(),
            "DATABASE_URL"
                | "PGPASSWORD"
                | "DOCKER_CONTEXT"
                | "ANON_KEY"
                | "SERVICE_ROLE_KEY"
                | "GITHUB_TOKEN"
                | "NPM_TOKEN"
                | "SSH_AUTH_SOCK"
                | "NODE_TLS_REJECT_UNAUTHORIZED"
                | "NODE_EXTRA_CA_CERTS"
        );
        if (k == "SUPABASE_USE_SLIM_IMAGES" && v == "1") || (!strip_prefix && !strip_exact) {
            env_map.insert(k, v);
        }
    }
    env_map.insert("DOCKER_HOST".to_owned(), docker_host.to_owned());
    env_map
}

pub(super) fn write_candidate_supabase_config(
    scratch: &Path,
    project: &str,
    ports: CandidatePorts,
    origin: &str,
) -> Result<(), String> {
    let config_toml = format!(
        "project_id = \"{project}\"\n\n[api]\nport = {}\n\n[db]\nport = 5432\n\n[local_smtp]\nport = {}\n\n[auth]\nsite_url = \"{origin}\"\n",
        ports.api, ports.mail
    );
    fs::write(scratch.join("supabase/config.toml"), config_toml).map_err(|e| e.to_string())
}

pub(super) fn generate_candidate_env(
    scratch: &Path,
    env_file: &Path,
    origin: &str,
    network: &str,
    secrets: &mut Vec<String>,
) -> Result<BTreeMap<String, String>, String> {
    let data_dir = scratch.join("runtime-data");
    let data_dir_str = data_dir.to_string_lossy().into_owned();
    let mut cfg = setup::candidate_configuration(
        env_file,
        origin,
        &format!("{origin}/backend"),
        &data_dir_str,
        network,
    )
    .map_err(|e| e.to_owned())?;
    cfg.server
        .insert("PORTAL_DOMAIN".to_owned(), "candidate.invalid".to_owned());
    cfg.server.insert(
        "PORTAL_WWW_DIR".to_owned(),
        scratch.join("www").to_string_lossy().into_owned(),
    );
    cfg.server.insert(
        "PORTAL_MAIL_TEMPLATE_ORIGIN".to_owned(),
        "http://web:8080".to_owned(),
    );
    cfg.server
        .insert("SMTP_HOST".to_owned(), "mailpit".to_owned());
    cfg.server.insert("SMTP_PORT".to_owned(), "1025".to_owned());
    cfg.server.insert("SMTP_USER".to_owned(), String::new());
    cfg.server.insert("SMTP_PASS".to_owned(), String::new());

    for map in [&cfg.server, &cfg.notification] {
        for (k, v) in map {
            if ["KEY", "SECRET", "PASS", "TOKEN", "USERNAME"]
                .iter()
                .any(|pat| k.contains(pat))
                && !v.is_empty()
            {
                secrets.push(v.clone());
            }
        }
    }

    let mut candidate_text = String::new();
    for (k, s) in &cfg.server {
        if s.contains(['\r', '\n', '\0', '\'']) {
            return Err("invalid candidate setting".to_owned());
        }
        candidate_text.push_str(&format!("{k}='{s}'\n"));
    }
    write_private_file(env_file, &candidate_text)?;
    Ok(cfg.server)
}

pub(super) async fn chown_storage_directory(
    scratch: &Path,
    project: &str,
    storage_image: &str,
    web_image: &str,
    environment: &BTreeMap<String, String>,
    secrets: &[String],
) -> Result<(), String> {
    let id_out = run_child(ChildCommand {
        file: "docker",
        args: &[
            "run".to_owned(),
            "--rm".to_owned(),
            "--network".to_owned(),
            "none".to_owned(),
            "--label".to_owned(),
            format!("{OWNERSHIP_LABEL}={project}"),
            "--entrypoint".to_owned(),
            "/bin/sh".to_owned(),
            storage_image.to_owned(),
            "-c".to_owned(),
            "id -u; id -g".to_owned(),
        ],
        cwd: scratch,
        env_map: environment,
        input: None,
        timeout_ms: 60_000,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await?;
    let parts: Vec<&str> = id_out.split_whitespace().collect();
    if parts.len() != 2
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("Invalid storage container uid/gid.".to_owned());
    }
    let storage_dir = scratch.join("runtime-data/storage");
    run_child(ChildCommand {
        file: "docker",
        args: &[
            "run".to_owned(),
            "--rm".to_owned(),
            "--network".to_owned(),
            "none".to_owned(),
            "--user".to_owned(),
            "0".to_owned(),
            "--label".to_owned(),
            format!("{OWNERSHIP_LABEL}={project}"),
            "--mount".to_owned(),
            format!(
                "type=bind,src={},dst=/candidate-data",
                storage_dir.display()
            ),
            "--entrypoint".to_owned(),
            "/bin/sh".to_owned(),
            web_image.to_owned(),
            "-c".to_owned(),
            format!(
                "chown {}:{} /candidate-data; chmod 0700 /candidate-data",
                parts[0], parts[1]
            ),
        ],
        cwd: scratch,
        env_map: environment,
        input: None,
        timeout_ms: 60_000,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await?;
    Ok(())
}
