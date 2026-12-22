//! The untrusted recovery catalog cannot select a command, path or executable.
use super::{Input, container, dumps, globals, installer, render_plan, targets};
use crate::{bounded_command, database_restore, restore_acl, summary};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, Read},
    process::Command,
    time::Duration,
};
use std::{fs::File, io::Seek, path::PathBuf};
use zeroize::Zeroizing;

const LIMIT: usize = 16 << 20;
fn invalid() -> io::Error {
    io::Error::other("invalid isolated recovery input")
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Install {
    container: String,
    requested: BTreeMap<String, String>,
    recovery: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct Restore {
    container: String,
    temporary: PathBuf,
    catalog_digest: String,
    summary_digest: String,
}

#[derive(Deserialize)]
struct Catalog {
    format: String,
    databases: Vec<database_restore::Database>,
    parts: BTreeMap<String, Part>,
    #[serde(rename = "extensionRecovery")]
    extensions: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Part {
    plaintext_bytes: u64,
    plaintext_sha256: String,
}

impl Part {
    fn check(&self, len: u64, digest: &str) -> io::Result<()> {
        if len == 0 || len != self.plaintext_bytes || digest != self.plaintext_sha256 {
            return Err(io::Error::other("recovered part size or digest mismatch"));
        }
        Ok(())
    }
    fn check_dump(&self, file: &mut File) -> io::Result<()> {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 8192];
        let mut size = 0u64;
        loop {
            let count = file.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            size = size.saturating_add(count as u64);
            hash.update(&buffer[..count]);
        }
        self.check(size, &migration_history::hex_lower(&hash.finalize()))?;
        file.rewind()
    }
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
    let id = owned(&req.container)?;
    println!(
        "{}",
        stage(&id, installer::archive(&req.requested, &req.recovery)?)?
    );
    Ok(())
}

fn stage(id: &str, (tar, report): (Vec<u8>, Value)) -> io::Result<Value> {
    if report["installerFiles"] != 0 {
        let share = docker(&["exec", id, "pg_config", "--sharedir"], vec![], 4096)?;
        let dest = container::destination(share.trim_end_matches(['\r', '\n']))?;
        docker(&["cp", "-", &format!("{id}:{dest}")], tar, 4096)?;
    }
    Ok(report)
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

fn psql(id: &str, user: &str, db: &str, query: Vec<u8>) -> io::Result<String> {
    docker(
        &[
            "exec",
            "-i",
            id,
            "psql",
            "-U",
            user,
            "-d",
            db,
            "-X",
            "-qAt",
            "-v",
            "ON_ERROR_STOP=1",
            "-f",
            "-",
        ],
        query,
        LIMIT,
    )
}

fn restore_dump(id: &str, operator: &str, db: &str, file: File) -> io::Result<()> {
    let mut command = Command::new("docker");
    command.args([
        "exec",
        "-i",
        id,
        "pg_restore",
        "-U",
        operator,
        "--role",
        "supabase_admin",
        "--dbname",
        db,
        "--clean",
        "--if-exists",
        "--single-transaction",
        "--exit-on-error",
        "--no-password",
    ]);
    bounded_command::stream(command, file, Duration::from_secs(1800), 4096)?;
    Ok(())
}

fn load(req: &Restore) -> io::Result<Catalog> {
    let bytes = crate::private_file::text(&req.temporary.join("catalog.json"), 128 << 20)
        .map_err(|_| invalid())?;
    if migration_history::sha256(bytes.as_bytes()) != req.catalog_digest {
        return Err(invalid());
    }
    let catalog: Catalog = serde_json::from_str(&bytes).map_err(|_| invalid())?;
    if catalog.format != "luminovia-complete-backup-v1"
        || catalog.databases.is_empty()
        || catalog.databases.len() > 1000
        || catalog.parts.len() != catalog.databases.len() + 2
        || !catalog.parts.contains_key("files.tar.gz.age")
    {
        return Err(invalid());
    }
    Ok(catalog)
}

pub(crate) fn restore() -> io::Result<()> {
    let req: Restore = request()?;
    let sql = summary::render();
    if migration_history::sha256(sql.as_bytes()) != req.summary_digest {
        return Err(invalid());
    }
    let catalog = load(&req)?;
    let owner = container::owned_name(&req.container).ok_or_else(invalid)?;
    let operator = format!("portal_restore_{}", owner.replace('-', ""));
    let id = owned(&req.container)?;
    let admin = |query: Vec<u8>| psql(&id, &operator, "postgres", query);
    let existing = admin(database_restore::databases().into_bytes())?;
    let plans = database_restore::plans(&existing, &catalog.databases)?;
    let globals = crate::private_file::text(&req.temporary.join("globals.sql"), 8 << 20)
        .map_err(|_| invalid())?;
    catalog
        .parts
        .get("globals.sql.age")
        .ok_or_else(invalid)?
        .check(
            globals.len() as u64,
            &migration_history::sha256(globals.as_bytes()),
        )?;
    let replay = globals::prepare(&globals)?;
    let mut requested = BTreeMap::new();
    let mut files = Vec::new();
    for (index, source) in catalog.databases.iter().enumerate() {
        let part = format!("database-{index:03}.dump.age");
        if source.part != part {
            return Err(invalid());
        }
        let mut file = dumps::open(&req.temporary, &part)?;
        catalog
            .parts
            .get(&part)
            .ok_or_else(invalid)?
            .check_dump(&mut file)?;
        files.push(file);
        for (name, value) in source.summary["extensions"]
            .as_object()
            .ok_or_else(invalid)?
        {
            let version = value.as_str().ok_or_else(invalid)?;
            if requested
                .insert(name.clone(), version.to_owned())
                .is_some_and(|prior| prior != version)
            {
                return Err(invalid());
            }
        }
    }
    let recovery = match catalog.extensions {
        Some(value) => value,
        None => installer::reviewed()?,
    };
    let archive = installer::archive(&requested, &recovery)?;
    if owned(&req.container)? != id {
        return Err(invalid());
    }
    let report = stage(&id, archive)?;
    admin(replay)?;
    let count = plans.len();
    for ((source, plan), file) in catalog.databases.into_iter().zip(plans).zip(files) {
        let expected = source.summary;
        let db = &source.name;
        admin(plan.prepare.into_bytes())?;
        restore_dump(&id, &operator, db, file)?;
        admin(plan.finish.into_bytes())?;
        reconcile(expected, sql.clone(), |query| {
            psql(&id, "supabase_admin", db, query.into_bytes())
        })?;
    }
    let actual = Zeroizing::new(docker(
        &[
            "exec",
            &id,
            "pg_dumpall",
            "-U",
            &operator,
            "--globals-only",
            "--no-password",
        ],
        vec![],
        8 << 20,
    )?);
    globals::compare(&globals, &actual, &operator)?;
    if owned(&req.container)? != id {
        return Err(invalid());
    }
    println!(
        "{}",
        serde_json::json!({"databases":count,"extensionRecovery":report,"status":"verified"})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dump_integrity_is_checked_before_replay_and_descriptor_rewound() {
        use std::io::Write;
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(b"PGDMP-sample").unwrap();
        file.rewind().unwrap();
        let part = Part {
            plaintext_bytes: 12,
            plaintext_sha256: migration_history::sha256(b"PGDMP-sample"),
        };
        part.check_dump(&mut file).unwrap();
        assert_eq!(file.stream_position().unwrap(), 0);
        file.write_all(b"PGDMP-change").unwrap();
        file.rewind().unwrap();
        assert!(part.check_dump(&mut file).is_err());
        file.set_len(6).unwrap();
        file.rewind().unwrap();
        assert!(part.check_dump(&mut file).is_err());
    }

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
