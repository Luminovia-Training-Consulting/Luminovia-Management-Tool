//! Private host pipes. No shell, inherited stdin or Docker diagnostics in the
//! export. Even a well-formed snapshot is unusable if any producer failed.
use super::{STORAGE_BINARY, command, invalid};
use luminovia_backend::identifiers::canonical_uuid;
use std::{
    io::{self, BufRead, BufReader, Read},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const INVENTORY_LIMIT: u64 = 16 * 1024 * 1024;

fn docker(args: &[&str]) -> Command {
    let mut cmd = command("docker");
    cmd.arg("--host=unix:///var/run/docker.sock").args(args);
    cmd
}

fn valid_container(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[derive(Default)]
struct Pipeline(Vec<Child>);

impl Drop for Pipeline {
    fn drop(&mut self) {
        // This also runs after partial startup, timeout and consumer panic.
        for child in self.0.iter_mut().rev() {
            let _ = child.kill();
        }
        for child in &mut self.0 {
            let _ = child.wait();
        }
    }
}

impl Pipeline {
    fn finish(mut self) -> io::Result<()> {
        // EOF may precede exit. Check every stage, including the SQL producer.
        let deadline = Instant::now() + Duration::from_secs(30);
        while let Some(child) = self.0.last_mut() {
            match child.try_wait()? {
                Some(status) if status.success() => {
                    self.0.pop();
                }
                None if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
                _ => return Err(invalid()),
            }
        }
        Ok(())
    }
}

fn stream<T>(
    commands: impl IntoIterator<Item = Command>,
    timeout: Duration,
    consume: impl FnOnce(&mut dyn BufRead) -> io::Result<T>,
) -> io::Result<T> {
    let mut children = Pipeline::default();
    let mut output = None;
    for mut cmd in commands {
        let stdin = output.take().map_or_else(Stdio::null, Stdio::from);
        let mut child = cmd
            .stdin(stdin)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        output = child.stdout.take();
        children.0.push(child);
    }
    let mut reader = BufReader::with_capacity(64 * 1024, output.ok_or_else(invalid)?);
    // A timeout applied only to wait() cannot interrupt a blocked pipe read.
    // The watchdog owns all writers and closes them on timeout or cancellation.
    let (done, signal) = mpsc::channel();
    let watchdog = thread::Builder::new().spawn(move || {
        signal.recv_timeout(timeout).map_err(|_| invalid())?;
        children.finish()
    })?;
    let result = consume(&mut reader).and_then(|value| {
        if reader.fill_buf()?.is_empty() {
            Ok(value)
        } else {
            Err(invalid())
        }
    });
    drop(reader);
    if result.is_ok() {
        let _ = done.send(());
    }
    drop(done);
    let status = watchdog.join().map_err(|_| invalid())?;
    let value = result?;
    status?;
    Ok(value)
}

pub(super) fn database<T>(
    db: &str,
    consume: impl FnOnce(&mut dyn BufRead) -> io::Result<T>,
) -> io::Result<T> {
    if !valid_container(db) {
        return Err(invalid());
    }
    // Re-exec the running inode so an atomic upgrade cannot mix two
    // releases between query generation, filtering and archive creation.
    let binary = "/proc/self/exe";
    let mut script = command(binary);
    script.arg("--offboard-read");
    let facts = docker(&[
        "exec", "-i", "--user", "postgres", db, "psql", "-wXqAt", "-U", "postgres", "-d",
        "postgres",
    ]);
    let mut filter = command(binary);
    filter.arg("--offboard-filter");
    stream([script, facts, filter], Duration::from_secs(600), consume)
}

pub(super) fn object<T>(
    storage: &str,
    path: &str,
    consume: impl FnOnce(&mut dyn Read) -> io::Result<T>,
) -> io::Result<T> {
    stream(
        [storage_command(storage, path)?],
        Duration::from_secs(300),
        |reader| consume(reader),
    )
}

fn storage_command(storage: &str, path: &str) -> io::Result<Command> {
    let mut parts = path.split('/');
    if !valid_container(storage)
        || !(0..3).all(|_| parts.next().is_some_and(canonical_uuid))
        || parts.next().is_some()
    {
        return Err(invalid());
    }
    Ok(docker(&["exec", storage, STORAGE_BINARY, path]))
}

pub(super) fn capture(args: &[&str]) -> io::Result<Vec<u8>> {
    if !matches!(args.first(), Some(&"ps" | &"inspect")) {
        return Err(invalid());
    }
    stream([docker(args)], Duration::from_secs(30), |reader| {
        let mut bytes = Vec::new();
        if reader.take(INVENTORY_LIMIT + 1).read_to_end(&mut bytes)? as u64 > INVENTORY_LIMIT {
            return Err(invalid());
        }
        Ok(bytes)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_canonical_object_path_reaches_the_private_client() {
        let id = "b".repeat(64);
        let path = ["12345678-1234-4123-a123-123456789abc"; 3].join("/");
        let client = storage_command(&id, &path).unwrap();
        assert_eq!(client.get_program(), "docker");
        assert_eq!(
            client.get_args().collect::<Vec<_>>(),
            [
                "--host=unix:///var/run/docker.sock",
                "exec",
                &id,
                STORAGE_BINARY,
                &path
            ]
        );
        assert!(storage_command(&id, "../foreign").is_err());
        assert!(storage_command("--help", &path).is_err());
    }

    fn collect(reader: &mut dyn BufRead) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    #[test]
    fn checks_upstream_status_and_rejects_unconsumed_bytes() {
        let timeout = Duration::from_secs(5);
        let mut source = command("/usr/bin/printf");
        source.arg("example");
        assert_eq!(
            stream([source, command("/bin/cat")], timeout, collect).unwrap(),
            b"example"
        );
        assert!(
            stream(
                [command("/bin/false"), command("/bin/cat")],
                timeout,
                collect
            )
            .is_err()
        );
        let mut source = command("/usr/bin/printf");
        source.arg("unconsumed");
        assert!(stream([source], timeout, |_| Ok(())).is_err());
    }

    #[test]
    fn watchdog_interrupts_a_stalled_pipe() {
        let mut source = command("/bin/sleep");
        source.arg("10");
        let start = Instant::now();
        assert!(stream([source], Duration::from_millis(50), collect).is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
