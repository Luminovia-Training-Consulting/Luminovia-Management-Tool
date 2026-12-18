//! Binary-level integration tests for local ops and runtime supervisor subcommands
//! (`--portal`, `--runtime-supervisor`, `--local-check`, `--persistence-check`).
//!
//! Ported from `scripts/runtime-first-start.test.mjs`, `scripts/runtime-stop.test.mjs`,
//! `scripts/runtime-supervisor-cancellation.test.mjs`, and `scripts/runtime-persistence-check.mjs`.
#![cfg(feature = "finance-db")]

use std::path::PathBuf;
use std::process::Command;

fn ops_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_luminovia-ops"))
}

#[test]
fn local_runtime_subcommands_expose_help_and_validate_arguments() {
    for sub in [
        "--portal",
        "--runtime-supervisor",
        "--local-check",
        "--persistence-check",
        "--local-bootstrap",
        "--local-credentials",
        "--local-env",
        "--local-reset",
        "--local-seed",
        "--local-functions-ready",
    ] {
        let out = Command::new(ops_bin())
            .args([sub, "--help"])
            .output()
            .expect("luminovia-ops --help must execute");
        assert!(
            out.status.success(),
            "{sub} --help failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let bad_sup = Command::new(ops_bin())
        .args(["--runtime-supervisor", "not-a-uuid"])
        .output()
        .expect("luminovia-ops must execute");
    assert!(!bad_sup.status.success());
    assert!(String::from_utf8_lossy(&bad_sup.stderr).contains("Invalid supervisor session"));

    let bad_check = Command::new(ops_bin())
        .args(["--local-check", "--unexpected"])
        .output()
        .expect("luminovia-ops must execute");
    assert!(!bad_check.status.success());

    let bad_persist = Command::new(ops_bin())
        .args(["--persistence-check", "--unexpected"])
        .output()
        .expect("luminovia-ops must execute");
    assert!(!bad_persist.status.success());
}

#[cfg(not(target_os = "linux"))]
#[test]
fn portal_launcher_refuses_non_linux_start_while_allowing_help() {
    let help = Command::new(ops_bin())
        .args(["--portal", "help"])
        .output()
        .expect("luminovia-ops --portal help must execute");
    assert!(help.status.success());

    let start = Command::new(ops_bin())
        .args(["--portal", "start"])
        .output()
        .expect("luminovia-ops --portal start must execute");
    assert!(!start.status.success());
    assert!(String::from_utf8_lossy(&start.stderr).contains("currently tested on Linux"));
}

#[cfg(target_os = "linux")]
mod linux_runtime {
    use super::ops_bin;
    use serde_json::{Value, json};
    use std::fs;
    use std::net::TcpListener;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    fn write_exec(path: &Path, content: &str) {
        fs::write(path, content).expect("write executable fixture");
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod +x");
    }

    fn inherited_path(bin_dir: &Path) -> String {
        let base = std::env::var("PATH").unwrap_or_default();
        format!("{}:{base}", bin_dir.display())
    }

    fn launch_first_start(
        endpoint: &str,
        initial: &str,
        service: &str,
        port: u16,
        foreign_project: bool,
        action: &str,
    ) -> (String, Vec<String>) {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        for sub in ["bin", "supabase"] {
            fs::create_dir_all(root.join(sub)).unwrap();
        }
        fs::write(root.join("package.json"), "{}").unwrap();
        fs::write(root.join("package-lock.json"), "{}").unwrap();
        fs::write(
            root.join("supabase/config.toml"),
            format!(
                "project_id = \"luminovia-portal\"\n[api]\nport = 54321\n[db]\nport = 54322\n[local_smtp]\nport = 54324\n[auth]\nsite_url = \"http://127.0.0.1:{port}\"\n"
            ),
        )
        .unwrap();

        let trace = root.join("trace");
        fs::write(&trace, "").unwrap();
        let ready = root.join("ready");
        if initial == "ready" {
            fs::write(&ready, "").unwrap();
        }

        let docker_script = r#"#!/bin/sh
if [ "$1" = context ]; then
    echo "$FIXTURE_ENDPOINT"
    exit 0
fi
if [ "$1" = ps ]; then
    echo "docker ps" >> "$FIXTURE_TRACE"
    if [ "$FIXTURE_FOREIGN_PROJECT" = true ]; then echo supabase_edge_runtime_luminovia-portal; fi
    exit 0
fi
echo "docker info" >> "$FIXTURE_TRACE"
if [ -f "$FIXTURE_READY" ]; then
    echo 29.0.0
elif [ "$FIXTURE_INITIAL" = slow ]; then
    touch "$FIXTURE_READY"
    exec sleep 30
elif [ "$FIXTURE_INITIAL" = denied ]; then
    echo "permission denied while trying to connect to the Docker daemon" >&2
    exit 1
else
    echo "Cannot connect to the Docker daemon at $FIXTURE_ENDPOINT" >&2
    exit 1
fi
"#;
        let systemctl_script = r#"#!/bin/sh
echo "systemctl $*" >> "$FIXTURE_TRACE"
[ "$FIXTURE_SERVICE" = ready ] || exit 1
touch "$FIXTURE_READY"
"#;
        let npm_script = r#"#!/bin/sh
echo "npm $*" >> "$FIXTURE_TRACE"
echo "Fixture reached dependency installation" >&2
exit 77
"#;

        write_exec(&root.join("bin/docker"), docker_script);
        write_exec(&root.join("bin/systemctl"), systemctl_script);
        write_exec(&root.join("bin/npm"), npm_script);

        let mut cmd = Command::new(ops_bin());
        cmd.args(["--portal", action])
            .current_dir(root)
            .env_clear()
            .env("PATH", inherited_path(&root.join("bin")))
            .env("FIXTURE_ENDPOINT", endpoint)
            .env("FIXTURE_INITIAL", initial)
            .env("FIXTURE_SERVICE", service)
            .env("FIXTURE_TRACE", &trace)
            .env(
                "FIXTURE_FOREIGN_PROJECT",
                if foreign_project { "true" } else { "false" },
            )
            .env("FIXTURE_READY", &ready);

        let out = cmd.output().expect("execute luminovia-ops --portal");
        assert!(!out.status.success(), "expected failure status 1");
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let calls: Vec<String> = fs::read_to_string(&trace)
            .unwrap()
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        (combined, calls)
    }

    #[test]
    fn first_start_probing_retry_systemd_and_safety_checks() {
        let (out, calls) = launch_first_start(
            "unix:///var/run/docker.sock",
            "offline",
            "ready",
            0,
            false,
            "start",
        );
        assert_eq!(
            calls,
            vec![
                "docker info",
                "systemctl --no-ask-password start docker.service",
                "docker info",
                "docker ps",
                "npm ci",
            ]
        );
        assert!(
            out.contains("Fixture reached dependency installation"),
            "{out}"
        );

        let (_, ready_calls) = launch_first_start(
            "unix:///var/run/docker.sock",
            "ready",
            "ready",
            0,
            false,
            "start",
        );
        assert_eq!(ready_calls, vec!["docker info", "docker ps", "npm ci"]);

        let (slow_out, slow_calls) = launch_first_start(
            "unix:///var/run/docker.sock",
            "slow",
            "ready",
            0,
            false,
            "start",
        );
        assert_eq!(
            slow_calls,
            vec!["docker info", "docker info", "docker ps", "npm ci"]
        );
        assert!(slow_out.contains("Fixture reached dependency installation"));

        let (fail_svc, fail_svc_calls) = launch_first_start(
            "unix:///var/run/docker.sock",
            "offline",
            "failed",
            0,
            false,
            "start",
        );
        assert_eq!(
            fail_svc_calls,
            vec![
                "docker info",
                "systemctl --no-ask-password start docker.service",
                "docker info",
            ]
        );
        assert!(
            fail_svc.contains("systemctl start docker.service"),
            "{fail_svc}"
        );

        let (custom_out, custom_calls) = launch_first_start(
            "unix:///run/user/1234/docker.sock",
            "offline",
            "ready",
            0,
            false,
            "start",
        );
        assert_eq!(custom_calls, vec!["docker info"]);
        assert!(
            custom_out.contains("check your Docker context"),
            "{custom_out}"
        );

        let (denied_out, denied_calls) = launch_first_start(
            "unix:///var/run/docker.sock",
            "denied",
            "ready",
            0,
            false,
            "start",
        );
        assert_eq!(denied_calls, vec!["docker info"]);
        assert!(
            denied_out.contains("Docker socket access was denied"),
            "{denied_out}"
        );

        let (remote_out, remote_calls) = launch_first_start(
            "ssh://example.invalid",
            "offline",
            "ready",
            0,
            false,
            "start",
        );
        assert!(remote_calls.is_empty());
        assert!(
            remote_out.contains("refuses a remote Docker context"),
            "{remote_out}"
        );

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (port_out, port_calls) = launch_first_start(
            "unix:///var/run/docker.sock",
            "ready",
            "ready",
            port,
            false,
            "start",
        );
        assert!(port_out.contains(&format!("Local portal port {port} is already in use")));
        assert!(port_out.contains("run ./portal stop in that checkout"));
        assert_eq!(port_calls, vec!["docker info"]);
        drop(listener);

        for action in ["start", "stop", "restart"] {
            let (fg_out, fg_calls) = launch_first_start(
                "unix:///var/run/docker.sock",
                "ready",
                "ready",
                0,
                true,
                action,
            );
            assert!(fg_out.contains("Local project luminovia-portal is already running"));
            assert_eq!(fg_calls, vec!["docker info", "docker ps"]);
        }
    }

    fn stop_fixture(phase: &str) -> (bool, String, Value) {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(root.join("supabase")).unwrap();
        fs::create_dir_all(root.join(".local")).unwrap();
        fs::write(
            root.join("supabase/config.toml"),
            "project_id = \"luminovia-portal\"\n[api]\nport = 54321\n[db]\nport = 54322\n[local_smtp]\nport = 54324\n[auth]\nsite_url = \"http://127.0.0.1:5173\"\n",
        )
        .unwrap();
        write_exec(
            &root.join("bin/docker"),
            "#!/bin/sh\nif [ \"$1\" = context ]; then echo unix:///owned-fixture.sock; else echo 29.0.0; fi\n",
        );

        let session = "11111111-2222-4333-8444-555555555555";
        let state_file = root.join(".local/runtime.json");
        let term_write = if phase == "missing" {
            String::new()
        } else {
            format!(
                "printf '{{\"pid\":%s,\"session\":\"%s\",\"phase\":\"{phase}\",\"message\":\"Fictional cleanup result\"}}\\n' \"$$\" \"{session}\" > \"$STATE_FILE\""
            )
        };
        let exit_code = if phase == "failed" { 1 } else { 0 };
        let sup_script_path = root.join("bin/fake-supervisor.sh");
        write_exec(
            &sup_script_path,
            &format!(
                "#!/bin/sh\nSTATE_FILE='{}'\non_term() {{\n  {term_write}\n  exit {exit_code}\n}}\ntrap on_term TERM\nprintf '{{\"pid\":%s,\"session\":\"%s\",\"phase\":\"ready\"}}\\n' \"$$\" \"{session}\" > \"$STATE_FILE\"\nsleep 5 &\nwait $!\n",
                state_file.display()
            ),
        );
        let canon = fs::canonicalize(root).unwrap();
        let mut child = Command::new("/bin/sh")
            .args([
                sup_script_path.to_str().unwrap(),
                "--runtime-supervisor",
                "--checkout",
                canon.to_str().unwrap(),
                session,
            ])
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn fake supervisor");

        let deadline = Instant::now() + Duration::from_secs(2);
        while !state_file.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            state_file.exists(),
            "fixture supervisor must write ready state"
        );

        let out = Command::new(ops_bin())
            .args(["--portal", "stop"])
            .current_dir(root)
            .env("PATH", inherited_path(&root.join("bin")))
            .env("DOCKER_HOST", "unix:///owned-fixture.sock")
            .env("DOCKER_CONTEXT", "")
            .output()
            .expect("execute --portal stop");

        let _ = child.kill();
        let _ = child.wait();
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let state: Value = serde_json::from_str(&fs::read_to_string(&state_file).unwrap()).unwrap();
        (out.status.success(), combined, state)
    }

    #[test]
    fn stop_requires_matching_supervisor_cleanup_acknowledgement() {
        let (ok, out, state) = stop_fixture("stopped");
        assert!(ok, "{out}");
        assert!(out.contains("stopped"));
        assert_eq!(state["phase"], "stopped");

        let (fail_ok, fail_out, fail_state) = stop_fixture("failed");
        assert!(!fail_ok);
        assert_eq!(fail_state["phase"], "failed");
        assert!(
            fail_out.contains("shutdown was not confirmed"),
            "{fail_out}"
        );

        let (miss_ok, miss_out, miss_state) = stop_fixture("missing");
        assert!(!miss_ok);
        assert_eq!(miss_state["phase"], "ready");
        assert!(
            miss_out.contains("shutdown was not confirmed"),
            "{miss_out}"
        );
    }

    #[test]
    fn supervisor_cancellation_waits_for_startup_subprocess_before_cleaning_docker() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        for folder in ["supabase/migrations", "node_modules/.bin", "bin"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let project = "luminovia-portal-test-1234abcd";
        let network = format!("portal_network_{project}");
        fs::write(
            root.join("supabase/config.toml"),
            format!(
                "project_id = \"{project}\"\n[api]\nport = 55321\n[db]\nport = 55322\n[local_smtp]\nport = 55324\n[auth]\nsite_url = \"http://127.0.0.1:0\"\n"
            ),
        )
        .unwrap();
        fs::write(
            root.join("supabase/migrations/20261115000000_fixture.sql"),
            "begin; select 1; commit;",
        )
        .unwrap();

        let trace = root.join("trace");
        let startup_pid = root.join("startup-pid");
        let net_json = json!([{
            "Name": network,
            "Labels": {"org.luminovia.portal": project, "org.luminovia.portal.network": "loopback-v1"},
            "Driver": "bridge",
            "Options": {"com.docker.network.bridge.host_binding_ipv4": "127.0.0.1"}
        }])
        .to_string();

        write_exec(
            &root.join("bin/docker"),
            &format!(
                "#!/bin/sh\nif [ \"$1\" = network ] && [ \"$2\" = ls ]; then echo \"{network}\"; exit 0; fi\nif [ \"$1\" = network ] && [ \"$2\" = inspect ]; then echo '{}'; exit 0; fi\nif [ \"$1\" = network ] && [ \"$2\" = rm ]; then echo \"network removed\" >> \"{}\"; exit 0; fi\nexit 0\n",
                net_json.replace('\'', "'\"'\"'"),
                trace.display()
            ),
        );
        write_exec(
            &root.join("node_modules/.bin/supabase"),
            &format!(
                "#!/bin/sh\nTRACE=\"{}\"\nPIDF=\"{}\"\nif [ \"$1\" = start ]; then\n  trap 'echo \"start signalled\" >> \"$TRACE\"; sleep 0.12; echo \"start exited\" >> \"$TRACE\"; exit 0' TERM\n  echo \"start entered\" >> \"$TRACE\"\n  echo $$ > \"$PIDF\"\n  sleep 4 &\n  wait $!\nelse\n  echo \"$1\" >> \"$TRACE\"\nfi\n",
                trace.display(),
                startup_pid.display()
            ),
        );

        let session = "22222222-3333-4444-8555-666666666666";
        let canon = fs::canonicalize(root).unwrap();
        let mut sup = Command::new(ops_bin())
            .args([
                "--runtime-supervisor",
                "--checkout",
                canon.to_str().unwrap(),
                session,
            ])
            .current_dir(root)
            .env("PATH", inherited_path(&root.join("bin")))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn runtime supervisor");

        let deadline = Instant::now() + Duration::from_secs(4);
        while !startup_pid.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(startup_pid.exists(), "isolated supabase start must enter");

        let pid = rustix::process::Pid::from_raw(sup.id() as i32).unwrap();
        rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();
        let status = sup.wait().expect("wait supervisor");
        assert!(status.success(), "supervisor exit: {:?}", status.code());

        let recorded: Vec<String> = fs::read_to_string(&trace)
            .unwrap()
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        assert_eq!(
            recorded,
            vec![
                "start entered",
                "start signalled",
                "start exited",
                "stop",
                "network removed",
            ]
        );
        let state: Value =
            serde_json::from_str(&fs::read_to_string(root.join(".local/runtime.json")).unwrap())
                .unwrap();
        assert_eq!(state["phase"], "stopped");
    }

    #[test]
    fn live_docker_persistence_probe_runs_only_when_portal_test_mode_is_enabled() {
        if std::env::var("PORTAL_TEST_MODE").as_deref() != Ok("1") {
            return;
        }
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf();
        let out = Command::new(ops_bin())
            .arg("--persistence-check")
            .current_dir(&repo_root)
            .output()
            .expect("execute --persistence-check");
        assert!(
            out.status.success(),
            "--persistence-check failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
