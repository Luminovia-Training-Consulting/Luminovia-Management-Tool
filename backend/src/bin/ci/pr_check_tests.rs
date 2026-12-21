//! Unit tests ported from `scripts/runtime-ci-pr-check.test.mjs`.

use super::CiError;
use super::pr_check::{
    ImagePullCache, PrCheckOptions, SqlSuite, pr_check_plan, pr_sql_shard_count, run_pr_check,
};
use super::pr_check_runner::{CancelSignal, CommandRunner, RunOptions, clean_environment};
use super::pr_check_sql::run_pr_sql_checks;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

#[derive(Clone, Debug)]
struct RecordedCmd {
    file: String,
    args: Vec<String>,
    env: BTreeMap<String, String>,
    cwd: std::path::PathBuf,
    has_signal: bool,
}

struct SqlFixture {
    calls: Mutex<Vec<RecordedCmd>>,
    fail_suite: bool,
    foreign: bool,
    cancel_on_suite: bool,
    fail_startup: Option<&'static str>,
    token: Mutex<Option<String>>,
    prepared: Mutex<bool>,
    signal: CancelSignal,
}

impl SqlFixture {
    fn new(
        fail_suite: bool,
        foreign: bool,
        cancel_on_suite: bool,
        fail_startup: Option<&'static str>,
    ) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            fail_suite,
            foreign,
            cancel_on_suite,
            fail_startup,
            token: Mutex::new(None),
            prepared: Mutex::new(false),
            signal: CancelSignal::new(),
        }
    }
}

impl CommandRunner for SqlFixture {
    async fn run(
        &self,
        file: &str,
        args: &[String],
        options: RunOptions<'_>,
    ) -> Result<String, CiError> {
        self.calls.lock().unwrap().push(RecordedCmd {
            file: file.to_owned(),
            args: args.to_vec(),
            env: options.env.clone(),
            cwd: options.cwd.to_path_buf(),
            has_signal: options.signal.is_some(),
        });
        let first = args.first().map(String::as_str).unwrap_or("");
        if file == "docker" {
            if first == "run" {
                let label_idx = args.iter().position(|a| a == "--label").unwrap();
                let tok = args[label_idx + 1].split('=').nth(1).unwrap().to_owned();
                *self.token.lock().unwrap() = Some(tok);
                assert!(args.iter().any(|a| a == "none"));
                assert!(!args.iter().any(|a| a == "--publish" || a == "-p"));
                assert!(args.iter().any(|a| a == "postgres"));
            }
            if self.fail_startup == Some(first) {
                return Err(CiError::Subprocess(format!("fictional {first} failure")));
            }
            if first == "inspect" {
                assert!(options.signal.is_none());
                let tok = self.token.lock().unwrap().clone().unwrap();
                let label = if self.foreign { "foreign" } else { &tok };
                return Ok(json!([{
                    "Id": "a".repeat(64),
                    "Config": { "Labels": { "org.luminovia.pr-sql": label } }
                }])
                .to_string());
            }
            if first == "rm" {
                assert!(options.signal.is_none());
                assert_eq!(args, &["rm", "--force", "--volumes", &"a".repeat(64)]);
            }
        }
        if file == "cargo" {
            let tok = self.token.lock().unwrap().clone().unwrap();
            assert_eq!(
                options.env.get("PORTAL_DB_CONTAINER").map(String::as_str),
                Some(format!("supabase_db_luminovia-portal-test-{tok}").as_str())
            );
            assert_eq!(
                options.env.get("PORTAL_TEST_MODE").map(String::as_str),
                Some("1")
            );
            assert_eq!(
                options
                    .env
                    .get("PORTAL_TEST_DB_TEMPLATE")
                    .map(String::as_str),
                Some(format!("portal_test_template_{}", &tok[..8]).as_str())
            );
            if args == expected_ops_args(&["--prepare-database-template"]) {
                *self.prepared.lock().unwrap() = true;
                if self.fail_startup == Some("template") {
                    return Err(CiError::Subprocess("fictional template failure".to_owned()));
                }
            } else if args == expected_ops_args(&["--prepare-database-template", "--drop"]) {
                return Ok(String::new());
            } else if args == expected_ops_args(&["--native-rpc-catalogue"])
                || args == expected_ops_args(&["--generate-api-reference"])
            {
                assert!(*self.prepared.lock().unwrap());
            } else if first == "test" {
                assert!(*self.prepared.lock().unwrap());
                if self.cancel_on_suite {
                    self.signal.cancel();
                }
                if self.fail_suite || self.cancel_on_suite {
                    return Err(CiError::Subprocess("fictional SQL failure".to_owned()));
                }
            } else {
                panic!("unexpected cargo invocation: {args:?}");
            }
        }
        Ok(String::new())
    }
}

fn expected_ops_args(ops_args: &[&str]) -> Vec<String> {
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

fn expected_sql_test_args(extra: &[&str]) -> Vec<String> {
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

fn repo_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn sql_fixture_root(real_root: &Path) -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix("luminovia-ci-sql-fixture-")
        .tempdir()
        .unwrap();
    let tests_dir = dir.path().join("backend/tests");
    let db_dir = tests_dir.join("db");
    std::fs::create_dir_all(&db_dir).unwrap();
    std::fs::write(tests_dir.join("db_rpc.rs"), "").unwrap();
    for name in ["main.rs", "alpha.rs", "beta.rs", "gamma.rs"] {
        std::fs::write(db_dir.join(name), "").unwrap();
    }
    let lock_rel = Path::new("deploy/hostinger/supabase/images.lock.json");
    let lock_dst = dir.path().join(lock_rel);
    std::fs::create_dir_all(lock_dst.parent().unwrap()).unwrap();
    std::fs::copy(real_root.join(lock_rel), lock_dst).unwrap();
    dir
}

#[test]
fn pr_plans_discover_suites_without_repeating_frontend_gates() {
    let root = repo_root();
    let plan = pr_check_plan(&root, "node").unwrap();
    let mut db_mods: Vec<String> = std::fs::read_dir(root.join("backend/tests/db"))
        .unwrap()
        .filter_map(|e| {
            let name = e.ok()?.file_name().to_str()?.to_owned();
            (name != "main.rs")
                .then(|| name.strip_suffix(".rs").map(str::to_owned))
                .flatten()
        })
        .collect();
    db_mods.sort();
    let mut expected_sql = Vec::new();
    if root.join("backend/tests/db_rpc.rs").is_file() {
        expected_sql.push(SqlSuite {
            name: "db_rpc".to_owned(),
            args: expected_sql_test_args(&["--test", "db_rpc"]),
        });
    }
    expected_sql.extend(db_mods.into_iter().map(|mod_name| {
        let filter = format!("{mod_name}::");
        SqlSuite {
            name: format!("db::{mod_name}"),
            args: expected_sql_test_args(&["--test", "db", "--", &filter]),
        }
    }));
    assert_eq!(plan.sql, expected_sql);
    assert!(!plan.sql.iter().any(|s| s.name == "db::main"));

    let fixture = sql_fixture_root(&root);
    let fixture_plan = pr_check_plan(fixture.path(), "node").unwrap();
    assert_eq!(
        fixture_plan.sql,
        vec![
            SqlSuite {
                name: "db_rpc".to_owned(),
                args: expected_sql_test_args(&["--test", "db_rpc"]),
            },
            SqlSuite {
                name: "db::alpha".to_owned(),
                args: expected_sql_test_args(&["--test", "db", "--", "alpha::"]),
            },
            SqlSuite {
                name: "db::beta".to_owned(),
                args: expected_sql_test_args(&["--test", "db", "--", "beta::"]),
            },
            SqlSuite {
                name: "db::gamma".to_owned(),
                args: expected_sql_test_args(&["--test", "db", "--", "gamma::"]),
            },
        ]
    );

    assert_eq!(
        plan.guards,
        vec![
            (
                "npm".to_owned(),
                vec!["run".to_owned(), "check:integrity".to_owned()],
            ),
            (
                "npm".to_owned(),
                vec![
                    "audit".to_owned(),
                    "--omit=dev".to_owned(),
                    "--audit-level=low".to_owned(),
                ],
            ),
            (
                "npm".to_owned(),
                vec![
                    "--prefix".to_owned(),
                    "frontend".to_owned(),
                    "audit".to_owned(),
                    "--omit=dev".to_owned(),
                    "--audit-level=low".to_owned(),
                ],
            ),
        ]
    );
    let args: Vec<&str> = plan
        .guards
        .iter()
        .flat_map(|(_, a)| a.iter().map(String::as_str))
        .collect();
    assert!(args.contains(&"--audit-level=low"));
    assert!(!args.iter().any(|a| a.starts_with("scripts/")));
    for dup in [
        "typecheck",
        "build",
        "test:coverage",
        "format:check",
        "./portal test",
    ] {
        assert!(!args.contains(&dup), "{dup}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn guards_stop_at_failure_and_strip_credentials_without_starting_docker() {
    struct FailFirst(Mutex<usize>);
    impl CommandRunner for FailFirst {
        async fn run(
            &self,
            file: &str,
            args: &[String],
            options: RunOptions<'_>,
        ) -> Result<String, CiError> {
            assert!(!options.env.contains_key("GH_TOKEN"));
            assert!(!options.env.contains_key("GITHUB_TOKEN"));
            assert!(!options.env.contains_key("SUPABASE_SERVICE_ROLE_KEY"));
            let mut count = self.0.lock().unwrap();
            *count += 1;
            let _ = (file, args);
            if *count == 1 {
                return Err(CiError::Subprocess("fictional guard failure".to_owned()));
            }
            Ok(String::new())
        }
    }

    let root = repo_root();
    let pulls = Mutex::new(HashMap::new());
    let runner = FailFirst(Mutex::new(0));
    let err = run_pr_check(
        "invalid",
        PrCheckOptions {
            cwd: &root,
            node_executable: "node",
            runner: &runner,
            docker: || async { panic!("not needed") },
            signal: None,
            report: |_| {},
            sql_shard: 0,
            sql_shards: 1,
            image_pulls: &pulls,
            record_timing: |_| {},
        },
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("Choose"));

    let err = run_pr_check(
        "guards",
        PrCheckOptions {
            cwd: &root,
            node_executable: "node",
            runner: &runner,
            docker: || async { panic!("guards do not need Docker") },
            signal: None,
            report: |_| panic!("failed checks cannot report success"),
            sql_shard: 0,
            sql_shards: 1,
            image_pulls: &pulls,
            record_timing: |_| {},
        },
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("fictional guard failure"));
    assert_eq!(*runner.0.lock().unwrap(), 1);
    let _ = clean_environment();
}

#[tokio::test(flavor = "current_thread")]
async fn sql_and_catalogue_modes_prepare_template_bootstrap_roles_and_cleanup() {
    let root = repo_root();
    let pulls = Mutex::new(HashMap::new());
    let fix = SqlFixture::new(false, false, false, None);
    run_pr_check(
        "sql",
        PrCheckOptions {
            cwd: &root,
            node_executable: "node",
            runner: &fix,
            docker: || async { Ok("unix:///fictional/docker.sock".to_owned()) },
            signal: Some(&fix.signal),
            report: |_| {},
            sql_shard: 0,
            sql_shards: 1,
            image_pulls: &pulls,
            record_timing: |_| {},
        },
    )
    .await
    .unwrap();
    {
        let calls = fix.calls.lock().unwrap();
        assert!(!calls.iter().any(|c| c.file == "node"));
        let cargo_calls: Vec<Vec<String>> = calls
            .iter()
            .filter(|c| c.file == "cargo")
            .map(|c| c.args.clone())
            .collect();
        let expected_plan = pr_check_plan(&root, "node").unwrap();
        let mut expected_cargo = vec![expected_ops_args(&["--prepare-database-template"])];
        expected_cargo.extend(expected_plan.sql.iter().map(|s| s.args.clone()));
        expected_cargo.push(expected_ops_args(&[
            "--prepare-database-template",
            "--drop",
        ]));
        assert_eq!(cargo_calls, expected_cargo);
        assert!(calls.iter().any(|c| {
            c.file == "docker"
                && c.args.first().map(String::as_str) == Some("exec")
                && c.args.iter().any(|a| a == "psql")
                && c.args
                    .last()
                    .is_some_and(|s| s.contains("create role anon"))
        }));
        assert_eq!(calls.last().unwrap().args[0], "rm");
    }

    let pulls2 = Mutex::new(HashMap::new());
    let fix2 = SqlFixture::new(false, false, false, None);
    let reports = Mutex::new(Vec::new());
    run_pr_check(
        "catalogue",
        PrCheckOptions {
            cwd: &root,
            node_executable: "node",
            runner: &fix2,
            docker: || async { Ok("unix:///fictional/docker.sock".to_owned()) },
            signal: Some(&fix2.signal),
            report: |m| reports.lock().unwrap().push(m.to_owned()),
            sql_shard: 0,
            sql_shards: 1,
            image_pulls: &pulls2,
            record_timing: |_| {},
        },
    )
    .await
    .unwrap();
    let cat_calls = fix2.calls.lock().unwrap();
    assert!(!cat_calls.iter().any(|c| c.file == "node"));
    let cat_cargo: Vec<Vec<String>> = cat_calls
        .iter()
        .filter(|c| c.file == "cargo")
        .map(|c| c.args.clone())
        .collect();
    assert_eq!(
        cat_cargo,
        vec![
            expected_ops_args(&["--prepare-database-template"]),
            expected_ops_args(&["--native-rpc-catalogue"]),
            expected_ops_args(&["--generate-api-reference"]),
            expected_ops_args(&["--prepare-database-template", "--drop"]),
        ]
    );
    assert!(
        reports
            .lock()
            .unwrap()
            .iter()
            .any(|m| m.contains("catalogue and API reference"))
    );
}

#[tokio::test(flavor = "current_thread")]
async fn failure_cancellation_foreign_ownership_and_startup_failures_clean_safely() {
    let fixture_dir = sql_fixture_root(&repo_root());
    let root = fixture_dir.path().to_path_buf();
    for cancel in [false, true] {
        let pulls = Mutex::new(HashMap::new());
        let fix = SqlFixture::new(true, false, cancel, None);
        let err = run_pr_check(
            "sql",
            PrCheckOptions {
                cwd: &root,
                node_executable: "node",
                runner: &fix,
                docker: || async { Ok("unix:///fictional/docker.sock".to_owned()) },
                signal: Some(&fix.signal),
                report: |_| {},
                sql_shard: 0,
                sql_shards: 1,
                image_pulls: &pulls,
                record_timing: |_| {},
            },
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("fictional SQL failure"));
        assert_eq!(fix.calls.lock().unwrap().last().unwrap().args[0], "rm");
    }

    let pulls = Mutex::new(HashMap::new());
    let foreign = SqlFixture::new(true, true, false, None);
    let err = run_pr_check(
        "sql",
        PrCheckOptions {
            cwd: &root,
            node_executable: "node",
            runner: &foreign,
            docker: || async { Ok("unix:///fictional/docker.sock".to_owned()) },
            signal: Some(&foreign.signal),
            report: |_| {},
            sql_shard: 0,
            sql_shards: 1,
            image_pulls: &pulls,
            record_timing: |_| {},
        },
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("ownership differs"));
    assert!(
        !foreign
            .calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.args[0] == "rm")
    );

    for stage in ["pull", "run", "exec", "template"] {
        let pulls = Mutex::new(HashMap::new());
        let fix = SqlFixture::new(false, false, false, Some(stage));
        let err = run_pr_check(
            "sql",
            PrCheckOptions {
                cwd: &root,
                node_executable: "node",
                runner: &fix,
                docker: || async { Ok("unix:///fictional/docker.sock".to_owned()) },
                signal: Some(&fix.signal),
                report: |_| {},
                sql_shard: 0,
                sql_shards: 1,
                image_pulls: &pulls,
                record_timing: |_| {},
            },
        )
        .await
        .unwrap_err();
        assert!(
            err.to_string()
                .contains(&format!("fictional {stage} failure"))
        );
        assert_eq!(
            fix.calls.lock().unwrap().iter().any(|c| c.args[0] == "rm"),
            stage != "pull"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn sql_shards_share_pinned_pull_partition_suites_and_abort_peers_on_failure() {
    let fixture_dir = sql_fixture_root(&repo_root());
    let root = Arc::new(fixture_dir.path().to_path_buf());
    for fail in [true, false] {
        let fixtures: Vec<Arc<SqlFixture>> = (0..4)
            .map(|_| Arc::new(SqlFixture::new(false, false, false, fail.then_some("pull"))))
            .collect();
        let res = run_pr_sql_checks(4, None, {
            let fixtures = fixtures.clone();
            let root = Arc::clone(&root);
            move |shard, total, sig, pulls: Arc<ImagePullCache>| {
                let fix = Arc::clone(&fixtures[shard]);
                let root = Arc::clone(&root);
                async move {
                    run_pr_check(
                        "sql",
                        PrCheckOptions {
                            cwd: &root,
                            node_executable: "node",
                            runner: fix.as_ref(),
                            docker: || async { Ok("unix:///fictional/docker.sock".to_owned()) },
                            signal: Some(&sig),
                            report: |_| {},
                            sql_shard: shard,
                            sql_shards: total,
                            image_pulls: &pulls,
                            record_timing: |_| {},
                        },
                    )
                    .await
                }
            }
        })
        .await;
        assert_eq!(res.is_err(), fail);
        let docker_cmds: Vec<String> = fixtures
            .iter()
            .flat_map(|f| {
                f.calls
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|c| c.file == "docker")
                    .map(|c| c.args[0].clone())
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(docker_cmds.iter().filter(|a| *a == "pull").count(), 1);
        assert_eq!(
            docker_cmds.iter().filter(|a| *a == "run").count(),
            if fail { 0 } else { 4 }
        );
        if !fail {
            let plan = pr_check_plan(&root, "node").unwrap();
            let mut ran = BTreeSet::new();
            let mut count = 0usize;
            for f in &fixtures {
                for c in f.calls.lock().unwrap().iter() {
                    if c.file == "cargo"
                        && c.args.first().map(String::as_str) == Some("test")
                        && plan.sql.iter().any(|s| s.args == c.args)
                    {
                        assert!(ran.insert(c.args.clone()));
                        count += 1;
                    }
                }
            }
            assert_eq!(count, plan.sql.len());
            assert_eq!(ran.len(), plan.sql.len());
        }
    }

    let first_started = Arc::new(Notify::new());
    let peer_cleaned = Arc::new(Mutex::new(false));
    let err = run_pr_sql_checks(2, None, {
        let first_started = Arc::clone(&first_started);
        let peer_cleaned = Arc::clone(&peer_cleaned);
        move |shard, _, sig, _| {
            let first_started = Arc::clone(&first_started);
            let peer_cleaned = Arc::clone(&peer_cleaned);
            async move {
                if shard == 0 {
                    first_started.notify_one();
                    sig.aborted().await;
                    *peer_cleaned.lock().unwrap() = true;
                    return Err(CiError::Subprocess("peer cancelled".to_owned()));
                }
                first_started.notified().await;
                Err(CiError::Subprocess("fictional worker failed".to_owned()))
            }
        }
    })
    .await
    .unwrap_err();
    assert!(matches!(err, CiError::Aggregate(_, _)));
    assert!(*peer_cleaned.lock().unwrap());
}

#[test]
fn sql_shard_count_caps_at_four() {
    assert_eq!(pr_sql_shard_count(1).unwrap(), 1);
    assert_eq!(pr_sql_shard_count(2).unwrap(), 2);
    assert_eq!(pr_sql_shard_count(4).unwrap(), 4);
    assert_eq!(pr_sql_shard_count(16).unwrap(), 4);
    assert!(pr_sql_shard_count(0).is_err());
}
