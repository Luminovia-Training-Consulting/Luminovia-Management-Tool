//! Async subprocess runner, cancellation signal, and local Docker endpoint checks for `pr-check`.

use super::CiError;
use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};

const KILL_GRACE: Duration = Duration::from_secs(5);
const MAX_OUTPUT_BYTES: usize = 1_000_000;

/// Cooperative cancellation signal propagated across concurrent SQL shard workers.
#[derive(Clone, Debug, Default)]
pub struct CancelSignal {
    inner: Arc<CancelInner>,
}

#[derive(Debug, Default)]
struct CancelInner {
    aborted: AtomicBool,
    notify: Notify,
}

impl CancelSignal {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.inner.aborted.store(true, Ordering::SeqCst);
        self.inner.notify.notify_waiters();
    }

    pub fn is_aborted(&self) -> bool {
        self.inner.aborted.load(Ordering::SeqCst)
    }

    pub async fn aborted(&self) {
        loop {
            let notified = self.inner.notify.notified();
            if self.is_aborted() {
                return;
            }
            notified.await;
        }
    }
}

/// Strip hosted/cloud/GitHub credentials while retaining approved image profile selector.
pub fn clean_environment() -> BTreeMap<String, String> {
    const STRIP_PREFIXES: &[&str] = &[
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
    std::env::vars()
        .filter(|(k, v)| {
            if k == "SUPABASE_USE_SLIM_IMAGES" && v == "1" {
                return true;
            }
            !STRIP_PREFIXES.iter().any(|p| k.starts_with(p))
                && !matches!(
                    k.as_str(),
                    "DATABASE_URL" | "PGPASSWORD" | "GH_TOKEN" | "GITHUB_TOKEN"
                )
        })
        .collect()
}

/// Subprocess execution specification.
#[derive(Clone, Debug)]
pub struct RunOptions<'a> {
    pub cwd: &'a Path,
    pub env: &'a BTreeMap<String, String>,
    pub quiet: bool,
    pub timeout: Duration,
    pub signal: Option<&'a CancelSignal>,
}

/// Async subprocess runner abstraction for `pr-check`.
pub trait CommandRunner: Send + Sync {
    fn run(
        &self,
        file: &str,
        args: &[String],
        options: RunOptions<'_>,
    ) -> impl Future<Output = Result<String, CiError>> + Send;
}

/// Real OS subprocess runner with process-group termination and bounded UTF-8 capture.
#[derive(Clone, Default)]
pub struct SystemRunner;

impl CommandRunner for SystemRunner {
    async fn run(
        &self,
        file: &str,
        args: &[String],
        options: RunOptions<'_>,
    ) -> Result<String, CiError> {
        if options.signal.is_some_and(CancelSignal::is_aborted) {
            return Err(CiError::Subprocess(
                "Command cancelled before start.".to_owned(),
            ));
        }
        let program = if cfg!(windows) && file == "npm" {
            "npm.cmd"
        } else {
            file
        };
        let mut cmd = Command::new(program);
        cmd.args(args)
            .current_dir(options.cwd)
            .env_clear()
            .envs(options.env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }

        let mut child = cmd.spawn().map_err(|e| {
            CiError::Subprocess(format!(
                "Could not start program {file}. Check installation and execution permissions: {e}"
            ))
        })?;
        let child_pid = child.id();
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();

        let out_task = tokio::spawn(read_bounded_pipe(stdout_pipe));
        let err_task = tokio::spawn(read_bounded_pipe(stderr_pipe));

        enum Outcome {
            Exited(std::io::Result<std::process::ExitStatus>),
            TimedOut,
            Cancelled,
        }

        let outcome = tokio::select! {
            status = child.wait() => Outcome::Exited(status),
            _ = sleep(options.timeout) => Outcome::TimedOut,
            _ = async {
                if let Some(sig) = options.signal {
                    sig.aborted().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => Outcome::Cancelled,
        };

        let status = match outcome {
            Outcome::Exited(res) => res,
            Outcome::TimedOut | Outcome::Cancelled => {
                terminate_child(&mut child, child_pid).await;
                let _ = out_task.await;
                let _ = err_task.await;
                let cause = if matches!(outcome, Outcome::TimedOut) {
                    "timed out"
                } else {
                    "cancelled"
                };
                return Err(CiError::Subprocess(format!(
                    "{file} {} {cause}",
                    args.iter().take(3).cloned().collect::<Vec<_>>().join(" ")
                )));
            }
        };

        let out_bytes = out_task.await.unwrap_or_default();
        let err_bytes = err_task.await.unwrap_or_default();
        let mut combined = String::from_utf8_lossy(&out_bytes).into_owned();
        combined.push_str(&String::from_utf8_lossy(&err_bytes));
        if !options.quiet && !combined.is_empty() {
            print!("{combined}");
        }

        let status = status.map_err(|e| CiError::Subprocess(format!("{file} wait failed: {e}")))?;
        if status.success() {
            Ok(combined)
        } else {
            let tail_start = combined.len().saturating_sub(1500);
            let tail = combined[tail_start..].trim();
            Err(CiError::Subprocess(format!(
                "{file} {} failed ({:?}). {tail}",
                args.iter().take(3).cloned().collect::<Vec<_>>().join(" "),
                status.code()
            )))
        }
    }
}

async fn read_bounded_pipe<R: tokio::io::AsyncRead + Unpin>(pipe: Option<R>) -> Vec<u8> {
    let Some(mut reader) = pipe else {
        return Vec::new();
    };
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > MAX_OUTPUT_BYTES {
                    let excess = buf.len() - MAX_OUTPUT_BYTES;
                    buf.drain(..excess);
                }
            }
        }
    }
    buf
}

async fn terminate_child(child: &mut tokio::process::Child, pid: Option<u32>) {
    #[cfg(unix)]
    {
        if let Some(raw_pid) = pid
            && let Some(pgid) = rustix::process::Pid::from_raw(raw_pid as i32)
        {
            let _ = rustix::process::kill_process_group(pgid, rustix::process::Signal::TERM);
            if timeout(KILL_GRACE, child.wait()).await.is_ok() {
                return;
            }
            let _ = rustix::process::kill_process_group(pgid, rustix::process::Signal::KILL);
            let _ = timeout(Duration::from_secs(2), child.wait()).await;
            return;
        }
    }
    let _ = pid;
    let _ = child.start_kill();
    let _ = timeout(KILL_GRACE, child.wait()).await;
}

/// Verify that the selected Docker endpoint is strictly local and responsive.
pub async fn assert_local_docker<R: CommandRunner>(
    runner: &R,
    cwd: &Path,
) -> Result<String, CiError> {
    let docker_context = std::env::var("DOCKER_CONTEXT")
        .ok()
        .filter(|s| !s.is_empty());
    let docker_host = std::env::var("DOCKER_HOST").ok().filter(|s| !s.is_empty());
    let env = clean_environment();
    let host = if docker_context.is_none()
        && let Some(h) = docker_host
    {
        h
    } else {
        let mut args = vec!["context".to_owned(), "inspect".to_owned()];
        if let Some(ctx) = docker_context {
            args.push(ctx);
        }
        args.extend([
            "--format".to_owned(),
            "{{.Endpoints.docker.Host}}".to_owned(),
        ]);
        runner
            .run(
                "docker",
                &args,
                RunOptions {
                    cwd,
                    env: &env,
                    quiet: true,
                    timeout: Duration::from_secs(10),
                    signal: None,
                },
            )
            .await?
            .trim()
            .to_owned()
    };

    if !host.starts_with("unix://") && !host.starts_with("npipe://") {
        let url = reqwest::Url::parse(&host).map_err(|_| {
            CiError::Docker("Docker context is not a supported local endpoint.".to_owned())
        })?;
        let proto_ok = matches!(url.scheme(), "tcp" | "http" | "https");
        let host_ok = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        if !proto_ok || !host_ok {
            return Err(CiError::Docker(
                "This local launcher refuses a remote Docker context. Select a local Docker Engine first."
                    .to_owned(),
            ));
        }
    }

    let mut probe_env = env;
    probe_env.remove("DOCKER_CONTEXT");
    probe_env.insert("DOCKER_HOST".to_owned(), host.clone());
    let info_args = vec![
        "info".to_owned(),
        "--format".to_owned(),
        "{{.ServerVersion}}".to_owned(),
    ];
    match runner
        .run(
            "docker",
            &info_args,
            RunOptions {
                cwd,
                env: &probe_env,
                quiet: true,
                timeout: Duration::from_secs(10),
                signal: None,
            },
        )
        .await
    {
        Ok(_) => Ok(host),
        Err(err) if err.to_string().contains("timed out") => {
            runner
                .run(
                    "docker",
                    &info_args,
                    RunOptions {
                        cwd,
                        env: &probe_env,
                        quiet: true,
                        timeout: Duration::from_secs(25),
                        signal: None,
                    },
                )
                .await?;
            Ok(host)
        }
        Err(err) => Err(err),
    }
}
