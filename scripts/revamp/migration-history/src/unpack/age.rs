//! Run age without a shell, streaming the verified ciphertext descriptor to stdin.
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    process::{Pid, Signal, kill_process_group},
};
use std::{
    fs::File,
    io::{self, Read},
    os::unix::process::CommandExt,
    path::Path,
    process::{ChildStdout, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn error() -> io::Error {
    io::Error::other("authenticated recovery decryption failed")
}

// Only this reader consumes the pipe. Poll before each read, including EOF,
// so a subprocess holding the write end cannot bypass the deadline.
struct Stream {
    pipe: ChildStdout,
    deadline: Instant,
}
impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let left = self
            .deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(error)?;
        let limit = Timespec::try_from(left).map_err(|_| error())?;
        if poll(&mut [PollFd::new(&self.pipe, PollFlags::IN)], Some(&limit))? == 0 {
            return Err(error());
        }
        self.pipe.read(buf)
    }
}

pub(super) fn decrypt<T>(
    binary: &Path,
    identity: &Path,
    ciphertext: File,
    timeout: Duration,
    consume: impl FnOnce(&mut dyn Read) -> io::Result<T>,
) -> io::Result<T> {
    let _identity = crate::private_file::open_private(identity)?;
    let mut command = Command::new(binary);
    command
        .args(["--decrypt", "--identity"])
        .arg(identity)
        .process_group(0)
        .env_clear()
        .env(
            "PATH",
            std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into()),
        )
        .envs([("HOME", "/nonexistent"), ("LC_ALL", "C")])
        .stdin(Stdio::from(ciphertext))
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|_| error())?;
    let deadline = Instant::now() + timeout;
    let consumed = (|| {
        let mut reader = Stream {
            pipe: child.stdout.take().ok_or_else(error)?,
            deadline,
        };
        let result = consume(&mut reader)?;
        io::copy(&mut reader, &mut io::sink())?;
        Ok::<_, io::Error>(result)
    })();
    while consumed.is_ok() && Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return consumed,
            Ok(Some(_)) => return Err(error()),
            Ok(None) => thread::sleep(Duration::from_millis(5)),
            Err(_) => break,
        }
    }
    // The unreaped leader still owns this pid. Kill the group before wait.
    if let Some(pid) = Pid::from_raw(child.id() as i32) {
        let _ = kill_process_group(pid, Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(error())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    fn executable(directory: &Path, name: &str, body: &str) -> std::path::PathBuf {
        let path = directory.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        path
    }

    fn identity(directory: &Path) -> std::path::PathBuf {
        let path = directory.join("recovery.agekey");
        fs::write(&path, "AGE-SECRET-KEY-1SYNTHETIC").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        path
    }

    #[test]
    fn decrypts_from_the_supplied_ciphertext_descriptor_and_drains_output() {
        let directory = tempfile::tempdir().unwrap();
        let key = identity(directory.path());
        let binary = executable(directory.path(), "age-fixture", "exec /usr/bin/cat");
        let ciphertext_path = directory.path().join("ciphertext");
        fs::write(&ciphertext_path, b"synthetic ciphertext only").unwrap();
        let ciphertext = fs::File::open(ciphertext_path).unwrap();
        let output = decrypt(
            &binary,
            &key,
            ciphertext,
            Duration::from_secs(2),
            |reader| {
                let mut output = Vec::new();
                reader.read_to_end(&mut output)?;
                Ok(output)
            },
        )
        .unwrap();
        assert_eq!(output, b"synthetic ciphertext only");
    }

    #[test]
    fn a_hung_child_is_killed_and_reaped_before_return() {
        let directory = tempfile::tempdir().unwrap();
        let key = identity(directory.path());
        let binary = executable(directory.path(), "age-hang", "exec /usr/bin/sleep 10");
        let ciphertext = fs::File::open("/dev/null").unwrap();
        let started = Instant::now();
        let result = decrypt(
            &binary,
            &key,
            ciphertext,
            Duration::from_millis(80),
            |reader| {
                io::copy(reader, &mut io::sink())?;
                Ok(())
            },
        );
        assert!(result.is_err());
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn descendants_holding_the_pipe_cannot_block_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let key = identity(dir.path());
        let binary = executable(dir.path(), "age-pipe", "/usr/bin/sleep 10 & exit 0");
        let started = Instant::now();
        assert!(
            decrypt(
                &binary,
                &key,
                File::open("/dev/null").unwrap(),
                Duration::from_millis(100),
                |_| Ok(())
            )
            .is_err()
        );
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn refuses_non_private_identity_paths() {
        let directory = tempfile::tempdir().unwrap();
        let key = identity(directory.path());
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
        let binary = executable(directory.path(), "age-fixture", "exec /usr/bin/cat");
        let result = decrypt(
            &binary,
            &key,
            fs::File::open("/dev/null").unwrap(),
            Duration::from_secs(1),
            |_| Ok(()),
        );
        assert!(result.is_err());
    }
}
