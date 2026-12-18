//! Bounded PR acceptance without duplicating quality/coverage or main-only acceptance.
//! SQL workers use separate pinned networkless PostgreSQL containers.

use super::CiError;
use super::pr_check_runner::{CancelSignal, CommandRunner, RunOptions, clean_environment};
use luminovia_backend::hex::{is_lower_hex, random_hex};
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::OnceCell;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(30);
const READY_TIMEOUT: Duration = Duration::from_secs(40);

/// One discovered Rust SQL integration test target or module filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlSuite {
    pub name: String,
    pub args: Vec<String>,
}

/// Discovered PR check plan for `guards` and `sql` modes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrCheckPlan {
    pub guards: Vec<(String, Vec<String>)>,
    pub sql: Vec<SqlSuite>,
}

fn ops_run_args(ops_args: &[&str]) -> Vec<String> {
    let mut args = vec![
        "run".to_owned(),
        "--quiet".to_owned(),
        "--locked".to_owned(),
        "--manifest-path".to_owned(),
        "backend/Cargo.toml".to_owned(),
        "--features".to_owned(),
        "finance-db,calendar-api".to_owned(),
        "--bin".to_owned(),
        "luminovia-ops".to_owned(),
        "--".to_owned(),
    ];
    args.extend(ops_args.iter().map(|s| (*s).to_owned()));
    args
}

fn sql_test_args(extra: &[&str]) -> Vec<String> {
    let mut args = vec![
        "test".to_owned(),
        "--locked".to_owned(),
        "--manifest-path".to_owned(),
        "backend/Cargo.toml".to_owned(),
        "--features".to_owned(),
        "finance-db,calendar-api".to_owned(),
    ];
    args.extend(extra.iter().map(|s| (*s).to_owned()));
    args
}

/// Discover maintained suites under `tests/frontend-checks/` and `backend/tests/` on each invocation.
pub fn pr_check_plan(cwd: &Path, node_executable: &str) -> Result<PrCheckPlan, CiError> {
    let mut runtime_tests = Vec::new();
    if let Ok(frontend_entries) = std::fs::read_dir(cwd.join("tests/frontend-checks")) {
        let mut fc_names = Vec::new();
        for entry in frontend_entries {
            let entry = entry.map_err(|e| CiError::Io(format!("Directory read error: {e}")))?;
            if let Some(name) = entry.file_name().to_str() {
                fc_names.push(name.to_owned());
            }
        }
        fc_names.sort();
        for name in fc_names {
            if name.starts_with("runtime-") && name.ends_with(".test.mjs") {
                runtime_tests.push(format!("tests/frontend-checks/{name}"));
            }
        }
    }

    let mut guards = Vec::new();
    if !runtime_tests.is_empty() {
        let mut args = vec!["--test".to_owned()];
        args.extend(runtime_tests);
        guards.push((node_executable.to_owned(), args));
    }
    guards.push((
        "npm".to_owned(),
        vec![
            "audit".to_owned(),
            "--omit=dev".to_owned(),
            "--audit-level=low".to_owned(),
        ],
    ));

    let mut sql = Vec::new();
    if cwd.join("backend/tests/db_rpc.rs").is_file() {
        sql.push(SqlSuite {
            name: "db_rpc".to_owned(),
            args: sql_test_args(&["--test", "db_rpc"]),
        });
    }
    let db_entries = std::fs::read_dir(cwd.join("backend/tests/db"))
        .map_err(|e| CiError::Io(format!("Unable to list backend/tests/db directory: {e}")))?;
    let mut db_mods = Vec::new();
    for entry in db_entries {
        let entry = entry.map_err(|e| CiError::Io(format!("Directory read error: {e}")))?;
        if let Some(name) = entry.file_name().to_str()
            && name != "main.rs"
            && let Some(mod_name) = name.strip_suffix(".rs")
            && !mod_name.is_empty()
        {
            db_mods.push(mod_name.to_owned());
        }
    }
    db_mods.sort();
    for mod_name in db_mods {
        let filter = format!("{mod_name}::");
        sql.push(SqlSuite {
            name: format!("db::{mod_name}"),
            args: sql_test_args(&["--test", "db", "--", &filter]),
        });
    }

    Ok(PrCheckPlan { guards, sql })
}

/// Cap concurrent SQL clusters to 4 and the CPU count granted to this runner.
pub fn pr_sql_shard_count(cpu_count: usize) -> Result<usize, CiError> {
    if cpu_count < 1 {
        return Err(CiError::InvalidInput(
            "A positive integer CPU count is required.".to_owned(),
        ));
    }
    Ok(cpu_count.min(4))
}

/// Shared pull cache preventing duplicate `docker pull` invocations across parallel shards.
pub type ImagePullCache = Mutex<HashMap<String, Arc<OnceCell<Result<(), String>>>>>;

/// Timing event emitted after each SQL suite completes.
#[derive(Clone, Debug)]
pub struct SuiteTiming {
    pub suite: String,
    pub seconds: String,
    pub worker: usize,
    pub workers: usize,
}

/// Options controlling `run_pr_check` (supports mock injection without Docker).
pub struct PrCheckOptions<'a, R, FDocker, FDockFut, FReport, FTiming>
where
    R: CommandRunner,
    FDocker: Fn() -> FDockFut,
    FDockFut: Future<Output = Result<String, CiError>>,
    FReport: Fn(&str),
    FTiming: Fn(SuiteTiming),
{
    pub cwd: &'a Path,
    pub node_executable: &'a str,
    pub runner: &'a R,
    pub docker: FDocker,
    pub signal: Option<&'a CancelSignal>,
    pub report: FReport,
    pub sql_shard: usize,
    pub sql_shards: usize,
    pub image_pulls: &'a ImagePullCache,
    pub record_timing: FTiming,
}

fn postgres_entrypoint_script() -> String {
    [
        "umask 077",
        "mkdir /tmp/portal-pr-vault",
        "{ od -An -v -N32 -tx1 /dev/urandom | tr -d '[:space:]'; printf '\\n'; } > /tmp/portal-pr-vault/key",
        "test \"$(wc -c < /tmp/portal-pr-vault/key)\" -eq 65",
        "printf '%s\\n' '#!/bin/sh' 'exec cat /tmp/portal-pr-vault/key' > /tmp/portal-pr-vault/getkey",
        "chmod 700 /tmp/portal-pr-vault/getkey",
        "initdb -D /tmp/portal-pr-data -U postgres --auth=trust >/dev/null",
        "exec postgres -D /tmp/portal-pr-data -c listen_addresses='' -c unix_socket_directories=/tmp -c jit=off -c shared_preload_libraries=supabase_vault -c vault.getkey_script=/tmp/portal-pr-vault/getkey",
    ]
    .join("\n")
}

/// Run one explicit PR mode (`guards`, `sql`, or `catalogue`).
pub async fn run_pr_check<R, FDocker, FDockFut, FReport, FTiming>(
    mode: &str,
    opts: PrCheckOptions<'_, R, FDocker, FDockFut, FReport, FTiming>,
) -> Result<(), CiError>
where
    R: CommandRunner,
    FDocker: Fn() -> FDockFut,
    FDockFut: Future<Output = Result<String, CiError>>,
    FReport: Fn(&str),
    FTiming: Fn(SuiteTiming),
{
    if !matches!(mode, "guards" | "sql" | "catalogue") {
        return Err(CiError::InvalidInput(
            "Choose guards, sql or catalogue.".to_owned(),
        ));
    }
    if opts.sql_shards < 1 || opts.sql_shards > 4 || opts.sql_shard >= opts.sql_shards {
        return Err(CiError::InvalidInput(
            "Use one to four valid SQL shards.".to_owned(),
        ));
    }

    let plan = pr_check_plan(opts.cwd, opts.node_executable)?;
    let mut env = clean_environment();

    if mode == "guards" {
        for (file, args) in &plan.guards {
            opts.runner
                .run(
                    file,
                    args,
                    RunOptions {
                        cwd: opts.cwd,
                        env: &env,
                        quiet: false,
                        timeout: DEFAULT_TIMEOUT,
                        signal: opts.signal,
                    },
                )
                .await?;
        }
        if opts.signal.is_some_and(CancelSignal::is_aborted) {
            return Err(CiError::Subprocess("PR checks cancelled.".to_owned()));
        }
        (opts.report)("PR runtime/audit checks passed; full acceptance runs on main/manual.");
        return Ok(());
    }

    let docker_host = (opts.docker)().await?;
    env.insert("DOCKER_HOST".to_owned(), docker_host.clone());
    env.remove("DOCKER_CONTEXT");

    let token = random_hex(16)
        .map_err(|e| CiError::Io(format!("Unable to generate random test token: {e}")))?;
    let name = format!("supabase_db_luminovia-portal-test-{token}");
    env.insert("PORTAL_DB_CONTAINER".to_owned(), name.clone());
    env.insert("PORTAL_TEST_MODE".to_owned(), "1".to_owned());
    env.insert(
        "PORTAL_TEST_DB_TEMPLATE".to_owned(),
        format!("portal_test_template_{}", &token[..8]),
    );

    let lock_path = opts.cwd.join("deploy/hostinger/supabase/images.lock.json");
    let lock_raw = tokio::fs::read_to_string(&lock_path)
        .await
        .map_err(|e| CiError::Io(format!("Unable to read images.lock.json: {e}")))?;
    let lock: Value = serde_json::from_str(&lock_raw)
        .map_err(|e| CiError::Json(format!("Invalid images.lock.json: {e}")))?;
    let image = lock
        .get("images")
        .and_then(Value::as_array)
        .and_then(|imgs| {
            imgs.iter().find(|item| {
                item.get("image")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.starts_with("supabase/postgres:"))
            })
        })
        .and_then(|item| item.get("pinned"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let valid_image = image
        .strip_prefix("supabase/postgres:")
        .and_then(|rest| rest.split_once("@sha256:"))
        .is_some_and(|(tag, digest)| {
            !tag.is_empty()
                && !tag.bytes().any(|b| b.is_ascii_whitespace())
                && is_lower_hex(digest, 64)
        });
    if !valid_image {
        return Err(CiError::Policy(
            "A digest-pinned PostgreSQL image is required.".to_owned(),
        ));
    }

    let pull_key = format!("{docker_host}\0{image}");
    let cell = {
        let mut map = opts
            .image_pulls
            .lock()
            .map_err(|_| CiError::Subprocess("Image pull cache poisoned.".to_owned()))?;
        Arc::clone(
            map.entry(pull_key)
                .or_insert_with(|| Arc::new(OnceCell::new())),
        )
    };
    let pull_res = cell
        .get_or_init(|| async {
            let pull_args = vec!["pull".to_owned(), image.clone()];
            opts.runner
                .run(
                    "docker",
                    &pull_args,
                    RunOptions {
                        cwd: opts.cwd,
                        env: &env,
                        quiet: false,
                        timeout: DEFAULT_TIMEOUT,
                        signal: opts.signal,
                    },
                )
                .await
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
        .await;
    if let Err(msg) = pull_res {
        return Err(CiError::Docker(msg.clone()));
    }
    if opts.signal.is_some_and(CancelSignal::is_aborted) {
        return Err(CiError::Subprocess("PR SQL checks cancelled.".to_owned()));
    }

    let mut failure: Option<CiError> = None;
    let body_res: Result<(), CiError> = async {
        let run_args = vec![
            "run".to_owned(),
            "--detach".to_owned(),
            "--name".to_owned(),
            name.clone(),
            "--label".to_owned(),
            format!("org.luminovia.pr-sql={token}"),
            "--network".to_owned(),
            "none".to_owned(),
            "--user".to_owned(),
            "postgres".to_owned(),
            "--env".to_owned(),
            "PGHOST=/tmp".to_owned(),
            "--entrypoint".to_owned(),
            "/bin/sh".to_owned(),
            image.clone(),
            "-ec".to_owned(),
            postgres_entrypoint_script(),
        ];
        opts.runner
            .run(
                "docker",
                &run_args,
                RunOptions {
                    cwd: opts.cwd,
                    env: &env,
                    quiet: false,
                    timeout: DEFAULT_TIMEOUT,
                    signal: opts.signal,
                },
            )
            .await?;

        let ready_args = vec![
            "exec".to_owned(),
            name.clone(),
            "sh".to_owned(),
            "-ec".to_owned(),
            "for attempt in $(seq 1 150); do if pg_isready -U postgres -d postgres >/dev/null 2>&1; then exit 0; fi; sleep 0.2; done; exit 1".to_owned(),
        ];
        opts.runner
            .run(
                "docker",
                &ready_args,
                RunOptions {
                    cwd: opts.cwd,
                    env: &env,
                    quiet: false,
                    timeout: READY_TIMEOUT,
                    signal: opts.signal,
                },
            )
            .await?;

        let role_args = vec![
            "exec".to_owned(),
            name.clone(),
            "psql".to_owned(),
            "-U".to_owned(),
            "postgres".to_owned(),
            "-d".to_owned(),
            "postgres".to_owned(),
            "-X".to_owned(),
            "-v".to_owned(),
            "ON_ERROR_STOP=1".to_owned(),
            "-c".to_owned(),
            "create role anon nologin; create role authenticated nologin; create role service_role nologin bypassrls; create role supabase_admin login superuser;".to_owned(),
        ];
        opts.runner
            .run(
                "docker",
                &role_args,
                RunOptions {
                    cwd: opts.cwd,
                    env: &env,
                    quiet: false,
                    timeout: DEFAULT_TIMEOUT,
                    signal: opts.signal,
                },
            )
            .await?;

        opts.runner
            .run(
                "cargo",
                &ops_run_args(&["--prepare-database-template"]),
                RunOptions {
                    cwd: opts.cwd,
                    env: &env,
                    quiet: false,
                    timeout: DEFAULT_TIMEOUT,
                    signal: opts.signal,
                },
            )
            .await?;

        if mode == "catalogue" {
            for flag in ["--native-rpc-catalogue", "--generate-api-reference"] {
                opts.runner
                    .run(
                        "cargo",
                        &ops_run_args(&[flag]),
                        RunOptions {
                            cwd: opts.cwd,
                            env: &env,
                            quiet: false,
                            timeout: DEFAULT_TIMEOUT,
                            signal: opts.signal,
                        },
                    )
                    .await?;
            }
        } else {
            for (idx, suite) in plan.sql.iter().enumerate() {
                if idx % opts.sql_shards != opts.sql_shard {
                    continue;
                }
                let started = Instant::now();
                opts.runner
                    .run(
                        "cargo",
                        &suite.args,
                        RunOptions {
                            cwd: opts.cwd,
                            env: &env,
                            quiet: false,
                            timeout: DEFAULT_TIMEOUT,
                            signal: opts.signal,
                        },
                    )
                    .await?;
                let seconds = format!("{:.2}", started.elapsed().as_secs_f64());
                (opts.report)(&format!(
                    "[PR SQL {}/{}] {}: {seconds}s",
                    opts.sql_shard + 1,
                    opts.sql_shards,
                    suite.name
                ));
                (opts.record_timing)(SuiteTiming {
                    suite: suite.name.clone(),
                    seconds,
                    worker: opts.sql_shard + 1,
                    workers: opts.sql_shards,
                });
            }
        }
        Ok(())
    }
    .await;

    if let Err(err) = body_res {
        failure = Some(err);
    }

    let drop_res = opts
        .runner
        .run(
            "cargo",
            &ops_run_args(&["--prepare-database-template", "--drop"]),
            RunOptions {
                cwd: opts.cwd,
                env: &env,
                quiet: true,
                timeout: CLEANUP_TIMEOUT,
                signal: None,
            },
        )
        .await;
    if let Err(err) = drop_res {
        failure = Some(combine_errors(failure, err, "SQL template cleanup"));
    }

    let cleanup_res = cleanup_owned_container(opts.runner, opts.cwd, &env, &name, &token).await;
    if let Err(err) = cleanup_res {
        failure = Some(combine_errors(failure, err, "cleanup"));
    }

    if let Some(err) = failure {
        return Err(err);
    }
    if opts.signal.is_some_and(CancelSignal::is_aborted) {
        return Err(CiError::Subprocess("PR checks cancelled.".to_owned()));
    }
    if mode == "catalogue" {
        (opts.report)(
            "Native RPC catalogue and API reference were regenerated from isolated migrated metadata; no SQL acceptance suites were run.",
        );
    } else {
        (opts.report)(
            "PR PostgreSQL migration/RLS/race suites passed; native Auth/Storage/retention runs on main/manual.",
        );
    }
    Ok(())
}

async fn cleanup_owned_container<R: CommandRunner>(
    runner: &R,
    cwd: &Path,
    env: &std::collections::BTreeMap<String, String>,
    name: &str,
    token: &str,
) -> Result<(), CiError> {
    let inspect_raw = runner
        .run(
            "docker",
            &["inspect".to_owned(), name.to_owned()],
            RunOptions {
                cwd,
                env,
                quiet: true,
                timeout: CLEANUP_TIMEOUT,
                signal: None,
            },
        )
        .await?;
    let owned: Value = serde_json::from_str(&inspect_raw)
        .map_err(|e| CiError::Docker(format!("Invalid docker inspect output: {e}")))?;
    let arr = owned.as_array().filter(|a| a.len() == 1).ok_or_else(|| {
        CiError::Docker("PR SQL cleanup refused: container ownership differs.".to_owned())
    })?;
    let label = arr[0]
        .get("Config")
        .and_then(|c| c.get("Labels"))
        .and_then(|l| l.get("org.luminovia.pr-sql"))
        .and_then(Value::as_str);
    let container_id = arr[0].get("Id").and_then(Value::as_str).unwrap_or("");
    if label != Some(token) || !is_lower_hex(container_id, 64) {
        return Err(CiError::Docker(
            "PR SQL cleanup refused: container ownership differs.".to_owned(),
        ));
    }
    runner
        .run(
            "docker",
            &[
                "rm".to_owned(),
                "--force".to_owned(),
                "--volumes".to_owned(),
                container_id.to_owned(),
            ],
            RunOptions {
                cwd,
                env,
                quiet: true,
                timeout: CLEANUP_TIMEOUT,
                signal: None,
            },
        )
        .await?;
    Ok(())
}

fn combine_errors(primary: Option<CiError>, secondary: CiError, label: &str) -> CiError {
    match primary {
        None => secondary,
        Some(prev) => {
            let msg = format!("{prev}; {label}: {secondary}");
            CiError::Aggregate(vec![prev, secondary], msg)
        }
    }
}
