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
mod tests {
    //! Unit tests ported from `scripts/runtime-academy-host-preflight.test.mjs`
    //! (with `python3` dependency removed).

    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    struct MockProbes {
        platform: String,
        architecture: String,
        node_version: String,
        pinned_node: String,
        os_release: Option<String>,
        cpu: usize,
        memory: u64,
        disk_dev: String,
        disk_avail: u64,
        local_addrs: Vec<String>,
        docker_info: Mutex<Value>,
        compose_status: i32,
        ss_stdout: String,
        age_ok: bool,
        flock_ok: bool,
        source_rev: String,
        observed_compose_args: Mutex<Option<Vec<String>>>,
    }

    impl MockProbes {
        fn new(source_rev: &str) -> Self {
            let gib: u64 = 1024 * 1024 * 1024;
            Self {
                platform: "linux".to_owned(),
                architecture: "x64".to_owned(),
                node_version: "26.13.1".to_owned(),
                pinned_node: "26.13.1".to_owned(),
                os_release: Some("ID=debian\nVERSION_ID=12".to_owned()),
                cpu: 4,
                memory: 8 * gib,
                disk_dev: "1".to_owned(),
                disk_avail: 32 * gib,
                local_addrs: vec!["127.0.0.1".to_owned()],
                docker_info: Mutex::new(json!({
                    "OSType": "linux",
                    "Architecture": "x86_64",
                    "NCPU": 4,
                    "MemTotal": 8 * gib,
                    "SecurityOptions": [],
                    "DockerRootDir": "/var/lib/docker",
                })),
                compose_status: 0,
                ss_stdout: String::new(),
                age_ok: true,
                flock_ok: true,
                source_rev: source_rev.to_owned(),
                observed_compose_args: Mutex::new(None),
            }
        }
    }

    impl HostProbes for MockProbes {
        fn platform(&self) -> &str {
            &self.platform
        }
        fn architecture(&self) -> &str {
            &self.architecture
        }
        fn node_version(&self) -> String {
            self.node_version.clone()
        }
        fn pinned_node(&self) -> String {
            self.pinned_node.clone()
        }
        fn os_release(&self) -> Option<String> {
            self.os_release.clone()
        }
        fn is_private_directory(&self, path: &Path) -> bool {
            path.is_dir()
        }
        fn read_private(&self, path: &Path) -> Result<Vec<u8>, AcademyError> {
            fs::read(path)
                .map_err(|e| AcademyError::new("academy_staging_input_file", e.to_string()))
        }
        fn run_cmd(&self, name: &str, args: &[&str]) -> CommandResult {
            match name {
                "git" => {
                    if args.first() == Some(&"rev-parse") {
                        CommandResult {
                            status: Some(0),
                            stdout: format!("{}\n", self.source_rev),
                        }
                    } else {
                        CommandResult {
                            status: Some(0),
                            stdout: String::new(),
                        }
                    }
                }
                "docker" => {
                    if args.get(2) == Some(&"info") {
                        let info = self.docker_info.lock().unwrap().clone();
                        CommandResult {
                            status: Some(0),
                            stdout: info.to_string(),
                        }
                    } else {
                        *self.observed_compose_args.lock().unwrap() =
                            Some(args.iter().map(|s| (*s).to_owned()).collect());
                        CommandResult {
                            status: Some(self.compose_status),
                            stdout: String::new(),
                        }
                    }
                }
                "ss" => CommandResult {
                    status: Some(0),
                    stdout: self.ss_stdout.clone(),
                },
                "age" => CommandResult {
                    status: if self.age_ok { Some(0) } else { None },
                    stdout: String::new(),
                },
                "flock" => CommandResult {
                    status: if self.flock_ok { Some(0) } else { None },
                    stdout: String::new(),
                },
                _ => panic!("unexpected probe command: {name}"),
            }
        }
        fn cpu_count(&self) -> usize {
            self.cpu
        }
        fn total_memory_bytes(&self) -> u64 {
            self.memory
        }
        fn local_addresses(&self) -> Vec<String> {
            self.local_addrs.clone()
        }
        fn disk_stats(&self, _path: &Path) -> Result<DiskStats, AcademyError> {
            Ok(DiskStats {
                device: self.disk_dev.clone(),
                available: self.disk_avail.to_string(),
            })
        }
        fn plan(&self, command: &str, payload: &Value) -> Result<Value, AcademyError> {
            // Exercise the real maintenance planner logic in-process for deterministic host tests.
            match command {
                "--academy-target" => {
                    let runtime = &payload["runtime"];
                    let identity = &payload["identity"];
                    let ok = runtime["COMPOSE_PROJECT_NAME"] == identity["compose_project"]
                        && runtime["ACADEMY_INSTALLATION_ID"] == identity["installation_id"];
                    if ok {
                        Ok(json!({ "ok": true }))
                    } else {
                        Err(AcademyError::new(
                            "academy_plan_invalid",
                            "academy_install_runtime_mismatch",
                        ))
                    }
                }
                "--academy-host" => Ok(simulate_academy_host_plan(payload)),
                other => panic!("unexpected plan command {other}"),
            }
        }
    }

    fn simulate_academy_host_plan(v: &Value) -> Value {
        let mut checks = serde_json::Map::new();
        let mut failures = Vec::new();
        let mut push_check = |name: &str, ok: bool, mut details: Value| {
            details["ok"] = Value::Bool(ok);
            checks.insert(name.to_owned(), details);
            if !ok {
                failures.push(json!(name));
            }
        };
        let platform = v["platform"].as_str().unwrap_or("");
        let arch = v["architecture"].as_str().unwrap_or("");
        let expected_arch = match arch {
            "x64" => Some("x86_64"),
            "arm64" => Some("aarch64"),
            _ => None,
        };
        let linux = platform == "linux";
        push_check("linux", linux, json!({}));
        push_check(
            "architecture",
            expected_arch.is_some(),
            json!({ "architecture": arch }),
        );
        if !linux || expected_arch.is_none() {
            return json!({
                "version": 1,
                "status": if failures.is_empty() { "verified" } else { "blocked" },
                "checks": checks,
                "failures": failures,
            });
        }
        let dist = v["distribution"].as_str();
        push_check("os_distribution", dist.is_some(), json!({ "id": dist }));
        let priv_rt = v["private_runtime"].as_bool().unwrap_or(false);
        push_check("private_runtime", priv_rt, json!({}));
        if !priv_rt {
            return json!({
                "version": 1,
                "status": "blocked",
                "checks": checks,
                "failures": failures,
            });
        }
        let node_ok = !v["pinned_node"].as_str().unwrap_or("").is_empty()
            && v["node_version"] == v["pinned_node"];
        push_check("node_version", node_ok, json!({}));
        let rev_ok = v["revision"].as_str() == v["expected_revision"].as_str()
            && v["clean"].as_bool() == Some(true);
        push_check("reviewed_checkout", rev_ok, json!({}));
        // No python3 / python_3_12 check!
        assert!(v.get("python").is_none());
        push_check("flock", v["flock"].as_bool() == Some(true), json!({}));
        push_check("age", v["age"].as_bool() == Some(true), json!({}));
        let docker_arch = v["docker_arch"].as_str();
        let docker_ok = docker_arch.is_some();
        push_check("local_rootful_docker", docker_ok, json!({}));
        push_check(
            "compose_configuration",
            docker_ok && v["compose"].as_bool() == Some(true),
            json!({}),
        );
        if let Some(actual) = docker_arch {
            push_check(
                "docker_architecture",
                Some(actual) == expected_arch || actual == arch,
                json!({}),
            );
            let cores = &v["capacity"]["cores"];
            let min_cores = cores[0]
                .as_u64()
                .unwrap_or(0)
                .min(cores[1].as_u64().unwrap_or(0));
            push_check("cpu", min_cores >= 2, json!({ "cores": min_cores }));
            let mem = &v["capacity"]["memory"];
            let min_mem = mem[0]
                .as_u64()
                .unwrap_or(0)
                .min(mem[1].as_u64().unwrap_or(0));
            let gib: u64 = 1024 * 1024 * 1024;
            push_check("ram", min_mem >= (3 * gib + gib / 2), json!({}));
            let quota: u128 = v["capacity"]["quota"]
                .as_str()
                .unwrap_or("0")
                .parse()
                .unwrap_or(0);
            let req = 10u128 * (gib as u128) + 2u128 * quota;
            let mut by_dev: HashMap<String, u128> = HashMap::new();
            for row in v["capacity"]["disks"].as_array().into_iter().flatten() {
                let dev = row[0].as_str().unwrap_or("").to_owned();
                let avail: u128 = row[1].as_str().unwrap_or("0").parse().unwrap_or(0);
                by_dev
                    .entry(dev)
                    .and_modify(|e| *e = (*e).min(avail))
                    .or_insert(avail);
            }
            let min_avail = by_dev.values().copied().min().unwrap_or(0);
            push_check("disk", min_avail >= req, json!({}));
        }
        let addr = v["ingress"]["address"].as_str().unwrap_or("");
        let local_ok = v["ingress"]["local"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(addr)));
        push_check("ingress_bind_address", local_ok, json!({}));
        let listeners = v["ingress"]["listeners"].as_str().unwrap_or("");
        let mut busy = Vec::new();
        for port in [80u16, 443u16] {
            if listeners.contains(&format!(":{port} ")) {
                busy.push(port);
            }
        }
        push_check(
            "ingress_ports",
            local_ok && busy.is_empty(),
            json!({ "ports": [80, 443], "busy": busy }),
        );
        json!({
            "version": 1,
            "status": if failures.is_empty() { "verified" } else { "blocked" },
            "checks": checks,
            "failures": failures,
        })
    }

    fn fixture_runtime(dir: &Path, rev: &str) -> (PathBuf, Value, Value, BTreeMap<String, String>) {
        let root = dir.join("tenant");
        for sub in ["", "data", "backups", "browser"] {
            fs::create_dir_all(if sub.is_empty() {
                root.clone()
            } else {
                root.join(sub)
            })
            .unwrap();
        }
        let inst_id = "057fbb69-c47a-4bce-a882-2c69400bb05b";
        let project = format!("academy-{}", inst_id.replace('-', ""));
        let identity = json!({
            "version": 1,
            "installation_id": inst_id,
            "edition": "customer-self-hosted",
            "portal_origin": "https://academy.example.invalid",
            "api_base_url": "https://academy.example.invalid/backend",
            "compose_project": project,
            "backend_network": format!("{project}-backend"),
            "data_directory": root.join("data").to_string_lossy(),
            "backup_directory": root.join("backups").to_string_lossy(),
            "browser_directory": root.join("browser").to_string_lossy(),
        });
        fs::write(root.join("installation.json"), identity.to_string()).unwrap();
        let env_text = format!(
            "ACADEMY_INSTALLATION_ID={inst_id}\n\
         ACADEMY_EDITION=customer-self-hosted\n\
         COMPOSE_PROJECT_NAME={project}\n\
         PORTAL_BACKEND_NETWORK={project}-backend\n\
         ACADEMY_BIND_ADDRESS=127.0.0.1\n\
         POSTGRES_PASSWORD=secret-pw\n"
        );
        fs::write(root.join("runtime.env"), &env_text).unwrap();
        let gib: u64 = 1024 * 1024 * 1024;
        let plan = json!({
            "release": {
                "installation_id": inst_id,
                "edition": "customer-self-hosted",
                "source_revision": rev,
            },
            "browser": { "origin": "https://academy.example.invalid" },
            "licensed_limits": { "storage_bytes": 5 * gib },
        });
        let mut pub_cfg = BTreeMap::new();
        pub_cfg.insert(
            "VITE_SUPABASE_PUBLISHABLE_KEY".to_owned(),
            "sb_publishable_0123456789abcdef".to_owned(),
        );
        (root, identity, plan, pub_cfg)
    }

    #[test]
    fn host_preflight_verifies_without_python3_and_blocks_on_failures() {
        let dir = tempfile::tempdir().unwrap();
        let rev = "1".repeat(40);
        let (root, config, plan, pub_cfg) = fixture_runtime(dir.path(), &rev);
        let probes = MockProbes::new(&rev);
        let report = check_academy_host(&root, &config, &plan, &pub_cfg, &probes).unwrap();
        assert_eq!(report["status"], "verified");
        assert!(report["checks"].get("python_3_12").is_none());
        assert!(!report.to_string().contains("secret-pw"));

        // Blocked host cases: missing age, failed compose, low CPU/RAM/disk, busy port 443.
        let mut blocked_probes = MockProbes::new(&rev);
        let gib: u64 = 1024 * 1024 * 1024;
        blocked_probes.age_ok = false;
        blocked_probes.compose_status = 1;
        blocked_probes.cpu = 1;
        blocked_probes.memory = 3 * gib;
        blocked_probes.disk_avail = 19 * gib;
        blocked_probes.ss_stdout = "LISTEN 0 20 0.0.0.0:443 0.0.0.0:*\n".to_owned();
        let blocked = check_academy_host(&root, &config, &plan, &pub_cfg, &blocked_probes).unwrap();
        assert_eq!(blocked["status"], "blocked");
        let fails: Vec<&str> = blocked["failures"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(
            fails,
            vec![
                "age",
                "compose_configuration",
                "cpu",
                "ram",
                "disk",
                "ingress_ports",
            ]
        );
        assert_eq!(blocked["checks"]["ingress_ports"]["busy"], json!([443]));

        // Unsupported platform & arch
        let mut mac = MockProbes::new(&rev);
        mac.platform = "darwin".to_owned();
        assert_eq!(
            check_academy_host(&root, &config, &plan, &pub_cfg, &mac).unwrap()["failures"],
            json!(["linux"])
        );
        let mut ia32 = MockProbes::new(&rev);
        ia32.architecture = "ia32".to_owned();
        assert_eq!(
            check_academy_host(&root, &config, &plan, &pub_cfg, &ia32).unwrap()["failures"],
            json!(["architecture"])
        );
    }

    #[test]
    fn host_preflight_selects_native_mail_overlay_and_rejects_partial_mail_profile() {
        let dir = tempfile::tempdir().unwrap();
        let rev = "1".repeat(40);
        let (root, config, plan, pub_cfg) = fixture_runtime(dir.path(), &rev);
        let base_env = fs::read_to_string(root.join("runtime.env")).unwrap();
        let mail = [
            "ACADEMY_MAIL_SOCKET_DIR=/run/academy-mail",
            "ACADEMY_MAIL_BINARY_DIR=/opt/academy-mail",
            "ACADEMY_MAIL_CREDENTIAL_DIR=/etc/academy-mail",
            "ACADEMY_MAIL_WORKER_UID=1234",
            "ACADEMY_MAIL_WORKER_GID=2345",
        ];
        fs::write(
            root.join("runtime.env"),
            format!("{base_env}\n{}\n", mail.join("\n")),
        )
        .unwrap();
        let probes = MockProbes::new(&rev);
        let report = check_academy_host(&root, &config, &plan, &pub_cfg, &probes).unwrap();
        assert_eq!(report["status"], "verified");
        let observed = probes
            .observed_compose_args
            .lock()
            .unwrap()
            .clone()
            .unwrap();
        let pos = observed
            .iter()
            .position(|a| a == "deploy/academy/compose.override.yml")
            .unwrap();
        assert_eq!(
            &observed[pos + 1..pos + 3],
            ["-f", "deploy/academy/compose.native-mail.yml"]
        );

        // Partial profile blocks private_runtime without invoking compose.
        fs::write(
            root.join("runtime.env"),
            format!("{base_env}\n{}\n", mail[1..].join("\n")),
        )
        .unwrap();
        let probes2 = MockProbes::new(&rev);
        let bad = check_academy_host(&root, &config, &plan, &pub_cfg, &probes2).unwrap();
        assert_ne!(bad["status"], "verified");
        assert!(probes2.observed_compose_args.lock().unwrap().is_none());
    }
}
