//! Disposable PostgreSQL database lifecycle helper for `luminovia-ops` commands.
//! Mirrors `scripts/testing/database.mjs` using async `tokio::process::Command`
//! against `docker exec -i <container> psql`.

use std::collections::BTreeMap;
use std::future::Future;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::time::Duration;

use flate2::read::GzDecoder;
use luminovia_backend::hex::{is_lower_hex, sha256_hex};
use luminovia_backend::identifiers::random_uuid_v4;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::time::timeout;

use super::local_ops::clean_environment;

const MIGRATION_LOCK_KEY_1: i32 = 1_129_740_097;
const MIGRATION_LOCK_KEY_2: i32 = 2048;
const MIGRATION_REPLAY_TIMEOUT: Duration = Duration::from_secs(600);

const CHECKOUT_PAYLOAD_SHA256: &str =
    "d4d4ad2f3864f30503f37fcf3b2bb615d13424711d578f2344da18103c4fdea3";
const CHECKOUT_PREFIX_COUNT: usize = 784;
const CHECKOUT_PREFIX_LAST: &str = "20261213161000";
const CHECKOUT_MAX_GZIP: usize = 4 << 20;
const CHECKOUT_MAX_PAYLOAD: usize = 10 << 20;
const MAX_FILES: usize = 4096;
const MIGRATION_HEADER: &str = "luminovia-migrations-v1\nversion\tfilename\tsize\tsha256\n";

pub fn repo_root() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir()
        && (cwd.join("supabase/config.toml").is_file()
            || cwd.join("supabase/migration-history.gz").is_file())
    {
        return cwd;
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(parent) = manifest_dir.parent()
        && (parent.join("supabase/config.toml").is_file()
            || parent.join("supabase/migration-history.gz").is_file())
    {
        return parent.to_path_buf();
    }
    std::env::current_dir().unwrap_or(manifest_dir)
}

pub fn quote_sql(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub fn validate_container(container: &str) -> Result<(), String> {
    let valid = container
        .strip_prefix("supabase_db_luminovia-portal")
        .is_some_and(|rest| {
            rest.is_empty()
                || rest.strip_prefix("-test").is_some_and(|suffix| {
                    suffix.is_empty()
                        || suffix.strip_prefix('-').is_some_and(|tag| {
                            !tag.is_empty()
                                && tag
                                    .bytes()
                                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                        })
                })
        });
    if !valid {
        return Err("Only the named local portal database container is permitted.".to_owned());
    }
    Ok(())
}

fn validate_owned_template(value: &str) -> Result<&str, String> {
    let valid = value
        .strip_prefix("portal_test_template_")
        .is_some_and(|hex| is_lower_hex(hex, 8));
    if !valid {
        return Err("Only this run's random isolated SQL template is permitted.".to_owned());
    }
    Ok(value)
}

fn validate_prefix(prefix: &str) -> Result<(), String> {
    if prefix.is_empty() || !prefix.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
        return Err("Safe test database prefix required".to_owned());
    }
    Ok(())
}

fn load_migrations(root: &Path) -> Result<BTreeMap<String, String>, String> {
    let archive_path = root.join("supabase/migration-history.gz");
    let loose_dir = root.join("supabase/migrations");
    let mut entries = BTreeMap::new();

    if archive_path.is_file() {
        let compressed = std::fs::read(&archive_path).map_err(|e| e.to_string())?;
        if compressed.len() > CHECKOUT_MAX_GZIP {
            return Err("Migration archive exceeds size bound".to_owned());
        }
        let mut decoder = GzDecoder::new(compressed.as_slice());
        let mut raw = Vec::new();
        decoder
            .by_ref()
            .take(CHECKOUT_MAX_PAYLOAD as u64 + 1)
            .read_to_end(&mut raw)
            .map_err(|e| e.to_string())?;
        if raw.len() > CHECKOUT_MAX_PAYLOAD || !decoder.into_inner().is_empty() {
            return Err("Invalid compressed migration archive".to_owned());
        }
        if sha256_hex(&raw) != CHECKOUT_PAYLOAD_SHA256 {
            return Err("Migration history payload digest mismatch".to_owned());
        }
        let sep = raw
            .windows(2)
            .position(|w| w == b"\n\n")
            .ok_or_else(|| "Missing migration manifest separator".to_owned())?;
        let manifest = std::str::from_utf8(&raw[..=sep])
            .map_err(|_| "Non-UTF-8 migration manifest".to_owned())?
            .strip_prefix(MIGRATION_HEADER)
            .ok_or_else(|| "Unexpected migration manifest header".to_owned())?;
        let mut payload = &raw[sep + 2..];
        let mut last_ver = String::new();
        for row in manifest.split_terminator('\n') {
            let parts: Vec<&str> = row.split('\t').collect();
            if parts.len() != 4 {
                return Err("Malformed migration manifest row".to_owned());
            }
            let (ver, name, len_s, hash) = (parts[0], parts[1], parts[2], parts[3]);
            let size: usize = len_s
                .parse()
                .map_err(|_| "Invalid migration size".to_owned())?;
            if size > payload.len() {
                return Err("Truncated migration payload".to_owned());
            }
            let (sql_bytes, rest) = payload.split_at(size);
            payload = rest;
            if sha256_hex(sql_bytes) != hash {
                return Err(format!("Migration hash mismatch for {name}"));
            }
            last_ver = ver.to_owned();
            let text = String::from_utf8(sql_bytes.to_vec())
                .map_err(|_| format!("Non-UTF-8 migration {name}"))?;
            entries.insert(name.to_owned(), text);
        }
        if !payload.is_empty()
            || entries.len() != CHECKOUT_PREFIX_COUNT
            || last_ver != CHECKOUT_PREFIX_LAST
        {
            return Err("Incomplete migration archive prefix".to_owned());
        }
    }

    if loose_dir.is_dir() {
        let mut files: Vec<_> = std::fs::read_dir(&loose_dir)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .collect();
        files.sort_by_key(|e| e.file_name());
        for entry in files {
            if entries.len() >= MAX_FILES {
                return Err("Too many migration files".to_owned());
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "Non-UTF-8 migration filename".to_owned())?;
            if !name.ends_with(".sql") {
                continue;
            }
            let text = std::fs::read_to_string(entry.path()).map_err(|e| e.to_string())?;
            entries.insert(name, text);
        }
    }
    if entries.is_empty() {
        return Err("No migration files found".to_owned());
    }
    Ok(entries)
}

pub fn migration_source_inventory(root: &Path) -> Result<(usize, String, String), String> {
    let entries = load_migrations(root)?;
    let count = entries.len();
    let latest_version = entries
        .keys()
        .next_back()
        .and_then(|n| n.get(..14))
        .ok_or_else(|| "Missing latest migration version".to_owned())?
        .to_owned();
    let rows: Vec<String> = entries
        .iter()
        .map(|(name, sql)| {
            format!(
                r#"{{"version":"{}","sha256":"{}"}}"#,
                &name[..14],
                sha256_hex(sql.as_bytes())
            )
        })
        .collect();
    let fingerprint = sha256_hex(format!("[{}]", rows.join(",")).as_bytes());
    Ok((count, latest_version, fingerprint))
}

async fn psql_exec_with_timeout(
    container: &str,
    database: &str,
    sql_input: &str,
    wait: Duration,
) -> Result<String, String> {
    let mut env = clean_environment();
    env.retain(|(k, _)| k != "DOCKER_CONTEXT");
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
        .env_clear()
        .envs(env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn docker psql: {e}"))?;

    let mut stdin_err = None;
    if let Some(mut stdin) = child.stdin.take()
        && let Err(e) = stdin.write_all(sql_input.as_bytes()).await
        && e.kind() != std::io::ErrorKind::BrokenPipe
    {
        stdin_err = Some(format!("failed to write psql stdin: {e}"));
    }
    let output = timeout(wait, child.wait_with_output())
        .await
        .map_err(|_| "psql command timed out".to_owned())?
        .map_err(|e| format!("psql failed: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if !output.status.success() {
        return Err(if stderr.is_empty() { stdout } else { stderr });
    }
    if let Some(err) = stdin_err {
        return Err(err);
    }
    Ok(stdout)
}

async fn psql_exec(container: &str, database: &str, sql_input: &str) -> Result<String, String> {
    psql_exec_with_timeout(container, database, sql_input, Duration::from_secs(120)).await
}

async fn with_migration_replay_lock<T, F, Fut>(container: &str, run: F) -> Result<T, String>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<T, String>>,
{
    validate_container(container)?;
    let mut env = clean_environment();
    env.retain(|(k, _)| k != "DOCKER_CONTEXT");
    let mut child = Command::new("docker")
        .args([
            "exec",
            "-i",
            container,
            "psql",
            "-U",
            "postgres",
            "-d",
            "postgres",
            "-X",
            "-qAt",
            "-v",
            "ON_ERROR_STOP=1",
        ])
        .env_clear()
        .envs(env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("failed to spawn migration lock psql: {e}"))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Failed to open migration lock stdin".to_owned())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to open migration lock stdout".to_owned())?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Failed to open migration lock stderr".to_owned())?;

    let mut reader = BufReader::new(stdout).lines();
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });

    stdin
        .write_all(
            format!(
                "select pg_catalog.pg_advisory_lock({MIGRATION_LOCK_KEY_1},{MIGRATION_LOCK_KEY_2}) is null;\n"
            )
            .as_bytes(),
        )
        .await
        .map_err(|e| format!("failed to write migration lock sql: {e}"))?;
    stdin
        .flush()
        .await
        .map_err(|e| format!("failed to flush migration lock sql: {e}"))?;

    let acquired = loop {
        match reader.next_line().await.map_err(|e| e.to_string())? {
            Some(line) if line == "t" || line == "f" => break true,
            Some(_) => {}
            None => break false,
        }
    };
    if !acquired {
        let _ = child.wait().await;
        let err_text = stderr_task.await.unwrap_or_default();
        return Err(if err_text.trim().is_empty() {
            "Migration lock closed early".to_owned()
        } else {
            err_text.trim().to_owned()
        });
    }

    let run_res = run().await;

    let mut release_err: Option<String> = None;
    let alive = child.try_wait().map_err(|e| e.to_string())?.is_none();
    if !alive {
        release_err = Some("Migration lock was lost during replay".to_owned());
    } else {
        let unlock_cmd = format!(
            "select pg_catalog.pg_advisory_unlock({MIGRATION_LOCK_KEY_1},{MIGRATION_LOCK_KEY_2});\n\\q\n"
        );
        if let Err(err) = stdin.write_all(unlock_cmd.as_bytes()).await {
            release_err = Some(err.to_string());
        } else {
            let _ = stdin.shutdown().await;
            let mut released = false;
            while let Ok(Some(line)) = reader.next_line().await {
                if line == "t" {
                    released = true;
                }
            }
            let status = child.wait().await.map_err(|e| e.to_string())?;
            let err_text = stderr_task.await.unwrap_or_default();
            if !status.success() || !released {
                release_err = Some(if err_text.trim().is_empty() {
                    "Migration lock ended without confirming release".to_owned()
                } else {
                    err_text.trim().to_owned()
                });
            }
        }
    }

    let value = run_res?;
    if let Some(err) = release_err {
        return Err(err);
    }
    Ok(value)
}

/// Replays the checked-in migration set once into a uniquely owned disposable template database.
pub async fn prepare_test_database_template(
    container: &str,
    template: &str,
) -> Result<String, String> {
    let name = validate_owned_template(template)?;
    validate_container(container)?;
    let init_res = async {
        psql_exec(
            container,
            "postgres",
            &format!("create database {name} template template0 encoding 'UTF8' lc_ctype 'C.UTF-8';"),
        )
        .await?;
        psql_exec(
            container,
            name,
            "create schema if not exists auth;
             create schema if not exists extensions;
             create table if not exists auth.users(id uuid primary key,email text,email_confirmed_at timestamptz,created_at timestamptz default clock_timestamp());
             create table if not exists auth.audit_log_entries(instance_id uuid,id uuid primary key,payload json,created_at timestamptz,ip_address varchar(64) not null default '');
             create or replace function auth.uid() returns uuid language sql stable as $$
               select (nullif(current_setting('request.jwt.claims', true), '')::jsonb->>'sub')::uuid
             $$;
             create or replace function auth.jwt() returns jsonb language sql stable as $$
               select coalesce(nullif(current_setting('request.jwt.claims', true), '')::jsonb, '{}'::jsonb)
             $$;
             grant usage on schema auth to authenticated,anon,service_role;
             grant execute on all functions in schema auth to authenticated,anon,service_role;",
        )
        .await?;
        let migrations = load_migrations(&repo_root())?;
        let mut script = String::new();
        for (idx, (_, sql)) in migrations.into_iter().enumerate() {
            if idx > 0 {
                script.push_str("\n\\connect -\n");
            }
            script.push_str(&sql);
            script.push_str("\n;\n");
        }
        with_migration_replay_lock(container, || async {
            psql_exec_with_timeout(container, name, &script, MIGRATION_REPLAY_TIMEOUT).await?;
            Ok(())
        })
        .await?;
        Ok::<(), String>(())
    }
    .await;
    if let Err(err) = init_res {
        let _ = psql_exec(
            container,
            "postgres",
            &format!("drop database if exists {name} with (force);"),
        )
        .await;
        return Err(err);
    }
    Ok(name.to_owned())
}

/// Drops an owned template database inside the isolated test container.
pub async fn drop_test_database_template(container: &str, template: &str) -> Result<(), String> {
    let name = validate_owned_template(template)?;
    validate_container(container)?;
    psql_exec(
        container,
        "postgres",
        &format!("drop database if exists {name} with (force);"),
    )
    .await?;
    Ok(())
}

/// CLI entrypoint for `--prepare-database-template [--drop]`.
pub async fn run_prepare_database_template(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --prepare-database-template [--drop]");
        return ExitCode::SUCCESS;
    }
    match run_prepare_database_template_impl(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn run_prepare_database_template_impl(args: &[String]) -> Result<(), String> {
    if std::env::var("PORTAL_TEST_MODE").ok().as_deref() != Some("1") {
        return Err("SQL template mutations require the isolated portal test mode.".to_owned());
    }
    let container = std::env::var("PORTAL_DB_CONTAINER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            "The owned database container and random template name are required.".to_owned()
        })?;
    let template = std::env::var("PORTAL_TEST_DB_TEMPLATE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            "The owned database container and random template name are required.".to_owned()
        })?;
    match args {
        [] => {
            let name = prepare_test_database_template(&container, &template).await?;
            println!("{name}");
            Ok(())
        }
        [flag] if flag == "--drop" => {
            drop_test_database_template(&container, &template).await?;
            println!("PASS owned SQL fixture template removed.");
            Ok(())
        }
        _ => Err("Use no arguments to prepare, or --drop to clean up.".to_owned()),
    }
}

pub struct OpsDatabase {
    container: String,
    database: String,
}

impl OpsDatabase {
    pub async fn sql(&self, query: &str) -> Result<String, String> {
        psql_exec(&self.container, &self.database, query).await
    }

    pub async fn sql_json(&self, query: &str) -> Result<Value, String> {
        let raw = self.sql(query).await?;
        serde_json::from_str(&raw).map_err(|e| format!("invalid JSON from psql: {e}"))
    }
}

pub async fn with_disposable_database<F, Fut, T>(prefix: &str, f: F) -> Result<T, String>
where
    F: FnOnce(OpsDatabase) -> Fut,
    Fut: Future<Output = Result<T, String>>,
{
    validate_prefix(prefix)?;
    let container = std::env::var("PORTAL_DB_CONTAINER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "supabase_db_luminovia-portal".to_owned());
    validate_container(&container)?;

    let uuid = random_uuid_v4()
        .map_err(|e| format!("uuid generation failed: {e}"))?
        .replace('-', "");
    let short_prefix = &prefix[..prefix.len().min(30)];
    let database = format!("{short_prefix}_{uuid}");

    let template = std::env::var("PORTAL_TEST_DB_TEMPLATE")
        .ok()
        .filter(|s| !s.trim().is_empty());
    if let Some(ref tpl) = template {
        let tpl = validate_owned_template(tpl)?;
        psql_exec(
            &container,
            "postgres",
            &format!("create database {database} template {tpl};"),
        )
        .await?;
    } else {
        psql_exec(
            &container,
            "postgres",
            &format!("create database {database};"),
        )
        .await?;
        let init_res = async {
            psql_exec(
                &container,
                &database,
                "create schema if not exists auth;
                 create or replace function auth.uid() returns uuid language sql stable as $$
                   select nullif(current_setting('request.jwt.claims', true)::jsonb->>'sub', '')::uuid
                 $$;
                 create or replace function auth.jwt() returns jsonb language sql stable as $$
                   select coalesce(nullif(current_setting('request.jwt.claims', true), '')::jsonb, '{}'::jsonb)
                 $$;",
            )
            .await?;
            let migrations = load_migrations(&repo_root())?;
            let mut script = String::new();
            for (idx, (_, sql)) in migrations.into_iter().enumerate() {
                if idx > 0 {
                    script.push_str("\n\\connect -\n");
                }
                script.push_str(&sql);
                script.push_str("\n;\n");
            }
            psql_exec(&container, &database, &script).await?;
            Ok::<(), String>(())
        }
        .await;
        if let Err(err) = init_res {
            let _ = psql_exec(
                &container,
                "postgres",
                &format!("drop database if exists {database} with (force);"),
            )
            .await;
            return Err(err);
        }
    }

    let db = OpsDatabase {
        container: container.clone(),
        database: database.clone(),
    };
    let result = f(db).await;
    let drop_res = psql_exec(
        &container,
        "postgres",
        &format!("drop database if exists {database} with (force);"),
    )
    .await;
    if let Err(drop_err) = drop_res {
        return match result {
            Ok(_) => Err(drop_err),
            Err(err) => Err(format!("{err}; cleanup failed: {drop_err}")),
        };
    }
    result
}
