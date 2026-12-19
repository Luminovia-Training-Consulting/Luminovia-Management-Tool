//! Isolated disposable PostgreSQL database harness mirroring
//! `scripts/testing/database.mjs`.
//!
//! Uses a `sqlx` connection pool when `PORTAL_TEST_DATABASE_URL` or
//! `DATABASE_URL` is configured; otherwise falls back to `docker exec -i
//! <container> psql` with the exact same container name and env contract.

use serde_json::json;
use sqlx::{
    Connection, Either, PgConnection, Row, ValueRef,
    postgres::{PgConnectOptions, PgPool, PgPoolOptions, PgRow},
};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::process::Stdio;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::time::timeout;

use super::util::{
    QaError, collect_utf8, migration_map, migration_names, random_uuid, read_migration_text,
};

const MIGRATION_LOCK_KEY_1: i32 = 1_129_740_097;
const MIGRATION_LOCK_KEY_2: i32 = 2048;
const MIGRATION_TIMEOUT: Duration = Duration::from_secs(120);

/// Quotes one SQL literal; database names and identifiers have separate validation.
pub fn quote_sql(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// Short alias for [`quote_sql`], matching `import { quoteSql as q }` in Node suites.
pub fn q(value: &str) -> String {
    quote_sql(value)
}

fn validate_container(container: &str) -> Result<(), QaError> {
    let valid = if let Some(rest) = container.strip_prefix("supabase_db_luminovia-portal") {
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
    } else {
        false
    };
    if !valid {
        return Err(QaError::new(
            "Only the named local portal database container is permitted.",
        ));
    }
    Ok(())
}

fn validate_template_container(container: &str) -> Result<(), QaError> {
    let valid = container
        .strip_prefix("supabase_db_luminovia-portal-test")
        .is_some_and(|suffix| {
            suffix.is_empty()
                || suffix.strip_prefix('-').is_some_and(|tag| {
                    !tag.is_empty()
                        && tag
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                })
        });
    if !valid {
        return Err(QaError::new(
            "Only an owned isolated portal test database is permitted.",
        ));
    }
    Ok(())
}

fn validate_owned_template(value: &str) -> Result<&str, QaError> {
    let valid = value
        .strip_prefix("portal_test_template_")
        .is_some_and(|hex| {
            hex.len() == 8 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        });
    if !valid {
        return Err(QaError::new(
            "Only this run's random isolated SQL template is permitted.",
        ));
    }
    Ok(value)
}

fn validate_prefix(prefix: &str) -> Result<(), QaError> {
    if prefix.is_empty() || !prefix.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
        return Err(QaError::new("Safe test database prefix required"));
    }
    Ok(())
}

fn validate_migrations_through(version: &str) -> Result<(), QaError> {
    if version.len() != 14 || !version.bytes().all(|b| b.is_ascii_digit()) {
        return Err(QaError::new(
            "A migration ceiling must be an exact 14-digit version.",
        ));
    }
    Ok(())
}

fn validate_fixture_database(database: &str) -> Result<(), QaError> {
    let Some((prefix, hex)) = database.rsplit_once('_') else {
        return Err(QaError::new("An isolated fixture database is required."));
    };
    let prefix_ok = !prefix.is_empty()
        && prefix.len() <= 30
        && prefix.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    let hex_ok = hex.len() == 32 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if !prefix_ok || !hex_ok {
        return Err(QaError::new("An isolated fixture database is required."));
    }
    Ok(())
}

fn extract_sqlstate(stderr: &str) -> Option<String> {
    for line in stderr.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("ERROR:") {
            let after_ws = rest.trim_start();
            let bytes = after_ws.as_bytes();
            if bytes.len() >= 6
                && bytes[5] == b':'
                && bytes[..5]
                    .iter()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            {
                return Some(after_ws[..5].to_owned());
            }
        }
    }
    None
}

fn format_pg_row(row: &PgRow) -> Result<String, QaError> {
    let count = row.columns().len();
    let mut line = String::new();
    for idx in 0..count {
        if idx > 0 {
            line.push('|');
        }
        let val = row.try_get_raw(idx)?;
        if !val.is_null() {
            let text = val
                .as_str()
                .map_err(|err| QaError::new(format!("Decode SQL text column: {err}")))?;
            line.push_str(text);
        }
    }
    Ok(line)
}

#[derive(Clone)]
enum SqlBackend {
    Sqlx {
        base_url: String,
        pools: Arc<Mutex<BTreeMap<String, PgPool>>>,
    },
    DockerPsql {
        container: String,
        verbose: bool,
    },
}

impl SqlBackend {
    fn from_env(container: String, verbose: bool, database_url: Option<String>) -> Self {
        let env_url = database_url
            .or_else(|| std::env::var("PORTAL_TEST_DATABASE_URL").ok())
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|s| !s.trim().is_empty());
        match env_url {
            Some(base_url) => Self::Sqlx {
                base_url,
                pools: Arc::new(Mutex::new(BTreeMap::new())),
            },
            None => Self::DockerPsql { container, verbose },
        }
    }

    async fn pool_for(&self, database: &str) -> Result<PgPool, QaError> {
        let Self::Sqlx { base_url, pools } = self else {
            return Err(QaError::new("pool_for called on docker backend"));
        };
        {
            let guard = pools.lock().await;
            if let Some(existing) = guard.get(database) {
                return Ok(existing.clone());
            }
        }
        let opts = PgConnectOptions::from_str(base_url)?.database(database);
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .acquire_timeout(Duration::from_secs(30))
            .connect_with(opts)
            .await?;
        let mut guard = pools.lock().await;
        let entry = guard
            .entry(database.to_owned())
            .or_insert_with(|| pool.clone());
        Ok(entry.clone())
    }

    async fn close_pool(&self, database: &str) {
        let Self::Sqlx { pools, .. } = self else {
            return;
        };
        let removed = {
            let mut guard = pools.lock().await;
            guard.remove(database)
        };
        if let Some(pool) = removed {
            pool.close().await;
        }
    }

    async fn close_all_pools(&self) {
        let Self::Sqlx { pools, .. } = self else {
            return;
        };
        let drained = {
            let mut guard = pools.lock().await;
            std::mem::take(&mut *guard)
        };
        for (_, pool) in drained {
            pool.close().await;
        }
    }

    async fn execute(&self, database: &str, text: &str) -> Result<String, QaError> {
        match self {
            Self::Sqlx { .. } => {
                let pool = self.pool_for(database).await?;
                let mut conn = pool.acquire().await?;
                let res = execute_raw_sql_on(&mut conn, text).await;
                let rollback = timeout(
                    Duration::from_secs(5),
                    execute_raw_sql_on(&mut conn, "rollback;"),
                )
                .await;
                let cleanup = if matches!(rollback, Ok(Ok(_))) {
                    timeout(
                        Duration::from_secs(5),
                        execute_raw_sql_on(
                            &mut conn,
                            "reset session authorization; reset role; reset all;",
                        ),
                    )
                    .await
                } else {
                    rollback
                };
                if !matches!(cleanup, Ok(Ok(_))) {
                    let _ = conn.detach().close().await;
                }
                res
            }
            Self::DockerPsql { container, verbose } => {
                run_docker_psql(container, database, text, *verbose).await
            }
        }
    }
}

async fn execute_raw_sql_on(conn: &mut PgConnection, text: &str) -> Result<String, QaError> {
    let mut lines = Vec::new();
    let result: Result<(), sqlx::Error> = async {
        let mut stream = sqlx::raw_sql(sqlx::AssertSqlSafe(text.to_owned())).fetch_many(conn);
        while let Some(item) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            match item? {
                Either::Left(_) => {}
                Either::Right(row) => match format_pg_row(&row) {
                    Ok(line) => lines.push(line),
                    Err(e) => {
                        return Err(sqlx::Error::Protocol(e.to_string()));
                    }
                },
            }
        }
        Ok(())
    }
    .await;
    result?;
    Ok(lines.join("\n").trim().to_owned())
}

async fn run_docker_psql(
    container: &str,
    database: &str,
    text: &str,
    verbose: bool,
) -> Result<String, QaError> {
    validate_container(container)?;
    let mut args = vec![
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
    ];
    if verbose {
        args.push("-v");
        args.push("VERBOSITY=verbose");
    }
    let mut child = Command::new("docker")
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| QaError::new("Failed to open psql stdin"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| QaError::new("Failed to open psql stdout"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| QaError::new("Failed to open psql stderr"))?;

    let payload = text.as_bytes().to_vec();
    let write_fut = async move {
        stdin.write_all(&payload).await?;
        stdin.shutdown().await?;
        Ok::<(), QaError>(())
    };
    let (write_res, out_res, err_res, status_res) = tokio::join!(
        write_fut,
        collect_utf8(stdout),
        collect_utf8(stderr),
        child.wait(),
    );
    let status = status_res?;
    let out = out_res?;
    let err = err_res?;
    if !status.success() {
        let msg = if !err.trim().is_empty() {
            err
        } else if !out.trim().is_empty() {
            out
        } else {
            format!("psql exited with status {}", status.code().unwrap_or(-1))
        };
        let code = extract_sqlstate(&msg);
        return Err(QaError::sql(code, msg));
    }
    write_res?;
    Ok(out.trim().to_owned())
}

/// Executes raw SQL directly against a `sqlx` PostgreSQL URL and target database.
pub async fn execute_url_sql(
    database_url: &str,
    database: &str,
    text: &str,
) -> Result<String, QaError> {
    let opts = PgConnectOptions::from_str(database_url)?.database(database);
    let mut conn = PgConnection::connect_with(&opts).await?;
    let res = execute_raw_sql_on(&mut conn, text).await;
    let _ = conn.close().await;
    res
}

/// Runs `psql` via `docker exec` against the specified container and database,
/// mirroring `containerSql` in `scripts/testing/database.mjs`.
pub async fn container_sql(
    container: &str,
    database: &str,
    text: &str,
    verbose: bool,
) -> Result<String, QaError> {
    run_docker_psql(container, database, text, verbose).await
}

/// Acquires the PostgreSQL cluster-wide migration replay advisory lock
/// `(1129740097, 2048)` around `run`, mirroring `withMigrationReplayLock`.
pub async fn with_migration_replay_lock<T, F, Fut>(
    container: &str,
    database_url: Option<&str>,
    run: F,
) -> Result<T, QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<T, QaError>>,
{
    let effective_url = database_url
        .map(str::to_owned)
        .or_else(|| std::env::var("PORTAL_TEST_DATABASE_URL").ok())
        .or_else(|| std::env::var("DATABASE_URL").ok())
        .filter(|s| !s.trim().is_empty());

    if let Some(url) = effective_url {
        let opts = PgConnectOptions::from_str(&url)?.database("postgres");
        let mut lock_conn = PgConnection::connect_with(&opts).await?;
        let lock_sql = format!(
            "select pg_catalog.pg_advisory_lock({MIGRATION_LOCK_KEY_1},{MIGRATION_LOCK_KEY_2}) is null"
        );
        execute_raw_sql_on(&mut lock_conn, &lock_sql).await?;
        let result = run().await;
        let unlock_sql = format!(
            "select pg_catalog.pg_advisory_unlock({MIGRATION_LOCK_KEY_1},{MIGRATION_LOCK_KEY_2})"
        );
        let unlock_res = execute_raw_sql_on(&mut lock_conn, &unlock_sql).await;
        let _ = lock_conn.close().await;
        let value = result?;
        unlock_res?;
        return Ok(value);
    }

    validate_container(container)?;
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
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| QaError::new("Failed to open migration lock stdin"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| QaError::new("Failed to open migration lock stdout"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| QaError::new("Failed to open migration lock stderr"))?;

    let mut reader = BufReader::new(stdout).lines();
    let stderr_task = tokio::spawn(collect_utf8(stderr));

    stdin
        .write_all(
            format!(
                "select pg_catalog.pg_advisory_lock({MIGRATION_LOCK_KEY_1},{MIGRATION_LOCK_KEY_2}) is null;\n"
            )
            .as_bytes(),
        )
        .await?;
    stdin.flush().await?;

    let acquired = loop {
        match reader.next_line().await? {
            Some(line) if line == "t" || line == "f" => break true,
            Some(_) => {}
            None => break false,
        }
    };
    if !acquired {
        let _ = child.wait().await;
        let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
        return Err(QaError::new(if err_text.trim().is_empty() {
            "Migration lock closed early".to_owned()
        } else {
            err_text
        }));
    }

    let run_res = run().await;

    let mut release_err: Option<QaError> = None;
    let alive = child.try_wait()?.is_none();
    if !alive {
        release_err = Some(QaError::new("Migration lock was lost during replay"));
    } else {
        let unlock_cmd = format!(
            "select pg_catalog.pg_advisory_unlock({MIGRATION_LOCK_KEY_1},{MIGRATION_LOCK_KEY_2});\n\\q\n"
        );
        if let Err(err) = stdin.write_all(unlock_cmd.as_bytes()).await {
            release_err = Some(QaError::from(err));
        } else {
            let _ = stdin.shutdown().await;
            let mut released = false;
            while let Ok(Some(line)) = reader.next_line().await {
                if line == "t" {
                    released = true;
                }
            }
            let status = child.wait().await?;
            let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
            if !status.success() || !released {
                release_err = Some(QaError::new(if err_text.trim().is_empty() {
                    "Migration lock ended without confirming release".to_owned()
                } else {
                    err_text
                }));
            }
        }
    }

    let value = run_res?;
    if let Some(err) = release_err {
        return Err(err);
    }
    Ok(value)
}

/// Callback invoked right before a named migration boundary during [`replay_fixture_history`].
pub type FixtureSetupFn<'a> =
    Box<dyn FnOnce() -> Pin<Box<dyn Future<Output = Result<(), QaError>> + Send>> + Send + 'a>;

async fn replay_migrations_list<'a>(
    container: &str,
    database: &str,
    database_url: Option<&str>,
    files: &[(String, String)],
    before: Option<&str>,
    mut setup: Option<FixtureSetupFn<'a>>,
) -> Result<(), QaError> {
    if files.is_empty() {
        return Ok(());
    }
    let effective_url = database_url
        .map(str::to_owned)
        .or_else(|| std::env::var("PORTAL_TEST_DATABASE_URL").ok())
        .or_else(|| std::env::var("DATABASE_URL").ok())
        .filter(|s| !s.trim().is_empty());

    if let Some(url) = effective_url {
        let opts = PgConnectOptions::from_str(&url)?.database(database);
        for (file, source) in files {
            if before.is_some_and(|b| b == file)
                && let Some(cb) = setup.take()
            {
                cb().await?;
            }
            let mut conn = PgConnection::connect_with(&opts).await?;
            let res = timeout(MIGRATION_TIMEOUT, execute_raw_sql_on(&mut conn, source)).await;
            let _ = conn.close().await;
            match res {
                Ok(Ok(_)) => {}
                Ok(Err(err)) => {
                    return Err(QaError::sql(
                        err.sqlstate.clone(),
                        format!("Migration {file} failed: {err}"),
                    ));
                }
                Err(_) => {
                    return Err(QaError::new(format!(
                        "Migration {file} failed: Migration timed out"
                    )));
                }
            }
        }
        return Ok(());
    }

    validate_container(container)?;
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
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| QaError::new("Failed to open replay stdin"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| QaError::new("Failed to open replay stdout"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| QaError::new("Failed to open replay stderr"))?;

    let mut reader = BufReader::new(stdout).lines();
    let stderr_task = tokio::spawn(collect_utf8(stderr));
    let marker = random_uuid();

    let mut current = "";
    let mut failure: Option<QaError> = None;

    for (idx, (file, source)) in files.iter().enumerate() {
        current = file.as_str();
        if before.is_some_and(|b| b == file)
            && let Some(cb) = setup.take()
            && let Err(err) = cb().await
        {
            failure = Some(err);
            break;
        }
        let reconnect = if idx == 0 { "" } else { "\\connect -\n" };
        let chunk = format!("{reconnect}{source}\n;\n\\echo {marker}\n");
        if let Err(err) = stdin.write_all(chunk.as_bytes()).await {
            failure = Some(QaError::from(err));
            break;
        }
        if let Err(err) = stdin.flush().await {
            failure = Some(QaError::from(err));
            break;
        }
        let wait_marker = async {
            loop {
                match reader.next_line().await {
                    Ok(Some(line)) if line == marker => return Ok(()),
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        return Err(QaError::new("psql stopped before confirming migration"));
                    }
                    Err(err) => return Err(QaError::from(err)),
                }
            }
        };
        match timeout(MIGRATION_TIMEOUT, wait_marker).await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                failure = Some(err);
                break;
            }
            Err(_) => {
                failure = Some(QaError::new("Migration timed out"));
                break;
            }
        }
    }

    drop(stdin);
    let status = child.wait().await?;
    let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
    if failure.is_some() || !status.success() {
        let detail = if !err_text.trim().is_empty() {
            err_text
        } else if let Some(ref f) = failure {
            f.message.clone()
        } else {
            format!("exit code {}", status.code().unwrap_or(-1))
        };
        let code =
            extract_sqlstate(&detail).or_else(|| failure.as_ref().and_then(|f| f.sqlstate.clone()));
        return Err(QaError::sql(
            code,
            format!("Migration {current} failed: {detail}"),
        ));
    }
    Ok(())
}

/// Replays a custom disposable migration history through the same bounded stream
/// as ordinary migrations, mirroring `replayFixtureHistory` in `database.mjs`.
pub async fn replay_fixture_history<'a>(
    container: &str,
    database: &str,
    sources: Option<&BTreeMap<String, String>>,
    before: Option<&str>,
    setup: Option<FixtureSetupFn<'a>>,
) -> Result<(), QaError> {
    validate_fixture_database(database)?;
    let files: Vec<(String, String)> = match sources {
        Some(map) => map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        None => migration_map()?
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    };
    if files.is_empty() {
        return Err(QaError::new("Expected a complete migration history."));
    }
    if before.is_some() != setup.is_some()
        || before.is_some_and(|b| !files.iter().any(|(name, _)| name == b))
    {
        return Err(QaError::new(
            "A historical setup requires an existing migration boundary.",
        ));
    }
    with_migration_replay_lock(container, None, || async {
        replay_migrations_list(container, database, None, &files, before, setup).await
    })
    .await
}

async fn initialize_database(
    database: &str,
    backend: &SqlBackend,
    migrations_through: Option<&str>,
    container: &str,
    database_url: Option<&str>,
) -> Result<(), QaError> {
    backend
        .execute(
            "postgres",
            &format!(
                "create database {database} template template0 encoding 'UTF8' lc_ctype 'C.UTF-8'"
            ),
        )
        .await?;
    backend
        .execute(
            database,
            "create schema auth;create schema extensions;create table auth.users(id uuid primary key,email text,email_confirmed_at timestamptz,created_at timestamptz default clock_timestamp());\
             create table auth.audit_log_entries(instance_id uuid,id uuid primary key,payload json,created_at timestamptz,ip_address varchar(64) not null default '');\
             create function auth.uid() returns uuid language sql stable as $$select (nullif(current_setting('request.jwt.claims',true),'')::jsonb->>'sub')::uuid$$;\
             create function auth.jwt() returns jsonb language sql stable as $$select coalesce(nullif(current_setting('request.jwt.claims',true),'')::jsonb,'{}'::jsonb)$$; \
             grant usage on schema auth to authenticated,anon,service_role;grant execute on all functions in schema auth to authenticated,anon,service_role;",
        )
        .await?;

    let files: Vec<(String, String)> = migration_map()?
        .iter()
        .filter(|(name, _)| migrations_through.is_none_or(|through| &name[..14] <= through))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    with_migration_replay_lock(container, database_url, || async {
        replay_migrations_list(container, database, database_url, &files, None, None).await
    })
    .await
}

/// Replays the exact checked-in migration set once into a uniquely owned
/// disposable template database, mirroring `prepareTestDatabaseTemplate`.
pub async fn prepare_test_database_template(
    container: &str,
    template: &str,
    database_url: Option<&str>,
) -> Result<String, QaError> {
    let name = validate_owned_template(template)?;
    validate_template_container(container)?;
    let backend = SqlBackend::from_env(container.to_owned(), true, database_url.map(str::to_owned));
    if let Err(err) = initialize_database(name, &backend, None, container, database_url).await {
        backend.close_pool(name).await;
        let _ = backend
            .execute(
                "postgres",
                &format!("drop database if exists {name} with (force)"),
            )
            .await;
        backend.close_all_pools().await;
        return Err(err);
    }
    backend.close_all_pools().await;
    Ok(name.to_owned())
}

/// Drops an owned template database inside the isolated test container,
/// mirroring `dropTestDatabaseTemplate`.
pub async fn drop_test_database_template(
    container: &str,
    template: &str,
    database_url: Option<&str>,
) -> Result<(), QaError> {
    let name = validate_owned_template(template)?;
    validate_template_container(container)?;
    let backend = SqlBackend::from_env(container.to_owned(), true, database_url.map(str::to_owned));
    let res = backend
        .execute(
            "postgres",
            &format!("drop database if exists {name} with (force)"),
        )
        .await;
    backend.close_all_pools().await;
    res?;
    Ok(())
}

/// Configuration options for [`TestDatabase`] / [`with_test_database`].
#[derive(Debug, Clone)]
pub struct TestDatabaseOptions {
    pub migrations_through: Option<String>,
    pub verbose: bool,
    pub database_url: Option<String>,
    pub container: Option<String>,
}

impl Default for TestDatabaseOptions {
    fn default() -> Self {
        Self {
            migrations_through: None,
            verbose: true,
            database_url: None,
            container: None,
        }
    }
}

impl TestDatabaseOptions {
    pub fn migrations_through(version: impl Into<String>) -> Self {
        Self {
            migrations_through: Some(version.into()),
            ..Self::default()
        }
    }

    pub fn verbose(mut self, verbose: bool) -> Self {
        self.verbose = verbose;
        self
    }
}

/// Handle to an isolated per-test PostgreSQL database.
pub struct TestDatabase {
    database: String,
    container: String,
    migrations_through: Option<String>,
    database_url: Option<String>,
    backend: SqlBackend,
}

impl TestDatabase {
    /// Creates an isolated database (cloning `PORTAL_TEST_DB_TEMPLATE` if set
    /// and `migrations_through` is `None`, else replaying migrations) and wraps
    /// it in a [`TestDatabaseGuard`] that drops the database on drop.
    pub async fn start(
        prefix: &str,
        options: TestDatabaseOptions,
    ) -> Result<TestDatabaseGuard, QaError> {
        if let Some(ref through) = options.migrations_through {
            validate_migrations_through(through)?;
        }
        let container = options
            .container
            .clone()
            .or_else(|| std::env::var("PORTAL_DB_CONTAINER").ok())
            .unwrap_or_else(|| "supabase_db_luminovia-portal".to_owned());
        validate_container(&container)?;
        validate_prefix(prefix)?;

        let uuid_hex = random_uuid().replace('-', "");
        let short_prefix = &prefix[..prefix.len().min(30)];
        let database = format!("{short_prefix}_{uuid_hex}");
        let backend = SqlBackend::from_env(
            container.clone(),
            options.verbose,
            options.database_url.clone(),
        );

        let setup_res = async {
            let template = if options.migrations_through.is_none() {
                std::env::var("PORTAL_TEST_DB_TEMPLATE")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            } else {
                None
            };
            if let Some(tpl) = template {
                let valid_tpl = validate_owned_template(&tpl)?;
                static TEMPLATE_CLONE_LOCK: tokio::sync::Mutex<()> =
                    tokio::sync::Mutex::const_new(());
                let _guard = TEMPLATE_CLONE_LOCK.lock().await;
                backend
                    .execute(
                        "postgres",
                        &format!("create database {database} template {valid_tpl}"),
                    )
                    .await?;
            } else {
                initialize_database(
                    &database,
                    &backend,
                    options.migrations_through.as_deref(),
                    &container,
                    options.database_url.as_deref(),
                )
                .await?;
            }
            Ok::<(), QaError>(())
        }
        .await;

        if let Err(err) = setup_res {
            backend.close_pool(&database).await;
            let _ = backend
                .execute(
                    "postgres",
                    &format!("drop database if exists {database} with (force)"),
                )
                .await;
            backend.close_all_pools().await;
            return Err(err);
        }

        let db = Arc::new(Self {
            database,
            container,
            migrations_through: options.migrations_through,
            database_url: options.database_url,
            backend,
        });
        Ok(TestDatabaseGuard {
            db: Some(db),
            dropped: false,
        })
    }

    pub fn database(&self) -> &str {
        &self.database
    }

    pub fn container(&self) -> &str {
        &self.container
    }

    /// Executes SQL against this isolated test database, returning trimmed
    /// `psql -qAt` output.
    pub async fn sql(&self, text: &str) -> Result<String, QaError> {
        self.backend.execute(&self.database, text).await
    }

    /// Executes a script that may contain `psql` meta-commands via `docker exec psql`.
    pub async fn psql(&self, text: &str) -> Result<String, QaError> {
        run_docker_psql(&self.container, &self.database, text, false).await
    }

    /// Executes SQL against an explicit target database in the same cluster.
    pub async fn sql_on(&self, target_database: &str, text: &str) -> Result<String, QaError> {
        self.backend.execute(target_database, text).await
    }

    /// Executes SQL and parses the returned text as JSON.
    pub async fn sql_json(&self, text: &str) -> Result<serde_json::Value, QaError> {
        let raw = self.sql(text).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    /// Executes SQL as an authenticated actor (`role authenticated`, `aal = "aal1"`),
    /// mirroring `actor(id, text)` in `database.mjs`.
    pub async fn actor(&self, user_id: &str, text: &str) -> Result<String, QaError> {
        self.actor_with_aal(user_id, "aal1", text).await
    }

    /// Executes SQL as an authenticated actor with an explicit `aal` claim.
    pub async fn actor_with_aal(
        &self,
        user_id: &str,
        aal: &str,
        text: &str,
    ) -> Result<String, QaError> {
        let claims = json!({
            "sub": user_id,
            "aal": aal,
            "role": "authenticated",
        })
        .to_string();
        let stmt = format!(
            "begin;set local role authenticated;set local request.jwt.claims={};{};commit;",
            quote_sql(&claims),
            text
        );
        self.sql(&stmt).await
    }

    /// Executes SQL as an authenticated actor and parses the result as JSON.
    pub async fn actor_json(
        &self,
        user_id: &str,
        text: &str,
    ) -> Result<serde_json::Value, QaError> {
        let raw = self.actor(user_id, text).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    /// Replays any remaining migrations after `migrations_through`, matching
    /// `fixture.upgradeToLatest()` in `database.mjs`.
    pub async fn upgrade_to_latest(&self) -> Result<(), QaError> {
        let Some(through) = self.migrations_through.as_deref() else {
            return Err(QaError::new(
                "upgrade_to_latest is only available when migrations_through was configured.",
            ));
        };
        let remaining: Vec<(String, String)> = migration_map()?
            .iter()
            .filter(|(name, _)| &name[..14] > through)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if remaining.is_empty() {
            return Ok(());
        }
        with_migration_replay_lock(&self.container, self.database_url.as_deref(), || async {
            replay_migrations_list(
                &self.container,
                &self.database,
                self.database_url.as_deref(),
                &remaining,
                None,
                None,
            )
            .await
        })
        .await
    }

    /// Applies `private.has_permission(p_permission text)` from the current
    /// password-only migration onto historical schema snapshots, mirroring
    /// `applyPasswordOnlyPermissionPolicy` in `database.mjs`.
    pub async fn apply_password_only_permission_policy(&self) -> Result<(), QaError> {
        let names = migration_names()?;
        let migration = names
            .into_iter()
            .find(|name| {
                name.len() > 15
                    && name[..14].bytes().all(|b| b.is_ascii_digit())
                    && &name[14..] == "_remove_mfa_and_assurance_gates.sql"
            })
            .ok_or_else(|| {
                QaError::new("Current password-only permission migration is missing.")
            })?;
        let source = read_migration_text(migration)?;
        let definition = extract_has_permission_fn(source)
            .ok_or_else(|| QaError::new("Current password-only permission policy is missing."))?;
        self.sql(definition).await?;
        Ok(())
    }
}

fn extract_has_permission_fn(source: &str) -> Option<&str> {
    let lower = source.to_ascii_lowercase();
    let start =
        lower.find("create or replace function private.has_permission(p_permission text)")?;
    let tail = &source[start..];
    let end_rel = tail.find("$$;")?;
    Some(&tail[..end_rel + 3])
}

/// RAII guard for an isolated [`TestDatabase`]. Drops the database when dropped
/// if [`TestDatabaseGuard::cleanup`] was not already awaited.
pub struct TestDatabaseGuard {
    db: Option<Arc<TestDatabase>>,
    dropped: bool,
}

impl std::ops::Deref for TestDatabaseGuard {
    type Target = TestDatabase;
    fn deref(&self) -> &Self::Target {
        self.db.as_deref().expect("TestDatabaseGuard still active")
    }
}

impl TestDatabaseGuard {
    /// Clones a shared handle to the underlying [`TestDatabase`] for async closures.
    pub fn arc(&self) -> Arc<TestDatabase> {
        Arc::clone(self.db.as_ref().expect("TestDatabaseGuard still active"))
    }

    /// Explicitly drops the isolated database asynchronously.
    pub async fn cleanup(mut self) -> Result<(), QaError> {
        self.dropped = true;
        if let Some(db) = self.db.take() {
            db.backend.close_pool(&db.database).await;
            let res = db
                .backend
                .execute(
                    "postgres",
                    &format!("drop database if exists {} with (force)", db.database),
                )
                .await;
            db.backend.close_all_pools().await;
            res?;
        }
        Ok(())
    }
}

impl Drop for TestDatabaseGuard {
    fn drop(&mut self) {
        if self.dropped {
            return;
        }
        let Some(db) = self.db.take() else {
            return;
        };
        let database = db.database.clone();
        let drop_stmt = format!("drop database if exists {database} with (force)");
        match &db.backend {
            SqlBackend::DockerPsql { container, .. } => {
                let _ = std::process::Command::new("docker")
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
                        "-c",
                        &drop_stmt,
                    ])
                    .output();
            }
            SqlBackend::Sqlx { .. } => {
                // Spawn an OS thread so dropping inside an async runtime never panics.
                let backend = db.backend.clone();
                let handle = std::thread::spawn(move || {
                    if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        rt.block_on(async move {
                            backend.close_pool(&database).await;
                            let _ = backend.execute("postgres", &drop_stmt).await;
                            backend.close_all_pools().await;
                        });
                    }
                });
                let _ = handle.join();
            }
        }
    }
}

/// Creates a random migrated database, runs `check(db)`, and always drops the
/// database even if assertions return an error or panic, mirroring
/// `withTestDatabase`. Runs on a dedicated 16 MiB stack thread so unoptimized
/// debug builds of large async test closures never overflow the default 2 MiB
/// test thread stack.
pub async fn with_test_database<T, F, Fut>(
    prefix: &str,
    options: TestDatabaseOptions,
    check: F,
) -> Result<T, QaError>
where
    T: Send,
    F: FnOnce(Arc<TestDatabase>) -> Fut + Send,
    Fut: Future<Output = Result<T, QaError>> + Send,
{
    let prefix = prefix.to_owned();
    std::thread::scope(|scope| {
        let handle = std::thread::Builder::new()
            .name("qa-db-test".to_owned())
            .stack_size(64 * 1024 * 1024)
            .spawn_scoped(scope, move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| QaError::new(format!("Failed to build QA test runtime: {e}")))?;
                rt.block_on(async move {
                    let guard = TestDatabase::start(&prefix, options).await?;
                    let outcome =
                        super::util::CatchUnwindFuture(Box::pin(check(guard.arc()))).await;
                    let cleanup_res = guard.cleanup().await;
                    match outcome {
                        Ok(res) => {
                            let value = res?;
                            cleanup_res?;
                            Ok(value)
                        }
                        Err(payload) => std::panic::resume_unwind(payload),
                    }
                })
            })
            .map_err(|e| QaError::new(format!("Failed to spawn QA DB thread: {e}")))?;
        match handle.join() {
            Ok(result) => result,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    })
}

/// Shorthand for `with_test_database(prefix, TestDatabaseOptions::default(), check)`.
pub async fn with_default_test_database<T, F, Fut>(prefix: &str, check: F) -> Result<T, QaError>
where
    T: Send,
    F: FnOnce(Arc<TestDatabase>) -> Fut + Send,
    Fut: Future<Output = Result<T, QaError>> + Send,
{
    with_test_database(prefix, TestDatabaseOptions::default(), check).await
}
