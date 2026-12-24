//! Async child-process execution, process-group timeout/cancellation, and UTF-8 stream decoding.
//!
//! Ported from `scripts/runtime-lib.mjs` (`command`), `scripts/runtime-command.test.mjs`.

use super::redact::redact;
use super::{RuntimeError, RuntimeErrorKind};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::{mpsc, watch};

const MAX_OUTPUT_BYTES: usize = 1_000_000;

/// Cloneable cancellation controller that aborts child commands and startup stages cleanly.
#[derive(Clone, Debug)]
pub struct CancelController {
    tx: Arc<watch::Sender<bool>>,
    _rx: watch::Receiver<bool>,
}

/// Read-only handle observing [`CancelController`] aborts.
#[derive(Clone, Debug)]
pub struct CancelSignal {
    rx: watch::Receiver<bool>,
}

impl Default for CancelController {
    fn default() -> Self {
        Self::new()
    }
}

impl CancelController {
    /// Creates an untriggered cancellation controller.
    pub fn new() -> Self {
        let (tx, _rx) = watch::channel(false);
        Self {
            tx: Arc::new(tx),
            _rx,
        }
    }

    /// Returns a signal handle subscribed to this controller.
    pub fn signal(&self) -> CancelSignal {
        CancelSignal {
            rx: self.tx.subscribe(),
        }
    }

    /// Aborts all observers. Idempotent.
    pub fn cancel(&self) {
        let _ = self.tx.send_replace(true);
    }
}

impl CancelSignal {
    /// Returns `true` if cancellation has already been requested.
    pub fn is_cancelled(&self) -> bool {
        *self.rx.borrow()
    }

    /// Resolves once cancellation has been requested (immediately if already cancelled).
    pub async fn cancelled(&self) {
        if *self.rx.borrow() {
            return;
        }
        let mut rx = self.rx.clone();
        while !*rx.borrow_and_update() {
            if rx.changed().await.is_err() {
                break;
            }
        }
    }
}

/// Sink for redacted live subprocess logs (for example `.local/runtime.log`).
pub type LogSink = mpsc::UnboundedSender<String>;

/// Options controlling [`run_command`].
#[derive(Clone, Debug)]
pub struct CommandOptions {
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub quiet: bool,
    pub input: Option<Vec<u8>>,
    pub log: Option<LogSink>,
    pub timeout: Duration,
    pub kill_grace: Duration,
    pub cancel: Option<CancelSignal>,
}

impl CommandOptions {
    /// Constructs default options rooted at `cwd` with the given clean environment.
    pub fn new(cwd: impl Into<PathBuf>, env: Vec<(String, String)>) -> Self {
        Self {
            cwd: cwd.into(),
            env,
            quiet: false,
            input: None,
            log: None,
            timeout: Duration::from_secs(300),
            kill_grace: Duration::from_secs(5),
            cancel: None,
        }
    }
}

/// Incremental UTF-8 decoder retaining incomplete multi-byte sequences across read boundaries.
#[derive(Default)]
pub struct Utf8StreamDecoder {
    pending: Vec<u8>,
}

impl Utf8StreamDecoder {
    /// Decodes a chunk, buffering any incomplete trailing UTF-8 sequence.
    pub fn push(&mut self, chunk: &[u8]) -> String {
        if chunk.is_empty() {
            return String::new();
        }
        self.pending.extend_from_slice(chunk);
        let mut out = String::new();
        loop {
            match std::str::from_utf8(&self.pending) {
                Ok(valid) => {
                    out.push_str(valid);
                    self.pending.clear();
                    break;
                }
                Err(err) => {
                    let valid_up_to = err.valid_up_to();
                    if valid_up_to > 0 {
                        let prefix = String::from_utf8_lossy(&self.pending[..valid_up_to]);
                        out.push_str(&prefix);
                        self.pending.drain(..valid_up_to);
                    }
                    match err.error_len() {
                        Some(invalid_len) => {
                            out.push('\u{FFFD}');
                            self.pending.drain(..invalid_len);
                        }
                        None => break,
                    }
                }
            }
        }
        out
    }

    /// Flushes any trailing incomplete UTF-8 bytes as replacement characters on EOF.
    pub fn finish(self) -> String {
        if self.pending.is_empty() {
            String::new()
        } else {
            String::from_utf8_lossy(&self.pending).into_owned()
        }
    }
}

async fn pump_utf8_stream<R: AsyncRead + Unpin>(mut reader: R, tx: mpsc::UnboundedSender<String>) {
    let mut decoder = Utf8StreamDecoder::default();
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let text = decoder.push(&buf[..n]);
                if !text.is_empty() && tx.send(text).is_err() {
                    break;
                }
            }
        }
    }
    let tail = decoder.finish();
    if !tail.is_empty() {
        let _ = tx.send(tail);
    }
}

fn append_bounded_tail(buf: &mut String, chunk: &str, max_bytes: usize) {
    buf.push_str(chunk);
    if buf.len() > max_bytes {
        let mut cut = buf.len() - max_bytes;
        while cut < buf.len() && !buf.is_char_boundary(cut) {
            cut += 1;
        }
        buf.drain(..cut);
    }
}

#[cfg(unix)]
pub(crate) fn signal_process_group(pid: u32, sig: rustix::process::Signal) {
    if let Ok(raw) = i32::try_from(pid)
        && let Some(p) = rustix::process::Pid::from_raw(raw)
    {
        let _ = rustix::process::kill_process_group(p, sig);
    }
}

#[cfg(unix)]
fn kill_child_group(child: &mut tokio::process::Child, pid: Option<u32>, force: bool) {
    if let Some(p) = pid {
        let sig = if force {
            rustix::process::Signal::KILL
        } else {
            rustix::process::Signal::TERM
        };
        signal_process_group(p, sig);
    } else if force {
        let _ = child.start_kill();
    }
}

#[cfg(not(unix))]
fn kill_child_group(child: &mut tokio::process::Child, pid: Option<u32>, force: bool) {
    let _ = (pid, force);
    let _ = child.start_kill();
}

fn format_exit_reason(status: ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return match sig {
                libc::SIGKILL => "SIGKILL".to_owned(),
                libc::SIGTERM => "SIGTERM".to_owned(),
                libc::SIGINT => "SIGINT".to_owned(),
                other => format!("signal {other}"),
            };
        }
    }
    status
        .code()
        .map_or_else(|| "unknown".to_owned(), |c| c.to_string())
}

/// Runs a bounded child process in its own process group, redacting captured output
/// and ensuring cancellation/timeouts escalate `SIGTERM -> SIGKILL` before returning.
pub async fn run_command(
    file: &Path,
    args: &[&str],
    opts: CommandOptions,
) -> Result<String, RuntimeError> {
    if opts.cancel.as_ref().is_some_and(CancelSignal::is_cancelled) {
        return Err(RuntimeError::cancelled("Command cancelled before start."));
    }

    let mut cmd = Command::new(file);
    cmd.args(args)
        .current_dir(&opts.cwd)
        .env_clear()
        .envs(opts.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdin(if opts.input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(unix)]
    cmd.process_group(0);

    let mut child = cmd.spawn().map_err(|_| {
        RuntimeError::new(
            RuntimeErrorKind::Process,
            format!(
                "Could not start program {}. Check installation and execution permissions.",
                file.display()
            ),
        )
    })?;

    let pid = child.id();
    let (chunk_tx, mut chunk_rx) = mpsc::unbounded_channel::<String>();
    let stdout_task = child
        .stdout
        .take()
        .map(|out| tokio::spawn(pump_utf8_stream(out, chunk_tx.clone())));
    let stderr_task = child
        .stderr
        .take()
        .map(|err| tokio::spawn(pump_utf8_stream(err, chunk_tx.clone())));
    drop(chunk_tx);

    let collector = tokio::spawn(async move {
        let mut output = String::new();
        while let Some(chunk) = chunk_rx.recv().await {
            append_bounded_tail(&mut output, &chunk, MAX_OUTPUT_BYTES);
        }
        output
    });

    let (input_err_tx, mut input_err_rx) = mpsc::channel::<()>(1);
    if let (Some(bytes), Some(mut stdin)) = (opts.input, child.stdin.take()) {
        tokio::spawn(async move {
            if stdin.write_all(&bytes).await.is_err() || stdin.shutdown().await.is_err() {
                let _ = input_err_tx.try_send(());
            }
        });
    }

    let sleep = tokio::time::sleep(opts.timeout);
    tokio::pin!(sleep);
    let mut termination: Option<&'static str> = None;

    let cancel_fut = async {
        match opts.cancel.as_ref() {
            Some(sig) => sig.cancelled().await,
            None => std::future::pending::<()>().await,
        }
    };
    tokio::pin!(cancel_fut);

    let status = tokio::select! {
        res = child.wait() => res,
        _ = &mut sleep => {
            termination = Some("timed out");
            kill_child_group(&mut child, pid, false);
            tokio::select! {
                res = child.wait() => res,
                _ = tokio::time::sleep(opts.kill_grace) => {
                    kill_child_group(&mut child, pid, true);
                    child.wait().await
                }
            }
        }
        _ = &mut cancel_fut => {
            termination = Some("cancelled");
            kill_child_group(&mut child, pid, false);
            tokio::select! {
                res = child.wait() => res,
                _ = tokio::time::sleep(opts.kill_grace) => {
                    kill_child_group(&mut child, pid, true);
                    child.wait().await
                }
            }
        }
        Some(()) = input_err_rx.recv() => {
            termination = Some("input failed");
            kill_child_group(&mut child, pid, false);
            tokio::select! {
                res = child.wait() => res,
                _ = tokio::time::sleep(opts.kill_grace) => {
                    kill_child_group(&mut child, pid, true);
                    child.wait().await
                }
            }
        }
    };

    if let Some(t) = stdout_task {
        let _ = t.await;
    }
    if let Some(t) = stderr_task {
        let _ = t.await;
    }
    let raw_output = collector.await.unwrap_or_default();
    let safe = redact(&opts.cwd, &raw_output);
    if let Some(ref sink) = opts.log
        && !safe.is_empty()
    {
        let _ = sink.send(safe.clone());
    }
    if !opts.quiet && !safe.is_empty() {
        print!("{safe}");
    }

    let status = status.map_err(|e| {
        RuntimeError::new(
            RuntimeErrorKind::Process,
            format!("Failed waiting for {}: {e}", file.display()),
        )
    })?;

    if status.success() && termination.is_none() {
        return Ok(safe);
    }

    let kind = match termination {
        Some("timed out") => RuntimeErrorKind::Timeout,
        Some("cancelled") => RuntimeErrorKind::Cancelled,
        _ => RuntimeErrorKind::Process,
    };
    let reason = termination.unwrap_or("failed");
    let detail = if opts.log.is_some() {
        "Siehe .local/runtime.log.".to_owned()
    } else {
        let trimmed = safe.trim();
        let start = trimmed.len().saturating_sub(1500);
        let mut s = start;
        while s < trimmed.len() && !trimmed.is_char_boundary(s) {
            s += 1;
        }
        trimmed[s..].to_owned()
    };
    let head_args = args.iter().take(3).copied().collect::<Vec<_>>().join(" ");
    Err(RuntimeError::new(
        kind,
        format!(
            "{} {} {reason} ({}). {detail}",
            file.display(),
            head_args,
            format_exit_reason(status)
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::fs;

    #[test]
    fn utf8_stream_decoder_preserves_split_multibyte_chars() {
        let value = r#"{"label":"Grüße aus Köln 🌱"}"#;
        let bytes = value.as_bytes();
        let split = bytes.windows(2).position(|w| w == [0xc3, 0xbc]).unwrap() + 1;
        let mut dec = Utf8StreamDecoder::default();
        let mut out = dec.push(&bytes[..split]);
        out.push_str(&dec.push(&bytes[split..]));
        out.push_str(&dec.finish());
        assert_eq!(out, value);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn cancelled_before_start_does_not_execute_and_missing_binary_errors() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("must-not-exist");
        let ctrl = CancelController::new();
        ctrl.cancel();
        let mut opts = CommandOptions::new(dir.path(), Vec::new());
        opts.quiet = true;
        opts.cancel = Some(ctrl.signal());

        let err = run_command(Path::new("echo"), &["unexpected"], opts)
            .await
            .unwrap_err();
        assert_eq!(err.kind, RuntimeErrorKind::Cancelled);
        assert!(err.message.contains("cancelled"));
        assert!(!marker.exists());

        let mut missing_opts = CommandOptions::new(dir.path(), Vec::new());
        missing_opts.quiet = true;
        let err = run_command(&dir.path().join("missing-executable"), &[], missing_opts)
            .await
            .unwrap_err();
        assert!(err.message.contains("Could not start program"));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "current_thread")]
    async fn timeout_and_cancellation_terminate_process_group_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("ignore-term.sh");
        fs::write(&script, "#!/bin/sh\ntrap '' TERM\nsleep 2\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut opts = CommandOptions::new(dir.path(), Vec::new());
        opts.quiet = true;
        opts.timeout = Duration::from_millis(250);
        opts.kill_grace = Duration::from_millis(60);
        let started = std::time::Instant::now();
        let err = run_command(&script, &[], opts).await.unwrap_err();
        assert!(err.message.contains("timed out"), "{}", err.message);
        assert!(err.message.contains("SIGKILL"), "{}", err.message);
        assert!(started.elapsed() < Duration::from_millis(1500));

        // Child exiting 0 on SIGTERM after timeout still fails.
        let trap_exit = dir.path().join("exit-zero-on-term.sh");
        fs::write(&trap_exit, "#!/bin/sh\ntrap 'exit 0' TERM\nsleep 2\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&trap_exit, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut opts2 = CommandOptions::new(dir.path(), Vec::new());
        opts2.quiet = true;
        opts2.timeout = Duration::from_millis(250);
        opts2.kill_grace = Duration::from_millis(60);
        let err2 = run_command(&trap_exit, &[], opts2).await.unwrap_err();
        assert!(err2.message.contains("timed out"), "{}", err2.message);
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "current_thread")]
    async fn cancelling_running_child_waits_for_actual_termination_and_handles_split_utf8() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let split_script = dir.path().join("split-utf8.sh");
        fs::write(
            &split_script,
            "#!/bin/sh\nprintf '\\303'\nsleep 0.03\nprintf '\\274'\nprintf '\\303\\274' >&2\n",
        )
        .unwrap();
        fs::set_permissions(&split_script, fs::Permissions::from_mode(0o755)).unwrap();
        let mut utf8_opts = CommandOptions::new(dir.path(), Vec::new());
        utf8_opts.quiet = true;
        let output = run_command(&split_script, &[], utf8_opts).await.unwrap();
        assert_eq!(output, "üü");

        let marker = dir.path().join("ready.pid");
        let trap_cancel = dir.path().join("trap-cancel.sh");
        fs::write(
            &trap_cancel,
            format!(
                "#!/bin/sh\ntrap '' TERM\necho $$ > \"{}\"\nsleep 3\n",
                marker.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&trap_cancel, fs::Permissions::from_mode(0o755)).unwrap();

        let ctrl = CancelController::new();
        let mut opts = CommandOptions::new(dir.path(), Vec::new());
        opts.quiet = true;
        opts.timeout = Duration::from_secs(5);
        opts.kill_grace = Duration::from_millis(60);
        opts.cancel = Some(ctrl.signal());

        let trap_cancel_spawn = trap_cancel.clone();
        let handle = tokio::spawn(async move { run_command(&trap_cancel_spawn, &[], opts).await });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !marker.exists() && std::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(marker.exists(), "fixture script must record pid");
        let pid: i32 = fs::read_to_string(&marker).unwrap().trim().parse().unwrap();
        ctrl.cancel();
        let err = handle.await.unwrap().unwrap_err();
        assert_eq!(err.kind, RuntimeErrorKind::Cancelled);
        assert!(err.message.contains("cancelled"), "{}", err.message);
        let raw_pid = rustix::process::Pid::from_raw(pid).unwrap();
        assert!(rustix::process::test_kill_process(raw_pid).is_err());
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "current_thread")]
    async fn opts_input_completion_does_not_fail_child() {
        let dir = tempfile::tempdir().unwrap();
        let mut opts = CommandOptions::new(dir.path(), Vec::new());
        opts.quiet = true;
        opts.input = Some(b"hello-stdin\n".to_vec());
        let output = run_command(Path::new("/bin/cat"), &[], opts).await.unwrap();
        assert_eq!(output, "hello-stdin\n");
    }
}
