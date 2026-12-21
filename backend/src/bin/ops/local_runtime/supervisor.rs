//! Native Rust runtime supervisor owning the local service group and lifecycle.
//!
//! Ported from `scripts/runtime-supervisor.mjs`.

use super::super::local_ops::{self, ProjectConfig, RuntimeState};
#[cfg(unix)]
use super::command::signal_process_group;
use super::command::{
    CancelController, CancelSignal, CommandOptions, LogSink, Utf8StreamDecoder, run_command,
};
use super::helpers::{clean_environment, supabase_bin, write_state};
use super::network::remove_loopback_network;
use super::redact::redact;
use super::supervisor_startup::run_startup;
use super::{RUNTIME_VERSION, RuntimeError, RuntimeErrorKind};
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::mpsc;

pub(super) struct BackgroundChild {
    pid: Option<u32>,
    task: tokio::task::JoinHandle<()>,
}

#[derive(Default)]
pub(super) struct SupervisorTrack {
    phase: Mutex<String>,
    pub(super) migrations: Mutex<Option<String>>,
    pub(super) network: Mutex<Option<String>>,
    pub(super) stack_touched: AtomicBool,
    stopping: AtomicBool,
    children: Mutex<Vec<BackgroundChild>>,
}

pub(super) struct SupervisorContext {
    pub(super) checkout: PathBuf,
    pub(super) runtime_dir: PathBuf,
    pub(super) config: ProjectConfig,
    pub(super) session: String,
    pub(super) started_at: String,
    pub(super) exe: PathBuf,
    log: LogSink,
    pub(super) track: SupervisorTrack,
    pub(super) cancel_ctrl: CancelController,
    child_exit_tx: mpsc::UnboundedSender<(String, Option<i32>)>,
}

impl SupervisorContext {
    pub(super) fn write_phase_state(&self, message: &str, extra_phase: Option<&str>) {
        if let Some(p) = extra_phase
            && let Ok(mut guard) = self.track.phase.lock()
        {
            *guard = p.to_owned();
        }
        let phase = self
            .track
            .phase
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "starting".to_owned());
        let migrations = self.track.migrations.lock().ok().and_then(|g| g.clone());
        let network = self.track.network.lock().ok().and_then(|g| g.clone());

        let state = RuntimeState {
            pid: Some(i64::from(std::process::id())),
            session: Some(self.session.clone()),
            started_at: Some(self.started_at.clone()),
            phase: Some(phase),
            migrations,
            runtime_version: Some(RUNTIME_VERSION),
            network,
            project_id: Some(self.config.id.clone()),
            url: Some(self.config.site.clone()),
            message: Some(message.to_owned()),
        };
        let _ = write_state(&self.checkout, &state);
    }

    fn log_line(&self, text: &str) {
        let safe = redact(&self.checkout, text);
        let _ = self.log.send(safe);
    }

    pub(super) fn stage(&self, message: &str, cancel: &CancelSignal) -> Result<(), RuntimeError> {
        if cancel.is_cancelled() {
            return Err(RuntimeError::cancelled("Startup cancelled."));
        }
        self.log_line(&format!("{message}\n"));
        self.write_phase_state(message, None);
        Ok(())
    }

    pub(super) fn cmd_opts(&self, cwd: &Path, timeout: Duration) -> CommandOptions {
        let mut opts = CommandOptions::new(cwd, clean_environment(&[]));
        opts.quiet = true;
        opts.log = Some(self.log.clone());
        opts.timeout = timeout;
        opts
    }

    pub(super) async fn run_cmd(
        &self,
        file: &Path,
        args: &[&str],
        mut opts: CommandOptions,
    ) -> Result<String, RuntimeError> {
        opts.quiet = true;
        opts.log = Some(self.log.clone());
        run_command(file, args, opts).await
    }

    pub(super) fn spawn_background(
        self: &Arc<Self>,
        label: &str,
        file: &Path,
        args: &[&str],
        env: Vec<(String, String)>,
    ) -> Result<(), RuntimeError> {
        self.spawn_background_in(label, &self.checkout, file, args, env)
    }

    pub(super) fn spawn_background_in(
        self: &Arc<Self>,
        label: &str,
        cwd: &Path,
        file: &Path,
        args: &[&str],
        env: Vec<(String, String)>,
    ) -> Result<(), RuntimeError> {
        let mut cmd = Command::new(file);
        cmd.args(args)
            .current_dir(cwd)
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(unix)]
        cmd.process_group(0);

        let mut child = cmd.spawn().map_err(|e| {
            let msg = format!("Could not start {label}: {e}");
            self.log_line(&format!("{msg}\n"));
            RuntimeError::new(RuntimeErrorKind::Process, msg)
        })?;
        let pid = child.id();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let ctx = Arc::clone(self);
        let svc_name = args.first().copied().unwrap_or(label).to_owned();

        let task = tokio::spawn(async move {
            async fn pump<R: AsyncRead + Unpin>(mut r: R, checkout: PathBuf, log: LogSink) {
                let mut dec = Utf8StreamDecoder::default();
                let mut buf = [0u8; 8192];
                loop {
                    match r.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let s = dec.push(&buf[..n]);
                            if !s.is_empty() {
                                let _ = log.send(redact(&checkout, &s));
                            }
                        }
                    }
                }
                let tail = dec.finish();
                if !tail.is_empty() {
                    let _ = log.send(redact(&checkout, &tail));
                }
            }

            let out_fut = async {
                if let Some(s) = stdout {
                    pump(s, ctx.checkout.clone(), ctx.log.clone()).await;
                }
            };
            let err_fut = async {
                if let Some(s) = stderr {
                    pump(s, ctx.checkout.clone(), ctx.log.clone()).await;
                }
            };
            let (status_res, _, _) = tokio::join!(child.wait(), out_fut, err_fut);
            let code = status_res.ok().and_then(|s| s.code());
            if !ctx.track.stopping.load(Ordering::SeqCst) {
                ctx.log_line(&format!(
                    "Service {svc_name} exited unexpectedly ({:?}).\n",
                    code
                ));
                let _ = ctx.child_exit_tx.send((svc_name, code));
            }
        });

        if let Ok(mut children) = self.track.children.lock() {
            children.push(BackgroundChild { pid, task });
        }
        Ok(())
    }
}

async fn shutdown_supervisor(
    ctx: &Arc<SupervisorContext>,
    mut exit_code: u8,
    failure_message: Option<String>,
    startup_handle: Option<tokio::task::JoinHandle<Result<(), RuntimeError>>>,
) -> u8 {
    if ctx.track.stopping.swap(true, Ordering::SeqCst) {
        return exit_code;
    }
    ctx.cancel_ctrl.cancel();
    ctx.write_phase_state(
        "Stopping local services while preserving data.",
        Some("stopping"),
    );

    let children = ctx
        .track
        .children
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default();
    let mut handles = Vec::with_capacity(children.len());
    for child in children {
        #[cfg(unix)]
        if let Some(pid) = child.pid {
            signal_process_group(pid, rustix::process::Signal::TERM);
        }
        #[cfg(not(unix))]
        let _ = child.pid;
        handles.push((child.pid, child.task));
    }

    // Startup commands must finish/exit before Docker cleanup runs.
    if let Some(handle) = startup_handle {
        let _ = handle.await;
    }

    for (pid, mut task) in handles {
        let finished = tokio::select! {
            _ = &mut task => true,
            _ = tokio::time::sleep(Duration::from_secs(5)) => false,
        };
        if !finished {
            #[cfg(unix)]
            if let Some(p) = pid {
                signal_process_group(p, rustix::process::Signal::KILL);
            }
            #[cfg(not(unix))]
            let _ = pid;
            let _ = task.await;
        }
    }

    if ctx.track.stack_touched.load(Ordering::SeqCst) {
        let supa = supabase_bin(&ctx.checkout);
        let opts = ctx.cmd_opts(&ctx.checkout, Duration::from_secs(120));
        if let Err(err) = ctx
            .run_cmd(&supa, &["stop", "--project-id", &ctx.config.id], opts)
            .await
        {
            ctx.log_line(&format!("{err}\n"));
            exit_code = 1;
        }
    }

    let net_opt = ctx.track.network.lock().ok().and_then(|g| g.clone());
    if net_opt.is_some()
        && let Err(err) = remove_loopback_network(&ctx.checkout, None, &ctx.config.id).await
    {
        ctx.log_line(&format!("{err}\n"));
        exit_code = 1;
    }

    let terminal_phase = if exit_code != 0 { "failed" } else { "stopped" };
    let msg = if exit_code != 0 {
        failure_message.unwrap_or_else(|| {
            "Startup or shutdown failed; check the private runtime log.".to_owned()
        })
    } else {
        "Stopped. Database, Auth and Storage are preserved.".to_owned()
    };
    ctx.write_phase_state(&msg, Some(terminal_phase));
    exit_code
}

async fn termination_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let term = signal(SignalKind::terminate());
        let intr = signal(SignalKind::interrupt());
        match (term, intr) {
            (Ok(mut t), Ok(mut i)) => {
                tokio::select! {
                    _ = t.recv() => {}
                    _ = i.recv() => {}
                }
            }
            _ => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// CLI entrypoint for `--runtime-supervisor [--checkout <PATH>] <SESSION>`.
pub async fn run_runtime_supervisor(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --runtime-supervisor [--checkout <PATH>] <SESSION>");
        return ExitCode::SUCCESS;
    }

    let mut checkout_opt: Option<PathBuf> = None;
    let mut session_opt: Option<String> = None;
    let mut idx = 0;
    while idx < args.len() {
        match args[idx].as_str() {
            "--checkout" => {
                idx += 1;
                let Some(val) = args.get(idx) else {
                    eprintln!("--checkout requires a path");
                    return ExitCode::FAILURE;
                };
                checkout_opt = Some(PathBuf::from(val));
            }
            other if !other.starts_with('-') && session_opt.is_none() => {
                session_opt = Some(other.to_owned());
            }
            other => {
                eprintln!("unknown --runtime-supervisor argument: {other}");
                return ExitCode::FAILURE;
            }
        }
        idx += 1;
    }

    let Some(session) = session_opt else {
        eprintln!("Invalid supervisor session.");
        return ExitCode::FAILURE;
    };
    if !local_ops::is_valid_uuid_lower_hex_or_hyphen(&session) {
        eprintln!("Invalid supervisor session.");
        return ExitCode::FAILURE;
    }

    let checkout = match checkout_opt {
        Some(p) => p,
        None => match std::env::current_dir() {
            Ok(d) => d,
            Err(e) => {
                eprintln!("cwd error: {e}");
                return ExitCode::FAILURE;
            }
        },
    };
    let runtime_dir = checkout.join(".local");
    if let Err(e) = local_ops::private_directory(&runtime_dir) {
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }
    let config = match local_ops::project_config(&checkout) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let log_path = runtime_dir.join("runtime.log");
    if let Err(e) = local_ops::private_write(&log_path, "") {
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }

    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("failed to locate current executable: {e}");
            return ExitCode::FAILURE;
        }
    };

    let (log_tx, mut log_rx) = mpsc::unbounded_channel::<String>();
    let log_path_writer = log_path.clone();
    let log_writer = tokio::spawn(async move {
        let mut opts = tokio::fs::OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(unix)]
        opts.mode(0o600);
        if let Ok(mut file) = opts.open(&log_path_writer).await {
            while let Some(chunk) = log_rx.recv().await {
                let _ = file.write_all(chunk.as_bytes()).await;
            }
            let _ = file.flush().await;
        }
    });

    let (child_exit_tx, mut child_exit_rx) = mpsc::unbounded_channel::<(String, Option<i32>)>();
    let ctx = Arc::new(SupervisorContext {
        checkout,
        runtime_dir,
        config,
        session,
        started_at: luminovia_backend::sysutil::now_utc_iso(),
        exe,
        log: log_tx,
        track: SupervisorTrack::default(),
        cancel_ctrl: CancelController::new(),
        child_exit_tx,
    });

    let mut startup_handle = tokio::spawn(run_startup(Arc::clone(&ctx)));
    let sig_fut = termination_signal();
    tokio::pin!(sig_fut);

    let exit_code = tokio::select! {
        res = &mut startup_handle => {
            match res {
                Ok(Ok(())) => {
                    tokio::select! {
                        _ = &mut sig_fut => shutdown_supervisor(&ctx, 0, None, None).await,
                        Some(_) = child_exit_rx.recv() => shutdown_supervisor(&ctx, 1, None, None).await,
                    }
                }
                Ok(Err(err)) => {
                    ctx.log_line(&format!("ERROR: {err}\n"));
                    let actionable = err.is_actionable_startup_error().then_some(err.message);
                    shutdown_supervisor(&ctx, 1, actionable, None).await
                }
                Err(join_err) => {
                    ctx.log_line(&format!("ERROR: startup task failed: {join_err}\n"));
                    shutdown_supervisor(&ctx, 1, None, None).await
                }
            }
        }
        _ = &mut sig_fut => {
            shutdown_supervisor(&ctx, 0, None, Some(startup_handle)).await
        }
        Some(_) = child_exit_rx.recv() => {
            shutdown_supervisor(&ctx, 1, None, Some(startup_handle)).await
        }
    };

    drop(ctx);
    let _ = log_writer.await;
    ExitCode::from(exit_code)
}
