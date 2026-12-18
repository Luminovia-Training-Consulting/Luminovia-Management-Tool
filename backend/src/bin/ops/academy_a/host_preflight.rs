//! Read-only host admission preflight for an Academy staging plan.
//!
//! Ported from `scripts/academy-host-preflight.mjs` with the `python3`
//! dependency removed.

use super::AcademyError;
use super::common::{
    academy_mail_overlay, academy_plan, checkout_root, parse_env_bytes, read_private_file,
};
use crate::ops::local_ops::{parse_env_str, run_command_capture};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Clone, Debug)]
pub struct CommandResult {
    pub status: Option<i32>,
    pub stdout: String,
}

#[derive(Clone, Debug)]
pub struct DiskStats {
    pub device: String,
    pub available: String,
}

/// Abstraction over host probes so unit tests can inject deterministic observations.
pub trait HostProbes {
    fn platform(&self) -> &str;
    fn architecture(&self) -> &str;
    fn node_version(&self) -> String;
    fn pinned_node(&self) -> String;
    fn os_release(&self) -> Option<String>;
    fn is_private_directory(&self, path: &Path) -> bool;
    fn read_private(&self, path: &Path) -> Result<Vec<u8>, AcademyError>;
    fn run_cmd(&self, name: &str, args: &[&str]) -> CommandResult;
    fn cpu_count(&self) -> usize;
    fn total_memory_bytes(&self) -> u64;
    fn local_addresses(&self) -> Vec<String>;
    fn disk_stats(&self, path: &Path) -> Result<DiskStats, AcademyError>;
    fn plan(&self, command: &str, payload: &Value) -> Result<Value, AcademyError> {
        academy_plan(command, payload)
    }
}

pub struct LiveHostProbes {
    checkout: PathBuf,
}

impl LiveHostProbes {
    pub fn new(checkout: PathBuf) -> Self {
        Self { checkout }
    }
}

fn host_platform() -> &'static str {
    std::env::consts::OS
}

fn host_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    }
}

#[cfg(unix)]
fn check_private_dir_live(path: &Path) -> bool {
    use crate::ops::local_ops::{current_uid, same_canonical_path};
    use std::os::unix::fs::MetadataExt;
    if !same_canonical_path(path) {
        return false;
    }
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_dir() || meta.uid() != current_uid() || (meta.mode() & 0o077) != 0 {
        return false;
    }
    rustix::fs::access(
        path,
        rustix::fs::Access::WRITE_OK | rustix::fs::Access::EXEC_OK,
    )
    .is_ok()
}

#[cfg(not(unix))]
fn check_private_dir_live(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

#[cfg(target_os = "linux")]
fn linux_total_memory_bytes() -> u64 {
    let Ok(meminfo) = fs::read_to_string("/proc/meminfo") else {
        return 0;
    };
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb: u64 = rest
                .split_whitespace()
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            return kb.saturating_mul(1024);
        }
    }
    0
}

#[cfg(not(target_os = "linux"))]
fn linux_total_memory_bytes() -> u64 {
    0
}

#[cfg(unix)]
fn unix_disk_stats(path: &Path) -> Result<DiskStats, AcademyError> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::metadata(path).map_err(|e| AcademyError::new("academy_disk", e.to_string()))?;
    let vfs =
        rustix::fs::statvfs(path).map_err(|e| AcademyError::new("academy_disk", e.to_string()))?;
    let avail = (vfs.f_bavail as u128).saturating_mul(vfs.f_frsize as u128);
    Ok(DiskStats {
        device: meta.dev().to_string(),
        available: avail.to_string(),
    })
}

#[cfg(not(unix))]
fn unix_disk_stats(_path: &Path) -> Result<DiskStats, AcademyError> {
    Err(AcademyError::new("academy_disk", "unsupported on non-unix"))
}

#[cfg(target_os = "linux")]
fn linux_local_addresses() -> Vec<String> {
    // Parse `ip -o addr show` or fall back to loopback when unavailable.
    let Ok(out) = run_command_capture(Path::new("ip"), &["-o", "addr", "show"], None, None, None)
    else {
        return vec!["127.0.0.1".to_owned()];
    };
    let mut addrs = Vec::new();
    for line in out.lines() {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        for pair in tokens.windows(2) {
            if matches!(pair[0], "inet" | "inet6")
                && let Some(ip) = pair[1].split('/').next()
            {
                addrs.push(ip.to_owned());
            }
        }
    }
    if addrs.is_empty() {
        addrs.push("127.0.0.1".to_owned());
    }
    addrs
}

#[cfg(not(target_os = "linux"))]
fn linux_local_addresses() -> Vec<String> {
    vec!["127.0.0.1".to_owned()]
}

impl HostProbes for LiveHostProbes {
    fn platform(&self) -> &str {
        host_platform()
    }
    fn architecture(&self) -> &str {
        host_arch()
    }
    fn node_version(&self) -> String {
        let res = self.run_cmd("node", &["--version"]);
        if res.status == Some(0) {
            res.stdout.trim().trim_start_matches('v').to_owned()
        } else {
            String::new()
        }
    }
    fn pinned_node(&self) -> String {
        fs::read_to_string(self.checkout.join(".node-version"))
            .map(|s| s.trim().to_owned())
            .unwrap_or_default()
    }
    fn os_release(&self) -> Option<String> {
        fs::read_to_string("/etc/os-release").ok()
    }
    fn is_private_directory(&self, path: &Path) -> bool {
        check_private_dir_live(path)
    }
    fn read_private(&self, path: &Path) -> Result<Vec<u8>, AcademyError> {
        read_private_file(path, 16_384, "academy_staging_input_file")
    }
    fn run_cmd(&self, name: &str, args: &[&str]) -> CommandResult {
        let mut env = vec![
            ("LANG".to_owned(), "C".to_owned()),
            ("LC_ALL".to_owned(), "C".to_owned()),
            ("GIT_OPTIONAL_LOCKS".to_owned(), "0".to_owned()),
        ];
        if let Ok(path) = std::env::var("PATH") {
            env.push(("PATH".to_owned(), path));
        }
        match run_command_capture(
            Path::new(name),
            args,
            Some(&self.checkout),
            Some(&env),
            None,
        ) {
            Ok(stdout) => CommandResult {
                status: Some(0),
                stdout,
            },
            Err(_) => CommandResult {
                status: Some(1),
                stdout: String::new(),
            },
        }
    }
    fn cpu_count(&self) -> usize {
        std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1)
    }
    fn total_memory_bytes(&self) -> u64 {
        linux_total_memory_bytes()
    }
    fn local_addresses(&self) -> Vec<String> {
        linux_local_addresses()
    }
    fn disk_stats(&self, path: &Path) -> Result<DiskStats, AcademyError> {
        unix_disk_stats(path)
    }
}

/// Query busy ports on `address` using `luminovia-maintenance --academy-ingress`.
pub fn busy_academy_ingress_ports(output: &str, address: &str) -> Result<Vec<u16>, AcademyError> {
    let res = academy_plan(
        "--academy-ingress",
        &json!({
            "address": address,
            "local": [],
            "listeners": output,
        }),
    )?;
    let arr = res
        .get("busy")
        .and_then(Value::as_array)
        .ok_or_else(|| AcademyError::new("academy_plan_invalid", "academy_plan_invalid"))?;
    Ok(arr
        .iter()
        .filter_map(|v| v.as_u64().and_then(|n| u16::try_from(n).ok()))
        .collect())
}

fn read_docker_info(res: &CommandResult) -> Option<Value> {
    if res.status != Some(0) {
        return None;
    }
    let info: Value = serde_json::from_str(&res.stdout).ok()?;
    let os_type = info.get("OSType").and_then(Value::as_str)?;
    let ncpu = info.get("NCPU").and_then(Value::as_i64)?;
    let mem = info.get("MemTotal").and_then(Value::as_i64)?;
    let docker_root = info.get("DockerRootDir").and_then(Value::as_str)?;
    let sec_opts = info.get("SecurityOptions").and_then(Value::as_array)?;
    if os_type != "linux"
        || ncpu <= 0
        || mem <= 0
        || !docker_root.starts_with('/')
        || sec_opts.iter().any(|v| v.to_string().contains("rootless"))
    {
        return None;
    }
    Some(info)
}

fn pick_keys(val: &Value, keys: &[&str]) -> Value {
    let mut map = serde_json::Map::new();
    for k in keys {
        if let Some(v) = val.get(*k) {
            map.insert((*k).to_owned(), v.clone());
        }
    }
    Value::Object(map)
}

fn pick_env(env: &BTreeMap<String, String>, keys: &[&str]) -> Value {
    let mut map = serde_json::Map::new();
    for k in keys {
        if let Some(v) = env.get(*k) {
            map.insert((*k).to_owned(), Value::String(v.clone()));
        }
    }
    Value::Object(map)
}

/// Evaluate host readiness for one verified Academy staging plan without `python3`.
pub fn check_academy_host(
    root: &Path,
    config: &Value,
    plan: &Value,
    public_config: &BTreeMap<String, String>,
    probes: &dyn HostProbes,
) -> Result<Value, AcademyError> {
    let platform = probes.platform();
    let architecture = probes.architecture();
    let mut facts = json!({
        "platform": platform,
        "architecture": architecture,
        "private_runtime": false,
    });
    if platform != "linux" || !matches!(architecture, "x64" | "arm64") {
        return probes.plan("--academy-host", &facts);
    }

    let distribution = probes
        .os_release()
        .and_then(|s| parse_env_str(&s).get("ID").cloned());
    facts["distribution"] = distribution.map_or(Value::Null, Value::String);

    let canonical_ok = root.is_absolute()
        && root.components().all(|c| {
            !matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        });
    let subdirs = ["", "data", "backups", "browser"];
    if !canonical_ok
        || !subdirs.iter().all(|sub| {
            probes.is_private_directory(&if sub.is_empty() {
                root.to_path_buf()
            } else {
                root.join(sub)
            })
        })
    {
        return probes.plan("--academy-host", &facts);
    }

    let target_check = (|| -> Result<(String, Vec<String>), AcademyError> {
        let id_bytes = probes.read_private(&root.join("installation.json"))?;
        let identity: Value = serde_json::from_slice(&id_bytes)
            .map_err(|_| AcademyError::new("academy_plan_invalid", "academy_plan_invalid"))?;
        let env = parse_env_bytes(&probes.read_private(&root.join("runtime.env"))?)?;
        let target_payload = json!({
            "mode": "host",
            "root": root.to_string_lossy(),
            "config": pick_keys(config, &[
                "installation_id", "edition", "portal_origin", "api_base_url",
                "compose_project", "backend_network", "data_directory", "backup_directory",
            ]),
            "identity": pick_keys(&identity, &[
                "version", "browser_directory", "installation_id", "edition",
                "portal_origin", "api_base_url", "compose_project", "backend_network",
                "data_directory", "backup_directory",
            ]),
            "runtime": pick_env(&env, &[
                "ACADEMY_INSTALLATION_ID", "ACADEMY_EDITION", "COMPOSE_PROJECT_NAME",
                "PORTAL_BACKEND_NETWORK", "PORTAL_DATA_DIR", "PORTAL_WWW_DIR",
                "PORTAL_DOMAIN", "PORTAL_APP_ORIGIN", "SUPABASE_PUBLIC_URL",
                "SUPABASE_PUBLISHABLE_KEY",
            ]),
            "publishable": public_config.get("VITE_SUPABASE_PUBLISHABLE_KEY").cloned().unwrap_or_default(),
            "installation_id": plan["release"]["installation_id"],
            "edition": plan["release"]["edition"],
            "portal_origin": plan["browser"]["origin"],
        });
        let target_res = probes.plan("--academy-target", &target_payload)?;
        if target_res.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(AcademyError::new(
                "academy_plan_invalid",
                "academy_plan_invalid",
            ));
        }
        let overlay = academy_mail_overlay(&env, true)?;
        let addr = env.get("ACADEMY_BIND_ADDRESS").cloned().unwrap_or_default();
        Ok((addr, overlay))
    })();

    let Ok((address, mail_overlay)) = target_check else {
        return probes.plan("--academy-host", &facts);
    };
    facts["private_runtime"] = json!(true);
    facts["node_version"] = json!(probes.node_version());
    facts["pinned_node"] = json!(probes.pinned_node());

    let rev = probes.run_cmd("git", &["rev-parse", "--verify", "HEAD"]);
    let diff = probes.run_cmd("git", &["diff", "--quiet", "HEAD", "--"]);
    facts["revision"] = if rev.status == Some(0) {
        json!(rev.stdout.trim())
    } else {
        Value::Null
    };
    facts["expected_revision"] = plan["release"]["source_revision"].clone();
    facts["clean"] = json!(diff.status == Some(0));
    facts["flock"] = json!(probes.run_cmd("flock", &["--version"]).status == Some(0));
    facts["age"] = json!(probes.run_cmd("age", &["--version"]).status == Some(0));

    let docker_args = ["--host", "unix:///var/run/docker.sock"];
    let info = read_docker_info(&probes.run_cmd(
        "docker",
        &[
            docker_args[0],
            docker_args[1],
            "info",
            "--format",
            "{{json .}}",
        ],
    ));
    facts["docker_arch"] = info
        .as_ref()
        .and_then(|i| i.get("Architecture").and_then(Value::as_str))
        .map_or(Value::Null, |s| json!(s));

    let runtime_env_str = root.join("runtime.env").to_string_lossy().into_owned();
    let compose_ok = if info.is_some() {
        let mut cargs = vec![
            "--host",
            "unix:///var/run/docker.sock",
            "compose",
            "--env-file",
            &runtime_env_str,
            "-f",
            "deploy/hostinger/selfhost/compose.yml",
            "-f",
            "deploy/academy/compose.override.yml",
        ];
        for arg in &mail_overlay {
            cargs.push(arg.as_str());
        }
        cargs.extend([
            "--profile",
            "ingress",
            "--profile",
            "notification-mail",
            "config",
            "--quiet",
        ]);
        probes.run_cmd("docker", &cargs).status == Some(0)
    } else {
        false
    };
    facts["compose"] = json!(compose_ok);

    if let Some(ref doc_info) = info {
        let docker_root = doc_info["DockerRootDir"].as_str().unwrap_or("/");
        let disk_paths = [
            root.to_path_buf(),
            root.join("data"),
            root.join("backups"),
            PathBuf::from(docker_root),
        ];
        let disks = disk_paths
            .iter()
            .map(|p| probes.disk_stats(p).map(|d| json!([d.device, d.available])))
            .collect::<Result<Vec<Value>, _>>()
            .ok();
        let quota = match &plan["licensed_limits"]["storage_bytes"] {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            _ => "0".to_owned(),
        };
        facts["capacity"] = json!({
            "cores": [doc_info["NCPU"], probes.cpu_count()],
            "memory": [doc_info["MemTotal"], probes.total_memory_bytes()],
            "quota": quota,
            "disks": disks,
        });
    }

    let listeners = probes.run_cmd("ss", &["-Hln", "-t", "( sport = :80 or sport = :443 )"]);
    facts["ingress"] = json!({
        "address": address,
        "local": probes.local_addresses(),
        "listeners": if listeners.status == Some(0) { Value::String(listeners.stdout) } else { Value::Null },
    });
    probes.plan("--academy-host", &facts)
}

/// CLI entrypoint for `--academy-host-preflight`.
/// Accepts `--root <RUNTIME_ROOT> --target <TARGET_JSON> --public-env <PUBLIC_ENV> --plan <PLAN_JSON_OR_->`
pub async fn run(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --academy-host-preflight --root <RUNTIME_ROOT> --target <TARGET_JSON> --public-env <PUBLIC_ENV> --plan <PLAN_JSON_OR_->\n       luminovia-ops --academy-host-preflight --busy-ports <ADDRESS> (reads ss output on stdin)"
        );
        return ExitCode::SUCCESS;
    }
    let owned = args.to_vec();
    let res = tokio::task::spawn_blocking(move || execute_cli(&owned)).await;
    match res {
        Ok(Ok((report, blocked))) => {
            println!("{report}");
            if blocked {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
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

fn execute_cli(args: &[String]) -> Result<(Value, bool), AcademyError> {
    if args.len() == 2 && args[0] == "--busy-ports" {
        use std::io::Read;
        let mut buf = String::new();
        std::io::stdin()
            .lock()
            .take(1024 * 1024)
            .read_to_string(&mut buf)
            .map_err(|e| AcademyError::new("academy_host_input", e.to_string()))?;
        let ports = busy_academy_ingress_ports(&buf, &args[1])?;
        return Ok((json!(ports), false));
    }
    let mut root: Option<PathBuf> = None;
    let mut target: Option<PathBuf> = None;
    let mut public_env: Option<PathBuf> = None;
    let mut plan_arg: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--root" => {
                i += 1;
                root = args.get(i).map(PathBuf::from);
            }
            "--target" => {
                i += 1;
                target = args.get(i).map(PathBuf::from);
            }
            "--public-env" => {
                i += 1;
                public_env = args.get(i).map(PathBuf::from);
            }
            "--plan" => {
                i += 1;
                plan_arg = args.get(i).cloned();
            }
            _ => {
                return Err(AcademyError::new(
                    "academy_host_usage",
                    "Invalid --academy-host-preflight arguments.",
                ));
            }
        }
        i += 1;
    }
    let (Some(root), Some(target), Some(public_env), Some(plan_arg)) =
        (root, target, public_env, plan_arg)
    else {
        return Err(AcademyError::new(
            "academy_host_usage",
            "Missing required arguments for --academy-host-preflight.",
        ));
    };
    let config: Value = serde_json::from_slice(&read_private_file(
        &target,
        16_384,
        "academy_staging_input_file",
    )?)
    .map_err(|e| AcademyError::new("academy_host_input", e.to_string()))?;
    let pub_bytes = super::common::read_handoff_bounded(&public_env, false)?;
    let public_config = parse_env_bytes(&pub_bytes)?;
    let plan_bytes = if plan_arg == "-" {
        use std::io::Read;
        let mut buf = Vec::new();
        std::io::stdin()
            .lock()
            .take(65_536)
            .read_to_end(&mut buf)
            .map_err(|e| AcademyError::new("academy_host_input", e.to_string()))?;
        buf
    } else {
        read_private_file(Path::new(&plan_arg), 65_536, "academy_staging_input_file")?
    };
    let plan: Value = serde_json::from_slice(&plan_bytes)
        .map_err(|e| AcademyError::new("academy_host_input", e.to_string()))?;
    let probes = LiveHostProbes::new(checkout_root());
    let report = check_academy_host(&root, &config, &plan, &public_config, &probes)?;
    let blocked = report.get("status").and_then(Value::as_str) == Some("blocked");
    Ok((report, blocked))
}

#[cfg(test)]
#[path = "host_preflight_tests.rs"]
mod tests;
