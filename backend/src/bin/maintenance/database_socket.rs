//! Operator-installed Linux socket guard. Only explicit preparation creates
//! new directories. It never opens the parent gate or changes database state.
mod gate;
mod roles;
mod server;
mod settings;
mod system;

use gate::Phase;
use sea_query::{
    Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement, Value as Param,
};
use serde_json::Value;
use std::{ffi::OsString, io};

const ERROR: &str = "Database socket preflight failed. Keep native services stopped.";
const OPTIONS: &str = "-c search_path=pg_catalog -c default_transaction_read_only=on -c default_transaction_isolation=serializable -c statement_timeout=5000";
fn refused() -> io::Error {
    io::Error::other(ERROR)
}

fn json_row(row: SelectStatement) -> SelectStatement {
    Query::select()
        .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("facts")))
        .from_subquery(row, "facts")
        .take()
}
fn json_rows(rows: SelectStatement) -> SelectStatement {
    Query::select()
        .expr(Func::if_null(
            Func::cust("pg_catalog.json_agg").arg(Expr::col("facts")),
            Expr::val("[]").cast_as("json"),
        ))
        .from_subquery(rows, "facts")
        .take()
}

// Use PostgreSQL 17 psql's extended protocol to keep all data out of query
// text even before the additional Unix socket is available. Only controlled,
// single-line parameters are permitted in this private stdin stream.
fn bind(query: SelectStatement, script: &mut String) -> io::Result<()> {
    let (text, params) = query.build(PostgresQueryBuilder);
    if text.contains([';', '\\', '\r', '\n']) {
        return Err(refused());
    }
    script.push_str(&text);
    if !params.0.is_empty() {
        script.push_str("\n\\bind");
        for param in params.0 {
            let value = match param {
                Param::String(Some(s)) => s,
                Param::Int(Some(n)) => n.to_string(),
                Param::BigUnsigned(Some(n)) => n.to_string(),
                Param::Bool(Some(v)) => v.to_string(),
                _ => return Err(refused()),
            };
            if value.contains(['\\', '\'', '\0', '\r', '\n', '`']) {
                return Err(refused());
            }
            script.push_str(" '");
            script.push_str(&value);
            script.push('\'');
        }
    }
    script.push_str("\n\\g\n");
    Ok(())
}
fn policy(names: &[String]) -> io::Result<String> {
    roles::check_logins(names)?;
    let mut script = String::new();
    for query in settings::queries().into_iter().chain(roles::queries(names)) {
        bind(query, &mut script)?;
    }
    Ok(script)
}

fn decode(raw: &str) -> io::Result<Vec<Value>> {
    // PostgreSQL may put newlines inside JSON aggregates.
    serde_json::Deserializer::from_str(raw)
        .into_iter::<Value>()
        .take(settings::ROWS + 3)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| refused())
}

fn validate(raw: &str, names: &[String], expanded: bool) -> io::Result<()> {
    let rows = decode(raw)?;
    let (facts, logins) = rows.split_at_checked(settings::ROWS).ok_or_else(refused)?;
    settings::validate(facts, expanded)?;
    roles::validate(logins, names)
}

fn guard(phase: Phase, names: &[String]) -> io::Result<()> {
    if !rustix::process::geteuid().is_root() {
        return Err(refused());
    }
    let expanded = phase != Phase::Prepare;
    let input = policy(names)?;
    let gid = system::group()?;
    gate::runtime_root()?;
    let db = server::inspect(expanded)?;
    let output = system::docker(
        &[
            "exec",
            "-i",
            "--env",
            &format!("PGOPTIONS={OPTIONS}"),
            "--env",
            "PGCONNECT_TIMEOUT=5",
            &db.id,
            "psql",
            "-XwqAt",
            "-h",
            server::INTERNAL,
            "-p",
            "5432",
            "-U",
            "supabase_admin",
            "-d",
            "postgres",
            "-v",
            "ON_ERROR_STOP=1",
            "--single-transaction",
            "--file=-",
        ],
        Some(input.as_bytes()),
    )?;
    validate(&output, names, expanded)?;
    db.verify_pid()?;
    if let Some(identity) = gate::check(phase, db.uid, gid)?
        && db.socket_identity()? != identity
    {
        return Err(refused());
    }
    db.verify_pid()
}

pub(crate) fn run(args: &[OsString]) -> Result<(), &'static str> {
    let Some((flag, names)) = args.split_first() else {
        return Err(ERROR);
    };
    let phase = match flag.to_str() {
        Some("--prepare") => Phase::Prepare,
        Some("--verify") => Phase::Verify,
        Some("--check") => Phase::Check,
        _ => return Err(ERROR),
    };
    let names = names
        .iter()
        .map(|name| name.to_str().map(str::to_owned).ok_or(ERROR))
        .collect::<Result<Vec<_>, _>>()?;
    guard(phase, &names).map_err(|_| ERROR)?;
    println!("native-database-socket-v1");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_incomplete_inputs_and_meta_commands() {
        let names = ["luminovia_reader".to_owned()];
        let script = policy(&names).unwrap();
        assert_eq!(script.matches("\n\\g\n").count(), 4);
        for line in script.lines().filter(|l| l.contains("luminovia_reader")) {
            assert!(line.starts_with("\\bind "));
        }
        assert!(policy(&["x\n\\quit".to_owned()]).is_err());
        assert!(validate("{}\n{}", &names, false).is_err());
        assert!(run(&["--invalid".into()]).is_err());
    }
    #[test]
    #[ignore = "requires isolated PostgreSQL 17 SCRAM fixture with dedicated luminovia_reader"]
    fn postgres17_socket() {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        let path = std::env::var("LUMINOVIA_TEST_SOCKET_DIRECTORY").unwrap();
        assert!(std::path::Path::new(&path).is_absolute());
        let names = ["luminovia_reader".to_owned()];
        let mut child = Command::new("psql")
            .env("PGOPTIONS", OPTIONS)
            .args([
                "-XwqAt",
                "-h",
                &path,
                "-p",
                "5432",
                "-U",
                "supabase_admin",
                "-d",
                "postgres",
                "-v",
                "ON_ERROR_STOP=1",
                "--single-transaction",
                "--file=-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(policy(&names).unwrap().as_bytes())
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success());
        let raw = String::from_utf8(result.stdout).unwrap();
        assert!(validate(&raw, &names, false).is_err());
        let mut rows = decode(&raw).unwrap();
        assert_eq!(rows[0]["socket_directories"], path);
        rows[0]["socket_directories"] = Value::String(server::socket_directories(false));
        settings::validate(&rows[..settings::ROWS], false).unwrap();
        roles::validate(&rows[settings::ROWS..], &names).unwrap();
        assert!(roles::validate(&rows[settings::ROWS..], &["missing".into()]).is_err());
    }
}
