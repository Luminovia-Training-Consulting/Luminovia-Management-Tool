//! Shared bounded async subprocess runner, secret redactor, and filtered tree copy.
//!
//! Ported from `scripts/runtime-lib.mjs` (`redact`, `command`, `copy`).

use super::local_ops::read_env_file;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::watch;

const MAX_OUTPUT_BYTES: usize = 1_000_000;
const KILL_GRACE: Duration = Duration::from_secs(5);

/// Redacts local credentials, JWTs, Supabase keys, and Postgres DSNs from output.
pub fn redact(value: &str, root: &Path) -> String {
    let mut text = value.to_owned();
    let env_secrets = read_env_file(&root.join(".env.test.local"));
    for (key, secret) in &env_secrets {
        if (key.contains("KEY")
            || key.contains("SECRET")
            || key.contains("PASSWORD")
            || key.contains("TOKEN"))
            && secret.len() >= 8
        {
            text = text.replace(secret, "[redacted local credential]");
        }
    }
    text = redact_prefix_tokens(&text, "sb_secret_", "[redacted key]");
    text = redact_prefix_tokens(&text, "sb_publishable_", "[redacted key]");
    text = redact_prefix_tokens(&text, "eyJ", "[redacted JWT]");
    text = redact_pg_urls(&text);
    redact_env_lines(&text)
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
}

fn redact_prefix_tokens(input: &str, prefix: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = rest.find(prefix) {
        out.push_str(&rest[..idx]);
        let after = &rest[idx..];
        let is_jwt = prefix == "eyJ";
        let end = after
            .bytes()
            .position(|b| !is_token_byte(b))
            .unwrap_or(after.len());
        let candidate = &after[..end];
        let matched = if is_jwt {
            candidate.split('.').count() == 3 && candidate.len() > 10
        } else {
            candidate.len() > prefix.len()
        };
        if matched {
            out.push_str(replacement);
        } else {
            out.push_str(candidate);
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn redact_pg_urls(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    loop {
        let next = rest
            .find("postgresql://")
            .into_iter()
            .chain(rest.find("postgres://"))
            .min();
        let Some(idx) = next else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..idx]);
        let after = &rest[idx..];
        let end = after
            .bytes()
            .position(|b| b.is_ascii_whitespace() || matches!(b, b'"' | b'\''))
            .unwrap_or(after.len());
        out.push_str("postgresql://[redacted]");
        rest = &after[end..];
    }
    out
}

fn redact_env_lines(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for (idx, line) in input.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if let Some((key, _)) = line.split_once('=')
            && !key.is_empty()
            && key
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            && (key.contains("KEY")
                || key.contains("SECRET")
                || key.contains("PASSWORD")
                || key.contains("TOKEN"))
        {
            out.push_str(key);
            out.push_str("=[redacted]");
        } else {
            out.push_str(line);
        }
    }
    out
}

fn append_bounded(buf: &mut Vec<u8>, chunk: &[u8]) {
    if chunk.len() >= MAX_OUTPUT_BYTES {
        buf.clear();
        buf.extend_from_slice(&chunk[chunk.len() - MAX_OUTPUT_BYTES..]);
        return;
    }
    let total = buf.len() + chunk.len();
    if total > MAX_OUTPUT_BYTES {
        let drain = total - MAX_OUTPUT_BYTES;
        buf.drain(..drain);
    }
    buf.extend_from_slice(chunk);
}

#[cfg(unix)]
fn signal_process_group(pid: Option<u32>, sig: rustix::process::Signal) {
    let Some(raw) = pid else { return };
    let Ok(pgid_i32) = i32::try_from(raw) else {
        return;
    };
    if pgid_i32 > 1
        && let Some(pgid) = rustix::process::Pid::from_raw(pgid_i32)
    {
        let _ = rustix::process::kill_process_group(pgid, sig);
    }
}

/// Runs a subprocess in an owned process group with timeout, cancellation, and redacted output.
pub async fn run_command(
    file: &Path,
    args: &[String],
    cwd: &Path,
    env: &BTreeMap<String, String>,
    timeout: Duration,
    quiet: bool,
    mut cancel: Option<watch::Receiver<bool>>,
) -> Result<String, String> {
    if cancel.as_ref().is_some_and(|rx| *rx.borrow()) {
        return Err("Command cancelled before start.".to_owned());
    }

    let mut cmd = Command::new(file);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(unix)]
    cmd.process_group(0);

    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "Could not start program {}. Check installation and execution permissions. ({e})",
            file.display()
        )
    })?;

    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(ref mut pipe) = stdout {
            let mut tmp = [0u8; 8192];
            while let Ok(n) = pipe.read(&mut tmp).await {
                if n == 0 {
                    break;
                }
                append_bounded(&mut buf, &tmp[..n]);
            }
        }
        buf
    });
    let err_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(ref mut pipe) = stderr {
            let mut tmp = [0u8; 8192];
            while let Ok(n) = pipe.read(&mut tmp).await {
                if n == 0 {
                    break;
                }
                append_bounded(&mut buf, &tmp[..n]);
            }
        }
        buf
    });

    #[cfg_attr(not(unix), allow(unused_variables))]
    let pid = child.id();
    let mut termination: Option<&'static str> = None;

    let status = tokio::select! {
        res = child.wait() => res,
        _ = tokio::time::sleep(timeout) => {
            termination = Some("timed out");
            #[cfg(unix)]
            signal_process_group(pid, rustix::process::Signal::TERM);
            #[cfg(not(unix))]
            let _ = child.start_kill();
            tokio::select! {
                res = child.wait() => res,
                _ = tokio::time::sleep(KILL_GRACE) => {
                    #[cfg(unix)]
                    signal_process_group(pid, rustix::process::Signal::KILL);
                    #[cfg(not(unix))]
                    let _ = child.kill().await;
                    child.wait().await
                }
            }
        }
        _ = async {
            if let Some(ref mut rx) = cancel {
                while !*rx.borrow() {
                    if rx.changed().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                }
            } else {
                std::future::pending::<()>().await;
            }
        } => {
            termination = Some("cancelled");
            #[cfg(unix)]
            signal_process_group(pid, rustix::process::Signal::TERM);
            #[cfg(not(unix))]
            let _ = child.start_kill();
            tokio::select! {
                res = child.wait() => res,
                _ = tokio::time::sleep(KILL_GRACE) => {
                    #[cfg(unix)]
                    signal_process_group(pid, rustix::process::Signal::KILL);
                    #[cfg(not(unix))]
                    let _ = child.kill().await;
                    child.wait().await
                }
            }
        }
    };

    let mut combined = out_task.await.unwrap_or_default();
    combined.extend_from_slice(&err_task.await.unwrap_or_default());
    let text = String::from_utf8_lossy(&combined);
    let safe = redact(&text, cwd);
    if !quiet && !safe.is_empty() {
        print!("{safe}");
    }

    let exit_status = status.map_err(|e| format!("failed waiting for {}: {e}", file.display()))?;
    if exit_status.success() && termination.is_none() {
        Ok(safe)
    } else {
        let preview_args = args.iter().take(3).cloned().collect::<Vec<_>>().join(" ");
        let reason = termination.unwrap_or("failed");
        let code_str = exit_status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "signal".to_owned());
        let trimmed = safe.trim();
        let mut tail_start = trimmed.len().saturating_sub(1500);
        while tail_start < trimmed.len() && !trimmed.is_char_boundary(tail_start) {
            tail_start += 1;
        }
        let tail = &trimmed[tail_start..];
        Err(format!(
            "{} {preview_args} {reason} ({code_str}). {tail}",
            file.display()
        ))
    }
}

/// Recursively copies `src` to `dst`, applying `filter` to each entry.
pub fn copy_dir_filtered<F>(src: &Path, dst: &Path, filter: &F) -> Result<(), String>
where
    F: Fn(&Path) -> bool,
{
    if !filter(src) {
        return Ok(());
    }
    let meta =
        fs::symlink_metadata(src).map_err(|e| format!("failed to stat {}: {e}", src.display()))?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    if meta.is_dir() {
        fs::create_dir_all(dst).map_err(|e| format!("failed to create {}: {e}", dst.display()))?;
        let mut entries: Vec<_> = fs::read_dir(src)
            .map_err(|e| format!("failed to read {}: {e}", src.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed to iterate {}: {e}", src.display()))?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let child_src = entry.path();
            if !filter(&child_src) {
                continue;
            }
            let child_dst = dst.join(entry.file_name());
            let child_meta = fs::symlink_metadata(&child_src)
                .map_err(|e| format!("failed to stat {}: {e}", child_src.display()))?;
            if child_meta.file_type().is_symlink() {
                continue;
            }
            if child_meta.is_dir() {
                copy_dir_filtered(&child_src, &child_dst, filter)?;
            } else if child_meta.is_file() {
                fs::copy(&child_src, &child_dst).map_err(|e| {
                    format!(
                        "failed to copy {} to {}: {e}",
                        child_src.display(),
                        child_dst.display()
                    )
                })?;
            }
        }
    } else if meta.is_file() {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
        }
        fs::copy(src, dst)
            .map_err(|e| format!("failed to copy {} to {}: {e}", src.display(), dst.display()))?;
    }
    Ok(())
}

/// Links entries of `src_node_modules` into `dst_node_modules`, skipping `.vite*` and `.cache*`.
pub fn link_node_modules(src_modules: &Path, dst_modules: &Path) -> Result<(), String> {
    if !src_modules.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(dst_modules)
        .map_err(|e| format!("failed to create {}: {e}", dst_modules.display()))?;
    for entry in fs::read_dir(src_modules)
        .map_err(|e| format!("failed to read {}: {e}", src_modules.display()))?
    {
        let entry = entry.map_err(|e| format!("failed to read node_modules entry: {e}"))?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with(".vite") || name_str.starts_with(".cache") {
            continue;
        }
        let target = entry.path();
        let link = dst_modules.join(&name);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link).map_err(|e| {
            format!(
                "failed to link {} -> {}: {e}",
                link.display(),
                target.display()
            )
        })?;
        #[cfg(windows)]
        {
            if target.is_dir() {
                std::os::windows::fs::symlink_dir(&target, &link)
                    .or_else(|_| {
                        copy_dir_filtered(&target, &link, &|_| true).map_err(std::io::Error::other)
                    })
                    .map_err(|e| format!("failed to link {}: {e}", link.display()))?;
            } else {
                std::os::windows::fs::symlink_file(&target, &link)
                    .or_else(|_| fs::copy(&target, &link).map(|_| ()))
                    .map_err(|e| format!("failed to link {}: {e}", link.display()))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_tokens_urls_and_env_secrets() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(".env.test.local"),
            "E2E_PASSWORD=my-very-secret-pw\n",
        )
        .unwrap();
        let raw = "key=sb_secret_abc123 token=eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.sig url=postgres://u:p@127.0.0.1:5432/db pw=my-very-secret-pw\nAPI_KEY=raw";
        let out = redact(raw, dir.path());
        assert!(!out.contains("sb_secret_abc123"));
        assert!(!out.contains("eyJhbGciOiJIUzI1NiJ9"));
        assert!(!out.contains("u:p@127.0.0.1"));
        assert!(!out.contains("my-very-secret-pw"));
        assert!(out.contains("API_KEY=[redacted]"));
    }
}
