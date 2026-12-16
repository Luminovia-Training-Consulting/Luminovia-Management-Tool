//! Keep session locks and transaction state on one psql connection. Only
//! trusted scripts are accepted. Neither child output nor SQL enters errors.
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, ChildStdout, Command, Stdio},
    thread,
};

const MAX_OUTPUT: usize = 80 << 20;

fn failed() -> io::Error {
    io::Error::other("Academy database session failed")
}

pub(crate) struct Session {
    child: Child,
    output: Option<BufReader<ChildStdout>>,
}

impl Session {
    pub(crate) fn start(command: &mut Command) -> io::Result<Self> {
        let child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| failed())?;
        let mut session = Self {
            child,
            output: None,
        };
        session.output = Some(BufReader::new(
            session.child.stdout.take().ok_or_else(failed)?,
        ));
        Ok(session)
    }

    pub(crate) fn query(&mut self, sql: &str) -> io::Result<String> {
        self.run(sql, false)
    }

    pub(crate) fn apply(&mut self, sql: &str) -> io::Result<()> {
        self.run(sql, true).map(drop)
    }

    fn run(&mut self, sql: &str, quiet: bool) -> io::Result<String> {
        let result = self.exchange(sql, quiet);
        if result.is_err() {
            self.abort();
        }
        result.map_err(|_| failed())
    }

    fn exchange(&mut self, sql: &str, quiet: bool) -> io::Result<String> {
        let mut nonce = [0; 16];
        File::open("/dev/urandom")?.read_exact(&mut nonce)?;
        let marker = format!("academy_{:032x}\n", u128::from_be_bytes(nonce));
        let output = self.output.as_mut().ok_or_else(failed)?;
        let mut input = self.child.stdin.take().ok_or_else(failed)?;

        // Drain stdout while sending the script. Either pipe may fill before
        // the final command, including when a migration emits many rows.
        thread::scope(|scope| {
            let end = &marker;
            let writer = thread::Builder::new().spawn_scoped(scope, move || {
                if quiet {
                    input.write_all(b"\\o /dev/null\n")?;
                }
                input.write_all(sql.as_bytes())?;
                if quiet {
                    input.write_all(b"\n\\o")?;
                }
                write!(input, "\n\\echo {end}")?;
                input.flush()?;
                Ok::<_, io::Error>(input)
            })?;
            let result = read_reply(
                output,
                marker.as_bytes(),
                if quiet { 0 } else { MAX_OUTPUT },
            );
            if result.is_err() {
                // Unblock a writer waiting on a full pipe before joining it.
                let _ = self.child.kill();
            }
            self.child.stdin = Some(writer.join().map_err(|_| failed())??);
            result
        })
    }

    pub(crate) fn finish(mut self) -> io::Result<()> {
        drop(self.child.stdin.take());
        drop(self.output.take().ok_or_else(failed)?);
        if !self.child.wait().map_err(|_| failed())?.success() {
            return Err(failed());
        }
        Ok(())
    }

    fn abort(&mut self) {
        self.output.take();
        self.child.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.abort();
    }
}

// Limit the reader itself: checking the size after read_line would allow an
// unbounded allocation when the journal is returned as one JSON document.
fn read_reply(output: &mut impl BufRead, marker: &[u8], limit: usize) -> io::Result<String> {
    let mut bounded = output.take((limit + marker.len()) as u64);
    let mut bytes = Vec::new();
    loop {
        let start = bytes.len();
        if bounded.read_until(b'\n', &mut bytes)? == 0 {
            return Err(failed());
        }
        if &bytes[start..] == marker {
            bytes.truncate(start);
            let mut value = String::from_utf8(bytes).map_err(|_| failed())?;
            value.truncate(value.trim_end().len());
            value.drain(..value.len() - value.trim_start().len());
            return Ok(value);
        }
        if bytes.len() > limit {
            return Err(failed());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_frame_requires_a_complete_marker_line() {
        let mut data = &b"  ok\nend\nnext\n"[..];
        assert_eq!(read_reply(&mut data, b"end\n", 5).unwrap(), "ok");
        assert_eq!(data, b"next\n");
        for mut bad in [
            &b"end"[..],
            b"Xend\n",
            b"1234567890",
            b"\xff\nend\n",
            b"12345\nend\n",
        ] {
            assert!(read_reply(&mut bad, b"end\n", 5).is_err());
        }
    }

    #[cfg(unix)]
    fn shell(script: &str) -> Session {
        Session::start(Command::new("/bin/sh").args(["-c", script])).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn quiet_scripts_restore_output_and_markers_change() -> io::Result<()> {
        let mut session = shell(
            r#"
            while IFS= read -r line; do
                case "$line" in
                    '\o /dev/null') quiet=yes ;;
                    '\o') quiet=no ;;
                    '\echo '*) marker=${line#* }
                        [ "$marker" != "$last" ] || exit 1
                        last=$marker
                        printf '%s\n' "$marker" ;;
                    *) [ "$quiet" = yes ] || printf '%s\n' "$line" ;;
                esac
            done
        "#,
        );
        assert_eq!(session.query("  first ")?, "first");
        session.apply("hidden")?;
        assert_eq!(session.query("last")?, "last");
        session.finish()
    }

    #[cfg(unix)]
    #[test]
    fn broken_session_cannot_be_reused_or_expose_errors() {
        let mut session = shell("echo private >&2; echo secret; exit 1");
        assert_eq!(
            session.query("sensitive").unwrap_err().to_string(),
            failed().to_string()
        );
        assert!(session.apply("again").is_err());
        assert!(session.finish().is_err());
        assert!(shell("exit 2").finish().is_err());
    }
}
