//! Native Rust CLI dispatcher for `./portal` (`luminovia-ops --portal ...`).
//!
//! Ported from `scripts/runtime-cli.mjs`.

use super::super::local_ops::{
    self, new_uuid_v4, private_directory, private_write, process_is_ours, project_config,
    read_local_reset_receipt, read_state,
};
use super::check::run_local_check;
use super::command::{CommandOptions, run_command};
use super::helpers::{
    assert_local_docker, clean_environment, ensure_dependencies, supabase_bin, write_state,
};
use super::migration::{migration_digest, require_replay_mode};
use super::network::{
    assert_local_portal_port_available, assert_no_running_project, remove_loopback_network,
    verify_loopback_bindings,
};
use super::{RUNTIME_VERSION, RuntimeError, RuntimeErrorKind};
use std::fs::{self, OpenOptions};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Command as StdCommand, ExitCode, Stdio};
use std::time::{Duration, Instant, SystemTime};

fn print_portal_help() {
    println!(
        "Luminovia Portal – complete local runtime\n\n  ./portal start        Start all local services in the background\n  ./portal up           Start; Ctrl+C stops services while preserving data\n  ./portal restart      Restart while preserving data\n  ./portal status       Service status and local URLs\n  ./portal stop         Stop owned services while preserving data\n  ./portal check        Check source, tests and build without Docker\n  ./portal test         Run complete tests in an isolated environment\n  ./portal credentials  Show the verified local test account credentials\n  ./portal reset        Erase the confirmed local project and leave it stopped\n  ./portal reset-demo-admin  Reset the local demo administrator password\n  ./portal github       Try the latest GitHub main in a separate local preview\n  ./portal github test  Fully test the latest GitHub main in isolation\n\nDocker is required for local services and full tests; npm is required for the frontend.\nNo production, real email, or reset on startup."
    );
}

struct RuntimeLockGuard {
    lock_dir: PathBuf,
}

impl Drop for RuntimeLockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.lock_dir);
    }
}

fn is_pid_alive(pid: i32) -> bool {
    if pid <= 1 {
        return false;
    }
    #[cfg(unix)]
    {
        rustix::process::Pid::from_raw(pid)
            .is_some_and(|p| rustix::process::test_kill_process(p).is_ok())
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

async fn with_runtime_lock<F, Fut, T>(checkout: &Path, op: F) -> Result<T, RuntimeError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<T, RuntimeError>>,
{
    let runtime_dir = checkout.join(".local");
    private_directory(&runtime_dir).map_err(|e| RuntimeError::new(RuntimeErrorKind::Io, e))?;
    let lock_dir = runtime_dir.join("runtime.lock");
    let deadline = Instant::now() + Duration::from_secs(480);

    loop {
        match fs::create_dir(&lock_dir) {
            Ok(()) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(&lock_dir, fs::Permissions::from_mode(0o700));
                }
                let _ = private_write(&lock_dir.join("pid"), &std::process::id().to_string());
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                let stale = match fs::read_to_string(lock_dir.join("pid")) {
                    Ok(raw) => match raw.trim().parse::<i32>() {
                        Ok(owner) => !is_pid_alive(owner),
                        Err(_) => true,
                    },
                    Err(_) => fs::metadata(&lock_dir)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| SystemTime::now().duration_since(t).ok())
                        .is_some_and(|d| d > Duration::from_secs(10)),
                };
                if stale {
                    let _ = fs::remove_dir_all(&lock_dir);
                    continue;
                }
                if Instant::now() >= deadline {
                    return Err(RuntimeError::new(
                        RuntimeErrorKind::Process,
                        "Another runtime command is still active. Check .local/runtime.lock.",
                    ));
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            Err(err) => {
                return Err(RuntimeError::new(
                    RuntimeErrorKind::Io,
                    format!("failed to acquire {}: {err}", lock_dir.display()),
                ));
            }
        }
    }

    let _guard = RuntimeLockGuard { lock_dir };
    op().await
}

/// Prints current portal status and local URLs without exposing private credentials.
pub fn print_status(
    checkout: &Path,
    state: Option<&local_ops::RuntimeState>,
) -> Result<(), RuntimeError> {
    let config =
        project_config(checkout).map_err(|e| RuntimeError::new(RuntimeErrorKind::Config, e))?;
    let alive = state.is_some_and(|s| process_is_ours(s, checkout));
    let phase = if alive {
        state.and_then(|s| s.phase.as_deref()).unwrap_or("unknown")
    } else {
        "stopped"
    };
    println!("Luminovia Portal: {phase}");
    if alive && let Some(msg) = state.and_then(|s| s.message.as_deref()) {
        println!("{msg}");
    }
    if !alive && !checkout.join(".env.local").exists() {
        return Ok(());
    }
    println!(
        "Portal: {}\nSupabase API: http://127.0.0.1:{}\nLocal email: http://127.0.0.1:{}\nSign in: admin@example.invalid or lecturer01@example.invalid\nShow password: ./portal credentials\nPrivate log: .local/runtime.log",
        config.site, config.api, config.mail
    );
    Ok(())
}

/// Starts or adopts the owned supervisor and waits until `phase == "ready"`.
pub fn start_portal<'a>(
    checkout: &'a Path,
    exe: &'a Path,
) -> Pin<Box<dyn Future<Output = Result<(), RuntimeError>> + 'a>> {
    Box::pin(async move {
        let docker_host = assert_local_docker(checkout, true).await?;
        let existing = read_state(checkout);
        if !existing
            .as_ref()
            .is_some_and(|s| process_is_ours(s, checkout))
        {
            let config = project_config(checkout)
                .map_err(|e| RuntimeError::new(RuntimeErrorKind::Config, e))?;
            assert_local_portal_port_available(&config.site).await?;
            assert_no_running_project(checkout, Some(&docker_host), &config.id).await?;
        }
        ensure_dependencies(checkout).await?;

        if let Some(ref ex) = existing
            && process_is_ours(ex, checkout)
        {
            if ex.phase.as_deref() == Some("ready") {
                let current_digest = migration_digest(checkout)?;
                if ex.runtime_version != Some(RUNTIME_VERSION)
                    || ex
                        .migrations
                        .as_deref()
                        .is_some_and(|m| m != current_digest)
                {
                    println!(
                        "New runtime configuration or migrations detected; restarting while preserving data …"
                    );
                    stop_portal(checkout, true).await?;
                    return start_portal(checkout, exe).await;
                }
                let config = project_config(checkout)
                    .map_err(|e| RuntimeError::new(RuntimeErrorKind::Config, e))?;
                verify_loopback_bindings(checkout, Some(&docker_host), &config.id, false).await?;
                print_status(checkout, Some(ex))?;
                return Ok(());
            }
            println!("Local startup is already in progress …");
        } else {
            let runtime_dir = checkout.join(".local");
            private_directory(&runtime_dir)
                .map_err(|e| RuntimeError::new(RuntimeErrorKind::Io, e))?;
            let session =
                new_uuid_v4().map_err(|e| RuntimeError::new(RuntimeErrorKind::InvalidInput, e))?;
            let log_path = runtime_dir.join("supervisor.log");

            let mut log_opts = OpenOptions::new();
            log_opts.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                log_opts.mode(0o600);
            }
            let out_file = log_opts.open(&log_path).map_err(|e| {
                RuntimeError::new(
                    RuntimeErrorKind::Io,
                    format!("failed to open {}: {e}", log_path.display()),
                )
            })?;
            let err_file = out_file.try_clone().map_err(|e| {
                RuntimeError::new(
                    RuntimeErrorKind::Io,
                    format!("failed to clone supervisor log handle: {e}"),
                )
            })?;

            let canonical_checkout =
                fs::canonicalize(checkout).unwrap_or_else(|_| checkout.to_path_buf());
            let checkout_str = canonical_checkout.to_string_lossy().into_owned();
            let mut env = clean_environment(&[("DOCKER_HOST", &docker_host)]);
            env.retain(|(k, _)| k != "DOCKER_CONTEXT");

            let mut cmd = StdCommand::new(exe);
            cmd.args([
                "--runtime-supervisor",
                "--checkout",
                &checkout_str,
                &session,
            ])
            .current_dir(checkout)
            .env_clear()
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::from(out_file))
            .stderr(Stdio::from(err_file));

            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                cmd.process_group(0);
            }

            let child = cmd.spawn().map_err(|e| {
                RuntimeError::new(
                    RuntimeErrorKind::Process,
                    format!("failed to spawn runtime supervisor: {e}"),
                )
            })?;
            let pid = i64::from(child.id());
            drop(child);

            write_state(
                checkout,
                &local_ops::RuntimeState {
                    pid: Some(pid),
                    session: Some(session),
                    started_at: Some(luminovia_backend::sysutil::now_utc_iso()),
                    phase: Some("starting".to_owned()),
                    migrations: None,
                    runtime_version: None,
                    network: None,
                    project_id: None,
                    url: None,
                    message: Some("Starting local runtime …".to_owned()),
                },
            )?;
        }

        let mut last = String::new();
        let deadline = Instant::now() + Duration::from_secs(360);
        while Instant::now() < deadline {
            let state = read_state(checkout);
            if let Some(ref s) = state {
                if let Some(ref msg) = s.message
                    && msg != &last
                {
                    println!("{msg}");
                    last = msg.clone();
                }
                if s.phase.as_deref() == Some("ready") && process_is_ours(s, checkout) {
                    print_status(checkout, Some(s))?;
                    return Ok(());
                }
                if matches!(s.phase.as_deref(), Some("failed" | "stopped"))
                    || !process_is_ours(s, checkout)
                {
                    return Err(RuntimeError::new(
                        RuntimeErrorKind::Process,
                        "Local startup failed. See .local/runtime.log (do not share credentials).",
                    ));
                }
            } else {
                return Err(RuntimeError::new(
                    RuntimeErrorKind::Process,
                    "Local startup failed. See .local/runtime.log (do not share credentials).",
                ));
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }

        Err(RuntimeError::new(
            RuntimeErrorKind::Timeout,
            "Local startup timed out. Run ./portal status to check progress.",
        ))
    })
}

/// Stops only the owned service group and requires cleanup acknowledgement matching its session.
pub async fn stop_portal(checkout: &Path, report: bool) -> Result<(), RuntimeError> {
    let docker_host = assert_local_docker(checkout, false).await?;
    let state = read_state(checkout);
    if let Some(ref s) = state
        && process_is_ours(s, checkout)
    {
        #[cfg(unix)]
        if let Some(pid_i64) = s.pid
            && let Ok(pid_i32) = i32::try_from(pid_i64)
            && let Some(pid) = rustix::process::Pid::from_raw(pid_i32)
        {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
        }
        let deadline = Instant::now() + Duration::from_secs(125);
        while read_state(checkout)
            .as_ref()
            .is_some_and(|cur| process_is_ours(cur, checkout))
            && Instant::now() < deadline
        {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        if read_state(checkout)
            .as_ref()
            .is_some_and(|cur| process_is_ours(cur, checkout))
        {
            return Err(RuntimeError::new(
                RuntimeErrorKind::Timeout,
                "Data-preserving shutdown timed out; check .local/runtime.log.",
            ));
        }
        let stopped = read_state(checkout);
        let confirmed = stopped.as_ref().is_some_and(|st| {
            st.pid == s.pid && st.session == s.session && st.phase.as_deref() == Some("stopped")
        });
        if !confirmed {
            return Err(RuntimeError::new(
                RuntimeErrorKind::Process,
                "Data-preserving shutdown was not confirmed; check .local/runtime.log.",
            ));
        }
    } else {
        let config =
            project_config(checkout).map_err(|e| RuntimeError::new(RuntimeErrorKind::Config, e))?;
        assert_no_running_project(checkout, Some(&docker_host), &config.id).await?;
        ensure_dependencies(checkout).await?;
        let mut env = clean_environment(&[("DOCKER_HOST", &docker_host)]);
        env.retain(|(k, _)| k != "DOCKER_CONTEXT");
        let mut opts = CommandOptions::new(checkout, env);
        opts.quiet = true;
        opts.timeout = Duration::from_secs(120);
        let supa = supabase_bin(checkout);
        run_command(&supa, &["stop", "--project-id", &config.id], opts).await?;
        remove_loopback_network(checkout, Some(&docker_host), &config.id).await?;
    }

    if report {
        println!("Local portal stopped. Database, password Auth and Storage data are preserved.");
    }
    Ok(())
}

async fn wait_for_interrupt() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let (Ok(mut intr), Ok(mut term)) = (
            signal(SignalKind::interrupt()),
            signal(SignalKind::terminate()),
        ) {
            tokio::select! {
                _ = intr.recv() => {}
                _ = term.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

async fn run_portal_inner(args: &[String]) -> Result<(), RuntimeError> {
    let action = args.first().map(String::as_str).unwrap_or("start");
    let rest = args.get(1..).unwrap_or(&[]);

    if cfg!(not(target_os = "linux")) && !matches!(action, "help" | "--help" | "-h") {
        return Err(RuntimeError::new(
            RuntimeErrorKind::InvalidInput,
            "The local launcher is currently tested on Linux. See docs/README.md.",
        ));
    }

    if matches!(action, "help" | "--help" | "-h") {
        print_portal_help();
        return Ok(());
    }

    let checkout = std::env::current_dir()
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Io, format!("cwd error: {e}")))?;
    let exe = std::env::current_exe()
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Io, format!("current_exe error: {e}")))?;

    if matches!(action, "start" | "up" | "restart") {
        require_replay_mode()?;
    }

    match action {
        "start" => with_runtime_lock(&checkout, || start_portal(&checkout, &exe)).await,
        "up" => {
            with_runtime_lock(&checkout, || start_portal(&checkout, &exe)).await?;
            println!("Ctrl+C stops local services without data loss.");
            wait_for_interrupt().await;
            with_runtime_lock(&checkout, || stop_portal(&checkout, true)).await
        }
        "stop" => with_runtime_lock(&checkout, || stop_portal(&checkout, true)).await,
        "restart" => {
            with_runtime_lock(&checkout, || async {
                stop_portal(&checkout, true).await?;
                start_portal(&checkout, &exe).await
            })
            .await
        }
        "status" => {
            let state = read_state(&checkout);
            print_status(&checkout, state.as_ref())?;
            let config = project_config(&checkout)
                .map_err(|e| RuntimeError::new(RuntimeErrorKind::Config, e))?;
            match read_local_reset_receipt(&checkout, &config.id).as_deref() {
                Some("running") => println!("Local browser reset: in progress."),
                Some("complete") => println!("Local browser reset: data erased."),
                Some("failed") => println!("Local browser reset: deletion could not be confirmed."),
                _ => {}
            }
            Ok(())
        }
        "credentials" => {
            let out = local_ops::local_credentials_impl()
                .await
                .map_err(|e| RuntimeError::new(RuntimeErrorKind::Process, e))?;
            print!("{out}");
            Ok(())
        }
        "reset" => {
            let confirmed = local_ops::local_reset_target(&checkout)
                .map_err(|e| RuntimeError::new(RuntimeErrorKind::Config, e))?;
            local_ops::confirm_local_reset(rest, &confirmed.id)
                .map_err(|e| RuntimeError::new(RuntimeErrorKind::InvalidInput, e))?;
            with_runtime_lock(&checkout, || async {
                let docker_host = assert_local_docker(&checkout, false).await?;
                local_ops::assert_reset_docker_host(&docker_host, local_ops::current_uid())
                    .map_err(|e| RuntimeError::new(RuntimeErrorKind::Docker, e))?;
                ensure_dependencies(&checkout).await?;
                let owns = || -> Result<bool, String> {
                    let s = read_state(&checkout);
                    if !s.as_ref().is_some_and(|st| process_is_ours(st, &checkout)) {
                        return Ok(false);
                    }
                    if s.as_ref().and_then(|st| st.project_id.as_deref())
                        != Some(confirmed.id.as_str())
                    {
                        return Err("The running supervisor owns another local project.".to_owned());
                    }
                    Ok(true)
                };
                local_ops::reset_local_portal_async(
                    &checkout,
                    &confirmed,
                    &docker_host,
                    owns,
                    || async { stop_portal(&checkout, false).await.map_err(|e| e.message) },
                )
                .await
                .map_err(|e| RuntimeError::new(RuntimeErrorKind::Process, e))?;
                println!(
                    "Local project {} erased. The portal is stopped.",
                    confirmed.id
                );
                Ok(())
            })
            .await
        }
        "reset-demo-admin" => {
            with_runtime_lock(&checkout, || async {
                let _ = assert_local_docker(&checkout, false).await?;
                local_ops::local_admin_recovery_impl()
                    .await
                    .map_err(|e| RuntimeError::new(RuntimeErrorKind::Process, e))
            })
            .await
        }
        "check" => run_local_check(&checkout).await,
        "test" => {
            ensure_dependencies(&checkout).await?;
            let code = super::super::runtime_test::run_runtime_test(rest).await;
            if code == ExitCode::SUCCESS {
                Ok(())
            } else {
                Err(RuntimeError::new(
                    RuntimeErrorKind::Process,
                    "Isolated test runner failed.",
                ))
            }
        }
        "github" => {
            let code = super::super::runtime_github::run_runtime_github(rest).await;
            if code == ExitCode::SUCCESS {
                Ok(())
            } else {
                Err(RuntimeError::new(
                    RuntimeErrorKind::Process,
                    "GitHub preview command failed.",
                ))
            }
        }
        _ => {
            print_portal_help();
            Err(RuntimeError::new(
                RuntimeErrorKind::InvalidInput,
                format!("unknown portal action: {action}"),
            ))
        }
    }
}

/// CLI entrypoint for `--portal`.
pub async fn run_portal(args: &[String]) -> ExitCode {
    match run_portal_inner(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn help_action_succeeds_on_all_platforms() {
        for flag in ["help", "--help", "-h"] {
            assert_eq!(
                run_portal(&[flag.to_owned()]).await,
                ExitCode::SUCCESS,
                "{flag}"
            );
        }
    }
}
