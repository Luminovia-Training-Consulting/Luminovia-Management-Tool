//! One deadline for writing, draining, and reaping a private subprocess.
//! Errors never include command arguments, process output or request data.
use std::{
    io::{self, Read, Write},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
fn invalid() -> io::Error {
    io::Error::other("private subprocess failed")
}

pub(crate) fn exchange(
    command: Command,
    input: Vec<u8>,
    timeout: Duration,
    limit: usize,
) -> io::Result<Vec<u8>> {
    stream(command, io::Cursor::new(input), timeout, limit)
}

pub(crate) fn stream(
    mut command: Command,
    mut input: impl Read + Send + 'static,
    timeout: Duration,
    limit: usize,
) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| invalid())?;
    let result = (|| {
        let mut stdin = child.stdin.take().ok_or_else(invalid)?;
        let stdout = child.stdout.take().ok_or_else(invalid)?;
        let (send, receive) = mpsc::channel();
        // psql may start returning rows before it consumes the entire request.
        let writer = send.clone();
        thread::Builder::new()
            .spawn(move || {
                let result = io::copy(&mut input, &mut stdin).and_then(|_| stdin.flush());
                drop(stdin);
                let _ = writer.send(result.map(|_| None));
            })
            .map_err(|_| invalid())?;
        thread::Builder::new()
            .spawn(move || {
                let mut bytes = Vec::new();
                let result = stdout.take(limit as u64 + 1).read_to_end(&mut bytes);
                let _ = send.send(result.map(|_| Some(bytes)));
            })
            .map_err(|_| invalid())?;
        let mut response = None;
        for _ in 0..2 {
            if let Some(bytes) = receive
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| invalid())?
                .map_err(|_| invalid())?
            {
                if bytes.len() > limit {
                    return Err(invalid());
                }
                response = Some(bytes);
            }
        }
        while Instant::now() < deadline {
            match child.try_wait().map_err(|_| invalid())? {
                Some(status) if status.success() => return response.ok_or_else(invalid),
                Some(_) => return Err(invalid()),
                None => thread::sleep(Duration::from_millis(5)),
            }
        }
        Err(invalid())
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
