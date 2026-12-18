//! Isolated Docker/Supabase/network setup helpers for Academy rehearsals.

use super::{CliError, run_clean_cmd};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::net::TcpListener;
use std::path::Path;

const OWNER_LABEL: &str = "org.luminovia.portal";
const PURPOSE_LABEL: &str = "org.luminovia.portal.network";
const BINDING_OPTION: &str = "com.docker.network.bridge.host_binding_ipv4";

fn network_name(project: &str) -> Result<String, CliError> {
    if project.is_empty()
        || project.len() > 101
        || !project.as_bytes()[0].is_ascii_alphanumeric()
        || !project
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(CliError::new("Invalid project name for Docker network"));
    }
    Ok(format!("portal_network_{project}"))
}

pub fn clean_env(docker_host: &str) -> Vec<(String, String)> {
    const STRIP: &[&str] = &[
        "SUPABASE_",
        "VITE_",
        "E2E_",
        "PORTAL_",
        "S3_",
        "AWS_",
        "SMTP_",
        "OPENAI_",
        "RESEND_",
    ];
    let mut vars: Vec<(String, String)> = std::env::vars()
        .filter(|(k, v)| {
            (k == "SUPABASE_USE_SLIM_IMAGES" && v == "1")
                || (!STRIP.iter().any(|p| k.starts_with(p))
                    && k != "DATABASE_URL"
                    && k != "PGPASSWORD"
                    && k != "DOCKER_CONTEXT")
        })
        .collect();
    vars.retain(|(k, _)| k != "DOCKER_HOST" && k != "PORTAL_TEST_MODE");
    vars.push(("DOCKER_HOST".to_owned(), docker_host.to_owned()));
    vars.push(("PORTAL_TEST_MODE".to_owned(), "1".to_owned()));
    vars
}

pub async fn assert_local_docker() -> Result<String, CliError> {
    if let Ok(dh) = std::env::var("DOCKER_HOST")
        && !dh.is_empty()
    {
        return Ok(dh);
    }
    let path_env = std::env::var("PATH").unwrap_or_default();
    let mut args = vec!["context", "inspect"];
    let ctx = std::env::var("DOCKER_CONTEXT")
        .ok()
        .filter(|s| !s.is_empty());
    if let Some(ref c) = ctx {
        args.push(c);
    }
    args.extend(["--format", "{{.Endpoints.docker.Host}}"]);
    let (st, stdout, _) = run_clean_cmd(
        Path::new("docker"),
        &args,
        None,
        &[("PATH", &path_env)],
        None,
        15_000,
    )
    .await?;
    if st != 0 {
        return Err(CliError::new("Docker Engine unavailable"));
    }
    Ok(String::from_utf8_lossy(&stdout).trim().to_owned())
}

pub fn should_copy_snapshot(source: &Path, root: &Path) -> bool {
    let Ok(rel) = source.strip_prefix(root) else {
        return false;
    };
    if rel.as_os_str().is_empty() {
        return true;
    }
    if fs::symlink_metadata(source).is_ok_and(|m| m.file_type().is_symlink()) {
        return false;
    }
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts.iter().any(|p| {
        matches!(
            p.as_str(),
            ".git"
                | ".local"
                | "node_modules"
                | "dist"
                | "coverage"
                | "test-results"
                | "playwright-report"
                | "__pycache__"
        ) || (p.starts_with(".env") && p != ".env.example")
            || p.ends_with(".tsbuildinfo")
            || p.ends_with(".pyc")
    }) {
        return false;
    }
    if parts.first().map(String::as_str) == Some("supabase")
        && matches!(
            parts.get(1).map(String::as_str),
            Some(".temp" | ".branches")
        )
    {
        return false;
    }
    true
}

pub fn copy_filtered_dir(src: &Path, dst: &Path, root: &Path) -> Result<(), CliError> {
    if !should_copy_snapshot(src, root) {
        return Ok(());
    }
    fs::create_dir_all(dst).map_err(|_| CliError::new("mkdir snapshot failed"))?;
    for entry in fs::read_dir(src).map_err(|_| CliError::new("readdir snapshot failed"))? {
        let entry = entry.map_err(|_| CliError::new("readdir entry failed"))?;
        let sp = entry.path();
        let dp = dst.join(entry.file_name());
        if !should_copy_snapshot(&sp, root) {
            continue;
        }
        if sp.is_dir() {
            copy_filtered_dir(&sp, &dp, root)?;
        } else if sp.is_file() {
            fs::copy(&sp, &dp).map_err(|_| CliError::new("copy snapshot file failed"))?;
        }
    }
    Ok(())
}

pub fn extract_capture_subject(compose: &str, event_upper: &str) -> Option<String> {
    let key = format!("GOTRUE_MAILER_SUBJECTS_{event_upper}:");
    for line in compose.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(&key) {
            let val = rest.trim();
            if let Some(inner) = val.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                return Some(inner.to_owned());
            }
        }
    }
    None
}

pub fn build_local_config(
    root: &Path,
    project: &str,
    check_swagger: bool,
    check_auth_mail: bool,
) -> Result<(String, String, String), CliError> {
    let source = fs::read_to_string(root.join("supabase/config.toml"))
        .map_err(|_| CliError::new("Failed to read supabase/config.toml"))?;
    let mut old_ports = BTreeMap::<u16, u16>::new();
    let mut listeners = Vec::new();
    let mut collect_port = |p: u16| -> Result<(), CliError> {
        if let std::collections::btree_map::Entry::Vacant(e) = old_ports.entry(p) {
            let listener = TcpListener::bind("127.0.0.1:0")
                .map_err(|_| CliError::new("Failed to allocate loopback port"))?;
            let assigned = listener
                .local_addr()
                .map_err(|_| CliError::new("Missing local_addr"))?
                .port();
            e.insert(assigned);
            listeners.push(listener);
        }
        Ok(())
    };

    for line in source.lines() {
        let trimmed = line.trim();
        for key in ["port", "shadow_port", "inspector_port"] {
            if let Some(rest) = trimmed.strip_prefix(key)
                && let Some(val) = rest.trim_start().strip_prefix('=')
                && let Ok(p) = val.trim().parse::<u16>()
            {
                collect_port(p)?;
            }
        }
        let mut rest = line;
        while let Some(idx) = rest.find("127.0.0.1:") {
            let after = &rest[idx + 10..];
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(p) = digits.parse::<u16>() {
                collect_port(p)?;
            }
            rest = after;
        }
    }
    drop(listeners);

    let mut out_lines = Vec::new();
    let mut section = String::new();
    let subjects = if check_auth_mail {
        let compose = fs::read_to_string(root.join("deploy/academy/compose.override.yml"))
            .map_err(|_| CliError::new("Missing deploy/academy/compose.override.yml"))?;
        Some((
            extract_capture_subject(&compose, "INVITE")
                .ok_or_else(|| CliError::new("The Academy capture invite subject is missing."))?,
            extract_capture_subject(&compose, "RECOVERY")
                .ok_or_else(|| CliError::new("The Academy capture recovery subject is missing."))?,
        ))
    } else {
        None
    };

    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].trim().to_owned();
        }
        let mut rewritten = line.to_owned();
        if check_swagger && trimmed.starts_with("jwt_expiry") && trimmed.contains('=') {
            rewritten = "jwt_expiry = 30".to_owned();
        } else if trimmed.starts_with("project_id") && trimmed.contains('=') {
            rewritten = format!("project_id = \"{project}\"");
        } else if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            if matches!(key, "port" | "shadow_port" | "inspector_port")
                && let Ok(old_p) = v.trim().parse::<u16>()
                && let Some(new_p) = old_ports.get(&old_p)
            {
                rewritten = format!("{key} = {new_p}");
            } else if key == "subject"
                && let Some((ref inv, ref rec)) = subjects
            {
                if section == "auth.email.template.invite" {
                    rewritten = format!(
                        "subject = {}",
                        serde_json::to_string(inv).unwrap_or_default()
                    );
                } else if section == "auth.email.template.recovery" {
                    rewritten = format!(
                        "subject = {}",
                        serde_json::to_string(rec).unwrap_or_default()
                    );
                }
            }
        }
        for (old_p, new_p) in &old_ports {
            let from = format!("127.0.0.1:{old_p}");
            let to = format!("127.0.0.1:{new_p}");
            rewritten = rewritten.replace(&from, &to);
        }
        out_lines.push(rewritten);
    }
    let config = out_lines.join("\n") + "\n";
    let mut api_port = None;
    let mut origin = None;
    section.clear();
    for raw in config.lines() {
        let trimmed = raw.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].trim().to_owned();
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim().trim_matches('"');
            if section == "api" && key == "port" {
                api_port = val.parse::<u16>().ok();
            } else if section == "auth" && key == "site_url" {
                origin = Some(val.to_owned());
            }
        }
    }
    let api_port =
        api_port.ok_or_else(|| CliError::new("Local config lacks loopback API port."))?;
    let origin = origin
        .filter(|o| o.starts_with("http://127.0.0.1:"))
        .ok_or_else(|| CliError::new("Local config lacks loopback application origin."))?;
    Ok((config, origin, format!("http://127.0.0.1:{api_port}")))
}

pub async fn run_env_cmd(
    program: &Path,
    args: &[&str],
    cwd: &Path,
    env: &[(String, String)],
    timeout_ms: u64,
) -> Result<String, CliError> {
    let refs: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (status, stdout, stderr) =
        run_clean_cmd(program, args, Some(cwd), &refs, None, timeout_ms).await?;
    if status != 0 {
        return Err(CliError::new(format!(
            "{} {:?} failed: {}",
            program.display(),
            args,
            String::from_utf8_lossy(&stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&stdout).into_owned())
}

pub async fn ensure_loopback_network(
    project: &str,
    cwd: &Path,
    env: &[(String, String)],
) -> Result<String, CliError> {
    let net = network_name(project)?;
    let existing = run_env_cmd(
        Path::new("docker"),
        &["network", "ls", "--format", "{{.Name}}"],
        cwd,
        env,
        15_000,
    )
    .await?;
    if !existing.lines().any(|l| l.trim() == net) {
        let lbl1 = format!("{OWNER_LABEL}={project}");
        let lbl2 = format!("{PURPOSE_LABEL}=loopback-v1");
        let opt = format!("{BINDING_OPTION}=127.0.0.1");
        run_env_cmd(
            Path::new("docker"),
            &[
                "network", "create", "--driver", "bridge", "--label", &lbl1, "--label", &lbl2,
                "--opt", &opt, &net,
            ],
            cwd,
            env,
            15_000,
        )
        .await?;
    }
    let inspected: Value = serde_json::from_str(
        &run_env_cmd(
            Path::new("docker"),
            &["network", "inspect", &net],
            cwd,
            env,
            15_000,
        )
        .await?,
    )
    .map_err(|_| CliError::new("Invalid docker network inspect JSON"))?;
    let info = &inspected[0];
    if info["Name"].as_str() != Some(net.as_str())
        || info["Labels"][OWNER_LABEL].as_str() != Some(project)
        || info["Labels"][PURPOSE_LABEL].as_str() != Some("loopback-v1")
        || info["Driver"].as_str() != Some("bridge")
        || info["Options"][BINDING_OPTION].as_str() != Some("127.0.0.1")
        || info["EnableIPv6"].as_bool() == Some(true)
    {
        return Err(CliError::new(
            "The owned Docker network must bind published ports to loopback only.",
        ));
    }
    Ok(net)
}

pub async fn remove_loopback_network(
    project: &str,
    cwd: &Path,
    env: &[(String, String)],
) -> Result<(), CliError> {
    let net = network_name(project)?;
    let existing = run_env_cmd(
        Path::new("docker"),
        &["network", "ls", "--format", "{{.Name}}"],
        cwd,
        env,
        15_000,
    )
    .await?;
    if !existing.lines().any(|l| l.trim() == net) {
        return Ok(());
    }
    run_env_cmd(
        Path::new("docker"),
        &["network", "rm", &net],
        cwd,
        env,
        15_000,
    )
    .await?;
    Ok(())
}

pub async fn verify_loopback_bindings(
    project: &str,
    edge: bool,
    cwd: &Path,
    env: &[(String, String)],
) -> Result<(), CliError> {
    let net = network_name(project)?;
    let filter = format!("label=com.supabase.cli.project={project}");
    let ids_raw = run_env_cmd(
        Path::new("docker"),
        &["ps", "--all", "--filter", &filter, "--format", "{{.ID}}"],
        cwd,
        env,
        15_000,
    )
    .await?;
    let ids: Vec<&str> = ids_raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if ids.is_empty() {
        return Err(CliError::new(
            "Expected local Supabase containers are missing.",
        ));
    }
    let fmt = r#"{"Name":{{json .Name}},"Labels":{{json .Config.Labels}},"Networks":{{json .NetworkSettings.Networks}},"Ports":{{json .NetworkSettings.Ports}},"Running":{{json .State.Running}}}"#;
    let mut args = vec!["inspect", "--type", "container", "--format", fmt, "--"];
    args.extend(ids.iter().copied());
    let out = run_env_cmd(Path::new("docker"), &args, cwd, env, 15_000).await?;
    let mut containers = Vec::new();
    for line in out.lines().filter(|l| !l.trim().is_empty()) {
        let c: Value = serde_json::from_str(line)
            .map_err(|_| CliError::new("Invalid container inspect JSON"))?;
        if c["Running"].as_bool() == Some(true) {
            if c["Labels"]["com.supabase.cli.project"].as_str() != Some(project) {
                return Err(CliError::new(
                    "Refusing to inspect an unowned local service.",
                ));
            }
            let nets = c["Networks"]
                .as_object()
                .ok_or_else(|| CliError::new("Missing container networks"))?;
            if nets.len() != 1 || !nets.contains_key(&net) {
                return Err(CliError::new(
                    "Local service is outside owned loopback network.",
                ));
            }
            if let Some(ports) = c["Ports"].as_object() {
                for bindings in ports.values() {
                    if let Some(arr) = bindings.as_array() {
                        for b in arr {
                            let ip = b["HostIp"].as_str().unwrap_or("");
                            if ip != "127.0.0.1" && ip != "::1" {
                                return Err(CliError::new(
                                    "Local service publishes a port outside loopback.",
                                ));
                            }
                        }
                    }
                }
            }
        }
        containers.push(c);
    }
    let mut required = vec!["db", "kong"];
    if edge {
        required.push("edge_runtime");
    }
    for svc in required {
        let expected_name = format!("/supabase_{svc}_{project}");
        if !containers.iter().any(|c| {
            c["Running"].as_bool() == Some(true)
                && c["Name"].as_str() == Some(expected_name.as_str())
        }) {
            return Err(CliError::new(format!(
                "Expected local service {svc} is not running."
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_filter_excludes_secrets_and_generated_directories() {
        let root = Path::new("/repo");
        assert!(should_copy_snapshot(
            Path::new("/repo/supabase/functions/files/index.ts"),
            root
        ));
        assert!(should_copy_snapshot(
            Path::new("/repo/supabase/.env.example"),
            root
        ));
        assert!(!should_copy_snapshot(
            Path::new("/repo/supabase/.env.local"),
            root
        ));
        assert!(!should_copy_snapshot(
            Path::new("/repo/supabase/.temp/cli"),
            root
        ));
        assert!(!should_copy_snapshot(
            Path::new("/repo/node_modules/pkg"),
            root
        ));
        assert!(!should_copy_snapshot(
            Path::new("/repo/supabase/functions/a.pyc"),
            root
        ));
    }

    #[test]
    fn extract_capture_subject_reads_override_yaml() {
        let sample = "      GOTRUE_MAILER_SUBJECTS_INVITE: \"Einladung / Invitation\"\n      GOTRUE_MAILER_SUBJECTS_RECOVERY: \"Passwort / Password\"\n";
        assert_eq!(
            extract_capture_subject(sample, "INVITE").as_deref(),
            Some("Einladung / Invitation")
        );
        assert_eq!(
            extract_capture_subject(sample, "RECOVERY").as_deref(),
            Some("Passwort / Password")
        );
    }
}
