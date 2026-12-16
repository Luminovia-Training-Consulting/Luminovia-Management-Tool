//! Refuse Academy upgrades while either public entry point can accept requests.
//! Probe and execute against the same local daemon and Compose project.
use std::{
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const LIMIT: u64 = 64 * 1024;
const EXEC: &[&str] = &[
    "exec", "-T", "db", "psql", "-U", "postgres", "-d", "postgres",
];
const STATUS: &[&str] = &[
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
];

fn blocked() -> io::Error {
    io::Error::other("academy_install_ingress_must_be_stopped")
}

fn compose(root: &Path, runtime: &Path, project: &str, native_mail: bool) -> io::Result<Command> {
    let path = std::env::var_os("PATH")
        .filter(|p| !p.is_empty())
        .ok_or_else(blocked)?;
    if !root.is_absolute()
        || !runtime.is_absolute()
        || !project.strip_prefix("academy-").is_some_and(|id| {
            id.len() == 32
                && id
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
    {
        return Err(blocked());
    }
    let mut command = Command::new("docker");
    command
        .env_clear()
        .env("PATH", path)
        .args([
            "--host=unix:///var/run/docker.sock",
            "compose",
            "--env-file",
        ])
        .arg(runtime.join("runtime.env"))
        .args(["--project-name", project, "-f"])
        .arg(root.join("deploy/hostinger/selfhost/compose.yml"))
        .arg("-f")
        .arg(root.join("deploy/academy/compose.override.yml"));
    if native_mail {
        command
            .arg("-f")
            .arg(root.join("deploy/academy/compose.native-mail.yml"));
    }
    Ok(command)
}

fn stopped(mut probe: Command, timeout: Duration) -> io::Result<()> {
    let deadline = Instant::now() + timeout;
    let mut child = probe
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| blocked())?;
    let result = (|| {
        let output = child.stdout.take().ok_or_else(blocked)?;
        // A plugin can hang with an open pipe or close it before exiting.
        // Bound both stages by the same deadline and never log diagnostics.
        let (send, receive) = mpsc::channel();
        thread::Builder::new()
            .spawn(move || {
                let mut services = String::new();
                let valid = output.take(LIMIT + 1).read_to_string(&mut services).is_ok()
                    && services.len() <= LIMIT as usize
                    && services.split_whitespace().all(|name| {
                        !matches!(name, "web" | "api-ingress")
                            && name.bytes().all(|b| {
                                b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
                            })
                    });
                let _ = send.send(valid);
            })
            .map_err(|_| blocked())?;
        if receive.recv_timeout(deadline.saturating_duration_since(Instant::now())) != Ok(true) {
            return Err(blocked());
        }
        while Instant::now() < deadline {
            match child.try_wait().map_err(|_| blocked())? {
                Some(status) if status.success() => return Ok(()),
                Some(_) => return Err(blocked()),
                None => thread::sleep(Duration::from_millis(5)),
            }
        }
        Err(blocked())
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

pub(crate) fn checked_command(
    root: &Path,
    runtime: &Path,
    project: &str,
    native_mail: bool,
) -> io::Result<Command> {
    let mut probe = compose(root, runtime, project, native_mail)?;
    probe.args(STATUS);
    stopped(probe, Duration::from_secs(15))?;
    let mut command = compose(root, runtime, project, native_mail)?;
    command.args(EXEC);
    Ok(command)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn only_dedicated_local_project_and_all_active_states() {
        let build = |project| compose(Path::new("/release"), Path::new("/runtime"), project, false);
        assert!(build("academy-other").is_err());
        let project = format!("academy-{}", "a".repeat(32));
        let mut command = build(&project).unwrap();
        command.args(STATUS);
        assert_eq!(command.get_envs().count(), 1);
        assert_eq!(command.get_envs().next().unwrap().0, "PATH");
        let args = command
            .get_args()
            .map(|s| s.to_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            args,
            [
                "--host=unix:///var/run/docker.sock",
                "compose",
                "--env-file",
                "/runtime/runtime.env",
                "--project-name",
                &project,
                "-f",
                "/release/deploy/hostinger/selfhost/compose.yml",
                "-f",
                "/release/deploy/academy/compose.override.yml",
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
            ]
        );
    }

    #[test]
    fn native_mail_follows_the_override_before_both_operations() {
        let project = format!("academy-{}", "a".repeat(32));
        for operation in [STATUS, EXEC] {
            let mut command =
                compose(Path::new("/release"), Path::new("/runtime"), &project, true).unwrap();
            command.args(operation);
            let args = command
                .get_args()
                .map(|arg| arg.to_str().unwrap())
                .collect::<Vec<_>>();
            assert_eq!(
                &args[8..12],
                &[
                    "-f",
                    "/release/deploy/academy/compose.override.yml",
                    "-f",
                    "/release/deploy/academy/compose.native-mail.yml",
                ]
            );
            assert_eq!(&args[12..], operation);
        }
    }

    fn shell(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn require_clean_exit_and_inactive_ingress() {
        let check = |script| stopped(shell(script), Duration::from_secs(2));
        assert!(check("printf 'db\\nweb-worker\\napi\\n'").is_ok());
        for script in [
            "printf 'db\\nweb\\n'",
            "printf 'db\\tapi-ingress'",
            "printf 'secret' >&2; exit 1",
            "printf 'web:'",
            "printf '%070000d' 0",
        ] {
            assert_eq!(
                check(script).unwrap_err().to_string(),
                blocked().to_string()
            );
        }
    }

    #[test]
    fn timeout_applies_to_pipe_and_exit() {
        for script in ["exec /bin/sleep 2", "exec 1>&-; exec /bin/sleep 2"] {
            assert!(stopped(shell(script), Duration::from_millis(40)).is_err());
        }
    }
}
