use std::{
    io::{self, Read, Write},
    os::fd::AsFd,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};

const GROUP: &str = "luminovia-db-clients";
const MAX_OUTPUT: usize = 1024 * 1024;
const MAX_INPUT: usize = 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(15);

fn unavailable() -> io::Error {
    io::Error::other("Socket preflight unavailable. Keep native services stopped.")
}

fn nonblocking(fd: impl AsFd) -> io::Result<()> {
    let flags = fcntl_getfl(&fd)?;
    fcntl_setfl(fd, flags | OFlags::NONBLOCK)?;
    Ok(())
}

fn capture(child: &mut Child, mut input: &[u8]) -> io::Result<String> {
    let mut reader = child.stdout.take().ok_or_else(unavailable)?;
    let mut writer = child.stdin.take();
    if let Some(writer) = &writer {
        nonblocking(writer)?;
    }
    nonblocking(&reader)?;
    let mut output = Vec::new();
    let mut buffer = [0; 8192];
    let deadline = Instant::now() + DEADLINE;
    let mut eof = false;
    loop {
        if Instant::now() >= deadline {
            return Err(unavailable());
        }
        let mut progressed = false;
        if input.is_empty() {
            writer.take();
        } else {
            let writer = writer.as_mut().ok_or_else(unavailable)?;
            match writer.write(input) {
                Ok(0) => return Err(unavailable()),
                Ok(sent) => {
                    input = &input[sent..];
                    progressed = true;
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) => {}
                Err(_) => return Err(unavailable()),
            }
        }
        if !eof {
            match reader.read(&mut buffer) {
                Ok(0) => {
                    eof = true;
                    progressed = true;
                }
                Ok(received) => {
                    if received > MAX_OUTPUT - output.len() {
                        return Err(unavailable());
                    }
                    output.extend_from_slice(&buffer[..received]);
                    progressed = true;
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) => {}
                Err(_) => return Err(unavailable()),
            }
        }
        if eof && let Some(status) = child.try_wait().map_err(|_| unavailable())? {
            if !status.success() || !input.is_empty() {
                return Err(unavailable());
            }
            return String::from_utf8(output)
                .map(|text| text.trim().to_owned())
                .map_err(|_| unavailable());
        }
        if !progressed {
            thread::sleep(Duration::from_millis(5));
        }
    }
}

fn run(mut command: Command, input: Option<&[u8]>) -> io::Result<String> {
    if input.is_some_and(|input| input.len() > MAX_INPUT) {
        return Err(unavailable());
    }
    let mut child = command
        .env_clear()
        .envs([
            ("PATH", "/usr/bin:/bin"),
            ("HOME", "/root"),
            ("LC_ALL", "C"),
        ])
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| unavailable())?;
    let result = capture(&mut child, input.unwrap_or_default());
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result.map_err(|_| unavailable())
}

pub(super) fn docker(args: &[&str], input: Option<&[u8]>) -> io::Result<String> {
    let mut command = Command::new("/usr/bin/docker");
    command.arg("--host=unix:///var/run/docker.sock").args(args);
    run(command, input)
}

fn getent(args: &[&str]) -> io::Result<String> {
    let mut command = Command::new("/usr/bin/getent");
    command.args(args);
    run(command, None)
}

fn dedicated_group(group: &str, passwd: &str) -> io::Result<u32> {
    let invalid = || io::Error::other("Use a dedicated empty socket group.");
    let mut fields = group.split(':');
    if group.contains('\n') || fields.next() != Some(GROUP) || fields.next().is_none() {
        return Err(invalid());
    }
    let gid = fields
        .next()
        .and_then(|field| field.parse::<u32>().ok())
        .ok_or_else(invalid)?;
    if matches!(gid, 0 | 65534 | u32::MAX)
        || fields.next() != Some("")
        || fields.next().is_some()
        || passwd.is_empty()
    {
        return Err(invalid());
    }
    for line in passwd.lines() {
        let mut fields = line.split(':');
        let primary = fields
            .nth(3)
            .and_then(|field| field.parse::<u32>().ok())
            .ok_or_else(invalid)?;
        if primary == gid || fields.count() != 3 {
            return Err(invalid());
        }
    }
    Ok(gid)
}

pub(super) fn group() -> io::Result<u32> {
    if !rustix::process::geteuid().is_root() {
        return Err(io::Error::other("Root operator required."));
    }
    let group = getent(&["group", GROUP])?;
    let passwd = getent(&["passwd"])?;
    dedicated_group(&group, &passwd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dedicated_empty_groups_pass() {
        let passwd = "root:x:0:0:root:/root:/bin/bash\npostgres:x:234:234::/var/lib/postgres:/usr/sbin/nologin";
        assert_eq!(
            dedicated_group("luminovia-db-clients:x:236:", passwd).unwrap(),
            236
        );
        for group in [
            "luminovia-db-clients:x:236:someone",
            "luminovia-db-clients:x:234:",
            "luminovia-db-clients:x:0:",
            "luminovia-db-clients:x:65534:",
            "other-group:x:236:",
            "luminovia-db-clients:x:236:\nother-group:x:237:",
        ] {
            assert!(dedicated_group(group, passwd).is_err(), "{group}");
        }
        assert!(dedicated_group("luminovia-db-clients:x:236:", "invalid user inventory").is_err());
    }
}
