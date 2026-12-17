//! The untrusted recovery catalog cannot select a command, path or executable.
use super::{Input, container, installer, invalid, render_plan, targets};
use crate::{bounded_command, database_restore, restore_acl, summary};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, Read},
    process::Command,
    time::Duration,
};

const LIMIT: usize = 16 << 20;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Install {
    container: String,
    requested: BTreeMap<String, String>,
    recovery: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Verify {
    container: String,
    database: String,
    expected: Value,
    #[serde(rename = "summaryDigest")]
    summary_digest: String,
}

fn request<T: serde::de::DeserializeOwned>() -> io::Result<T> {
    let mut body = Vec::new();
    io::stdin()
        .lock()
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut body)?;
    if body.len() > LIMIT {
        return Err(invalid());
    }
    serde_json::from_slice(&body).map_err(|_| invalid())
}

fn docker(args: &[&str], input: Vec<u8>, limit: usize) -> io::Result<String> {
    let mut command = Command::new("docker");
    command.args(args);
    let bytes = bounded_command::exchange(command, input, Duration::from_secs(180), limit)?;
    String::from_utf8(bytes).map_err(|_| invalid())
}

fn owned(name: &str) -> io::Result<String> {
    container::owned_name(name).ok_or_else(invalid)?;
    let fields = docker(
        &[
            "inspect",
            "--type=container",
            "--format",
            container::FORMAT,
            name,
        ],
        vec![],
        16384,
    )?;
    container::inspect(name, &fields)
}

pub(crate) fn install() -> io::Result<()> {
    let req: Install = request()?;
    let (tar, report) = installer::archive(&req.requested, &req.recovery)?;
    let id = owned(&req.container)?;
    if report["installerFiles"] != 0 {
        let share = docker(&["exec", &id, "pg_config", "--sharedir"], vec![], 4096)?;
        let dest = container::destination(share.trim_end_matches(['\r', '\n']))?;
        docker(&["cp", "-", &format!("{id}:{dest}")], tar, 4096)?;
    }
    println!("{report}");
    Ok(())
}

fn reconcile(
    expected: Value,
    sql: String,
    mut execute: impl FnMut(String) -> io::Result<String>,
) -> io::Result<()> {
    let source = serde_json::from_value(expected["functions"].clone()).map_err(|_| invalid())?;
    let targets = execute(targets())?
        .lines()
        .map(|row| serde_json::from_str(row).map_err(|_| invalid()))
        .collect::<io::Result<_>>()?;
    let commands = render_plan(&Input { source, targets })?;
    execute(commands)?;
    let actual = serde_json::from_str(&execute(sql)?).map_err(|_| invalid())?;
    restore_acl::compare(actual, expected)
}

pub(crate) fn verify() -> io::Result<()> {
    let req: Verify = request()?;
    database_restore::database_name(&req.database)?;
    let sql = summary::render();
    if req.expected["database"] != req.database
        || migration_history::sha256(sql.as_bytes()) != req.summary_digest
    {
        return Err(invalid());
    }
    let id = owned(&req.container)?;
    reconcile(req.expected, sql, |query| {
        docker(
            &[
                "exec",
                "-i",
                &id,
                "psql",
                "-U",
                "supabase_admin",
                "-d",
                &req.database,
                "-X",
                "-qAt",
                "-v",
                "ON_ERROR_STOP=1",
                "-f",
                "-",
            ],
            query.into_bytes(),
            LIMIT,
        )
    })?;
    println!("verified");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compares_database_evidence_after_applying_the_plan() {
        let expected = serde_json::json!({"functions":[],"tables":[],"database":"postgres"});
        for matches in [true, false] {
            let mut returned = expected.clone();
            if !matches {
                returned["database"] = "another".into();
            }
            let mut replies = vec![returned.to_string(), String::new(), String::new()];
            let result = reconcile(expected.clone(), summary::render(), |_| {
                Ok(replies.pop().unwrap())
            });
            assert!(replies.is_empty());
            assert_eq!(result.is_ok(), matches);
        }
    }
}
