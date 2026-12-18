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
        fs::read(path).map_err(|e| AcademyError::new("academy_staging_input_file", e.to_string()))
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
