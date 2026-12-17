//! Bounded, read-only release inventory. Ignore inherited Git configuration.
use std::{
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
};
fn invalid() -> io::Error {
    io::Error::other("invalid release tree")
}
pub(crate) fn git(root: &Path, args: &[&str], paths: &[&str]) -> io::Result<Vec<u8>> {
    let mut command = Command::new("/usr/bin/git");
    command
        .current_dir(root)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "--no-replace-objects",
            "--literal-pathspecs",
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args);
    if !paths.is_empty() {
        command.arg("--").args(paths);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut bytes = Vec::new();
    const LIMIT: u64 = 4 << 20;
    let read = child
        .stdout
        .take()
        .ok_or_else(invalid)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes);
    if read.is_err() || bytes.len() as u64 > LIMIT {
        let _ = child.kill();
        let _ = child.wait();
        return Err(invalid());
    }
    if !child.wait()?.success() {
        return Err(invalid());
    }
    Ok(bytes)
}
