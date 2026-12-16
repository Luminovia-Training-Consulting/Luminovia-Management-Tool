//! Test-only transport to the same disposable database as the historical course RPCs.
//! psql 16+ sends the statement and parameters separately over the extended protocol.
use super::{Result, Statement};
use sea_query::Value;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

pub(super) struct Session {
    child: Child,
    input: ChildStdin,
    rows: BufReader<ChildStdout>,
}

const FAILED: &str = "XX000";

fn parameter(v: Value) -> Result<String> {
    let value = match v {
        Value::String(Some(s)) => s,
        Value::Int(Some(n)) => n.to_string(),
        Value::BigInt(Some(n)) => n.to_string(),
        Value::BigUnsigned(Some(n)) => n.to_string(),
        Value::Bool(Some(v)) => v.to_string(),
        _ => return Err(FAILED),
    };
    if value.contains('\0') {
        return Err("22023");
    }
    // Encode every byte so neither line breaks nor psql metacharacters
    // can terminate the bind argument or introduce a client command.
    Ok(value.bytes().map(|b| format!("\\{b:03o}")).collect())
}

impl Session {
    pub(super) fn begin(container: &str, database: &str) -> Result<Self> {
        let suffix = container
            .strip_prefix("supabase_db_luminovia-portal")
            .ok_or(FAILED)?;
        if !(suffix.is_empty()
            || suffix == "-test"
            || suffix.starts_with("-test-")
                && suffix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            || !database.strip_prefix("course_privacy_").is_some_and(|s| {
                s.len() == 32
                    && s.bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            })
        {
            return Err(FAILED);
        }
        let mut child = Command::new("docker")
            .args([
                "exec",
                "-i",
                container,
                "psql",
                "-U",
                "postgres",
                "-d",
                database,
                "-X",
                "-qAt",
                "-v",
                "ON_ERROR_STOP=1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| FAILED)?;
        let mut input = child.stdin.take().ok_or(FAILED)?;
        let rows = BufReader::new(child.stdout.take().ok_or(FAILED)?);
        luminovia_backend::transaction_dao::ScriptProfile::Provision
            .begin(&mut input)
            .map_err(|_| FAILED)?;
        Ok(Self { child, input, rows })
    }
    pub(super) fn run(&mut self, (statement, values): Statement) -> Result<Vec<String>> {
        let mut command = statement;
        if !values.0.is_empty() {
            command.push_str("\n\\bind");
            for v in values.0 {
                command.push_str(&format!(" '{}'", parameter(v)?));
            }
        }
        self.exchange(&command)
    }
    fn exchange(&mut self, query: &str) -> Result<Vec<String>> {
        writeln!(self.input, "{query}\n\\g\n\\echo registry_done").map_err(|_| FAILED)?;
        self.input.flush().map_err(|_| FAILED)?;
        let mut rows = Vec::new();
        loop {
            let mut line = String::new();
            if self.rows.read_line(&mut line).map_err(|_| FAILED)? == 0 {
                return Err(FAILED);
            }
            let line = line.trim_end();
            if line == "registry_done" {
                return Ok(rows);
            }
            if rows.len() >= 2 || line.len() > 65536 {
                return Err(FAILED);
            }
            rows.push(line.to_owned());
        }
    }
    pub(super) fn one(&mut self, q: Statement) -> Result<String> {
        let mut rows = self.run(q)?;
        if rows.len() != 1 {
            return Err("42501");
        }
        Ok(rows.remove(0))
    }
    pub(super) fn commit(mut self) -> Result<()> {
        self.exchange("COMMIT")?;
        Ok(())
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        // Closing the session rolls back every uncommitted rejection.
        let _ = writeln!(self.input, "\\q");
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bind_arguments_never_interpret_client_commands() {
        assert_eq!(
            parameter("'\n\\q".to_string().into()).unwrap(),
            "\\047\\012\\134\\161"
        );
        assert!(parameter("bad\0".to_string().into()).is_err());
    }
}
