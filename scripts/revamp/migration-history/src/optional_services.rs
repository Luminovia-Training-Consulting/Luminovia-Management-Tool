//! A local, read-only snapshot of optional Supabase bootstrap dependencies.
//! No routine source, connection parameters or database errors enter reports.
use super::optional_services_dao::probes;
use serde_json::{Value, json};
use std::{
    io,
    process::{Command, Stdio},
};

fn decode(keys: &[&str], bytes: &[u8]) -> io::Result<Value> {
    let bad = || io::Error::other("invalid optional service inventory");
    let mut lines = std::str::from_utf8(bytes).map_err(|_| bad())?.lines();
    let mut findings = serde_json::Map::new();
    for &key in keys {
        let found = match lines.next() {
            Some("true") => true,
            Some("false") => false,
            _ => return Err(bad()),
        };
        if findings.insert(key.to_owned(), found.into()).is_some() {
            return Err(bad());
        }
    }
    if findings.is_empty() || lines.next().is_some() {
        return Err(bad());
    }
    Ok(Value::Object(findings))
}

fn snapshot(database: &str, queries: &[(&str, String)]) -> io::Result<Value> {
    let mut command = Command::new("psql");
    // Separate -c arguments keep each scalar result visible. One transaction
    // provides a consistent catalog snapshot across all probes in this DB.
    command.args(["-X", "-w", "-qAt", "-1", "-v", "ON_ERROR_STOP=1", "-d",database])
        .stdin(Stdio::null())
        .env("PGCONNECT_TIMEOUT","5")
        .env("PGOPTIONS","-c default_transaction_read_only=on -c default_transaction_isolation=repeatable\\ read -c search_path=pg_catalog -c statement_timeout=15000 -c lock_timeout=3000");
    let mut keys = Vec::with_capacity(queries.len());
    for (name, query) in queries {
        keys.push(*name);
        command.arg("-c").arg(query);
    }
    let output = command.output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "optional service inventory failed for {database}"
        )));
    }
    decode(&keys, &output.stdout)
}

pub(crate) fn bootstrap(owner: &str, seconds: &str) -> io::Result<()> {
    let queries = super::bootstrap_dao::probes(owner, seconds)?;
    let checks = snapshot("postgres", &queries)?;
    let matched = checks
        .as_object()
        .is_some_and(|values| values.values().all(|v| v.as_bool() == Some(true)));
    println!(
        "{}",
        json!({
            "schema":1,
            "checks":checks,
            "catalog_matches":matched,
            "credentials_verified":false,
            "retirement_authorized":false
        })
    );
    if !matched {
        return Err(io::Error::other(
            "bootstrap catalog differs from expected configuration",
        ));
    }
    Ok(())
}

pub(crate) fn run() -> io::Result<()> {
    let queries = probes();
    let app = snapshot("postgres", &queries)?;
    let services = snapshot("_supabase", &queries)?;
    println!(
        "{}",
        json!({
            "schema":1,
            "databases":{"postgres":app,"_supabase":services},
            "external_callers_verified":false,
            "retirement_authorized":false
        })
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_requires_one_boolean_per_distinct_key() {
        let keys = ["first", "second"];
        assert_eq!(
            decode(&keys, b"false\ntrue\n").unwrap(),
            json!({"first":false,"second":true})
        );
        for invalid in [
            "",
            "false\n",
            "true\ntrue\ntrue\n",
            "false\n\n",
            "false\nt\n",
            "true\nunknown\n",
        ] {
            assert!(decode(&keys, invalid.as_bytes()).is_err());
        }
        assert!(decode(&["a", "a"], b"true\nfalse\n").is_err());
        assert!(decode(&[], b"").is_err());
    }
}
