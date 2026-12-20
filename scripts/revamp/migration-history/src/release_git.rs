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
    #[cfg(not(windows))]
    let (binary, path) = ("/usr/bin/git", "/usr/bin:/bin");
    // Never resolve the release verifier's Git executable via the checkout or PATH.
    #[cfg(windows)]
    let (binary, path) = (
        r"C:\Program Files\Git\cmd\git.exe",
        r"C:\Program Files\Git\cmd",
    );
    let mut command = Command::new(binary);
    command
        .current_dir(root)
        .env_clear()
        .env("PATH", path)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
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
