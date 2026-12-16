//! Offline Academy update, bound to the signed release and dedicated runtime.
use crate::{
    academy_compose, academy_dao as dao, academy_operator, academy_release,
    academy_session::Session, academy_target, journal_dao, replay, runtime::journal,
};
use migration_history::History;
use serde_json::{Value, json};
use std::{
    io::{self, Error},
    path::Path,
    process::Command,
};

fn invalid() -> Error {
    Error::other("academy_migration_target")
}

fn guard(session: &mut Session, id: &str, edition: &str) -> io::Result<()> {
    session.query(&dao::lock())?;
    let relations: Value = serde_json::from_str(&session.query(&dao::relations())?)?;
    let has = |key: &str| relations[key].as_bool().ok_or_else(invalid);
    for key in [
        "auth.users",
        "storage.objects",
        "storage.buckets",
        "realtime",
    ] {
        if !has(key)? {
            return Err(Error::other(
                "Native Auth, Storage and Realtime are not ready",
            ));
        }
    }
    if has("private.installation_identity")? {
        let rows: Vec<Value> = serde_json::from_str(&session.query(&dao::identity())?)?;
        let [row] = rows.as_slice() else {
            return Err(invalid());
        };
        if row["edition"] != "internal" {
            if row["installation_id"] != id || row["edition"] != edition {
                return Err(Error::other(
                    "The dedicated database identity does not match the signed target",
                ));
            }
            return Ok(());
        }
    }
    for key in dao::PROTECTED {
        if has(key)? && session.query(&dao::populated(key).ok_or_else(invalid)?)? != "false" {
            return Err(Error::other(
                "A populated internal database cannot be migrated as a dedicated academy",
            ));
        }
    }
    Ok(())
}

fn prepare(history: &History) -> io::Result<Vec<String>> {
    // Reject malformed sources before connecting or applying the first file.
    let mut scripts = Vec::with_capacity(history.count());
    for (filename, source) in history.academy_sources() {
        let invalid_source = || Error::other("academy_migration_source");
        if source
            .lines()
            .any(|line| line.trim_start().starts_with('\\'))
            || source.contains(&format!("$academy_{}$", &filename[..14]))
        {
            return Err(invalid_source());
        }
        scripts.push(replay::render(filename, source, 240_000).map_err(|_| invalid_source())?);
    }
    Ok(scripts)
}

fn apply(history: &History, id: &str, edition: &str, command: &mut Command) -> io::Result<Value> {
    let scripts = prepare(history)?;
    command.args([
        "-X",
        "-qAt",
        "-v",
        "ON_ERROR_STOP=1",
        "-v",
        "VERBOSITY=verbose",
        "-f",
        "-",
    ]);
    let mut session = Session::start(command)?;
    guard(&mut session, id, edition)?;
    session.query(&journal_dao::bootstrap())?;
    let verify = |session: &mut Session, complete| {
        let rows = session.query(&journal_dao::render())?;
        journal::verify_academy(history, &rows, complete).map_err(|_| {
            Error::other("The migration ledger is not an exact prefix of this release")
        })
    };
    let count = verify(&mut session, false)?;
    for script in scripts.into_iter().skip(count) {
        session.apply(&script)?;
    }
    let count = verify(&mut session, true)?;
    session.query("NOTIFY pgrst, 'reload schema';")?;
    session.finish()?;
    Ok(json!({"migration_count":count,"last_version":history.academy_inventory()["last_version"]}))
}

fn lower_hex(value: &str, n: usize) -> bool {
    value.len() == n
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn fixture(container: &str, database: &str) -> io::Result<Command> {
    let base = "supabase_db_luminovia-portal";
    if !(container == base
        || container == format!("{base}-test")
        || container
            .strip_prefix(&format!("{base}-test-"))
            .is_some_and(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            }))
        || !["academy_migration_", "academy_upgrade_retention_"]
            .iter()
            .any(|prefix| {
                database
                    .strip_prefix(prefix)
                    .is_some_and(|s| lower_hex(s, 32))
            })
    {
        return Err(invalid());
    }
    let mut command = Command::new("docker");
    command.args([
        "exec", "-i", container, "psql", "-U", "postgres", "-d", database,
    ]);
    Ok(command)
}

pub(crate) fn run(args: &[std::ffi::OsString]) -> io::Result<()> {
    let args = args
        .iter()
        .map(|arg| arg.to_str().ok_or_else(invalid))
        .collect::<io::Result<Vec<_>>>()?;
    let [mode, root, id, edition, rest @ ..] = args.as_slice() else {
        return Err(invalid());
    };
    if !matches!(*edition, "customer-self-hosted" | "customer-managed")
        || !id.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        || !lower_hex(&id.replace('-', ""), 32)
    {
        return Err(invalid());
    }
    let root = Path::new(root);
    let (history, mut command) = match (*mode, rest) {
        ("academy-fixture", [container, db]) => {
            let mut command = fixture(container, db)?;
            command
                .env_clear()
                .env("PATH", std::env::var_os("PATH").ok_or_else(invalid)?);
            (History::from_checkout(root)?, command)
        }
        ("academy-upgrade", [runtime, commit, licence, key]) => {
            let runtime = Path::new(runtime);
            if !root.is_absolute()
                || root.canonicalize()? != root
                || !runtime.is_absolute()
                || std::env::var_os("PORTAL_RUST_STORAGE_ONLY").is_some_and(|v| v != "0")
                || std::env::var_os("PGSERVICE").is_some()
                || (std::env::var_os("PGHOST").is_some()
                    && std::env::var_os("PGDATABASE").is_some())
            {
                return Err(invalid());
            }
            academy_release::check(root, commit)?;
            let expected = json!({"installation_id":id,"edition":edition,"release_commit":commit});
            academy_operator::verify(Path::new(licence), Path::new(key), &expected)?;
            let facts = academy_target::facts(runtime, &expected)?;
            let project = academy_operator::project(&facts)?;
            if project != format!("academy-{}", id.replace('-', "")) {
                return Err(invalid());
            }
            let history = migration_history::sources::release_history(commit)
                .map_err(|_| Error::other("academy_migration_release_history"))?;
            // No SQL bytes are loaded from the working directory. Recheck
            // the remaining filesystem inputs before invoking Compose.
            academy_release::check(root, commit)?;
            if academy_target::facts(runtime, &expected)? != facts {
                return Err(invalid());
            }
            let native_mail = facts["native_mail"].as_bool().ok_or_else(invalid)?;
            let command = academy_compose::checked_command(root, runtime, &project, native_mail)?;
            (history, command)
        }
        _ => return Err(invalid()),
    };
    println!("{}", apply(&history, id, edition, &mut command)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prepare_all_release_sources() -> io::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let history = History::from_checkout(&root)?;
        assert_eq!(prepare(&history)?.len(), history.count());
        assert!(history.count() >= 784);
        Ok(())
    }

    #[test]
    fn restrict_fixture_databases() {
        let db = format!("academy_migration_{}", "f".repeat(32));
        assert!(fixture("supabase_db_luminovia-portal-test-a", &db).is_ok());
        assert!(fixture("supabase_db_luminovia-portal", "postgres").is_err());
        assert!(fixture("unrelated", &db).is_err());
    }
}
