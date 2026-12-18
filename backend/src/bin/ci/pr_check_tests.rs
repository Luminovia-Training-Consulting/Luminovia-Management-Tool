//! Unit tests ported from `scripts/runtime-ci-pr-check.test.mjs`.

use super::CiError;
use super::pr_check::{
    ImagePullCache, PrCheckOptions, pr_check_plan, pr_sql_shard_count, run_pr_check,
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
        if file == "node" {
            let tok = self.token.lock().unwrap().clone().unwrap();
            assert_eq!(
                options.env.get("PORTAL_DB_CONTAINER").map(String::as_str),
                Some(format!("supabase_db_luminovia-portal-test-{tok}").as_str())
            );
            if first == "scripts/testing/prepare-database-template.mjs" {
                if args.get(1).map(String::as_str) == Some("--drop") {
                    return Ok(String::new());
                }
                *self.prepared.lock().unwrap() = true;
                if self.fail_startup == Some("template") {
                    return Err(CiError::Subprocess("fictional template failure".to_owned()));
                }
            } else if matches!(
                first,
                "scripts/native-rpc-catalogue.mjs" | "scripts/generate-api-reference.mjs"
            ) {
                assert!(*self.prepared.lock().unwrap());
            } else if first == "scripts/db-rpc-tests.mjs" || first.ends_with("-db-tests.mjs") {
                assert!(*self.prepared.lock().unwrap());
                if self.cancel_on_suite {
                    self.signal.cancel();
                }
                if self.fail_suite || self.cancel_on_suite {
                    return Err(CiError::Subprocess("fictional SQL failure".to_owned()));
                }
            }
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
        Ok(String::new())
    }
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
    let scripts_dir = dir.path().join("scripts");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    for name in [
        "db-rpc-tests.mjs",
        "alpha-db-tests.mjs",
        "beta-db-tests.mjs",
        "gamma-db-tests.mjs",
    ] {
        std::fs::write(scripts_dir.join(name), "").unwrap();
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
    let mut entries: Vec<String> = std::fs::read_dir(root.join("scripts"))
        .unwrap()
        .filter_map(|e| {
            e.ok()
                .and_then(|d| d.file_name().to_str().map(str::to_owned))
        })
        .collect();
    entries.sort();
    let mut expected_sql = Vec::new();
    if root.join("scripts/db-rpc-tests.mjs").exists() {
        expected_sql.push("scripts/db-rpc-tests.mjs".to_owned());
    }
    expected_sql.extend(
        entries
            .iter()
            .filter(|n| n.ends_with("-db-tests.mjs"))
            .map(|n| format!("scripts/{n}")),
    );
    assert_eq!(plan.sql, expected_sql);
    let args: Vec<&str> = plan
        .guards
        .iter()
        .flat_map(|(_, a)| a.iter().map(String::as_str))
        .collect();
    assert!(args.contains(&"--audit-level=low"));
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
        let node_scripts: Vec<&str> = calls
            .iter()
            .filter(|c| c.file == "node")
            .map(|c| c.args[0].as_str())
            .collect();
        let expected_plan = pr_check_plan(&root, "node").unwrap();
        let mut expected_node = vec!["scripts/testing/prepare-database-template.mjs"];
        expected_node.extend(expected_plan.sql.iter().map(String::as_str));
        expected_node.push("scripts/testing/prepare-database-template.mjs");
        assert_eq!(node_scripts, expected_node);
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
    let cat_scripts: Vec<String> = fix2
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.file == "node")
        .map(|c| c.args[0].clone())
        .collect();
    assert_eq!(
        cat_scripts,
        vec![
            "scripts/testing/prepare-database-template.mjs",
            "scripts/native-rpc-catalogue.mjs",
            "scripts/generate-api-reference.mjs",
            "scripts/testing/prepare-database-template.mjs",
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
        let cmds: Vec<String> = fixtures
            .iter()
            .flat_map(|f| {
                f.calls
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|c| c.args[0].clone())
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(cmds.iter().filter(|a| *a == "pull").count(), 1);
        assert_eq!(
            cmds.iter().filter(|a| *a == "run").count(),
            if fail { 0 } else { 4 }
        );
        if !fail {
            let plan = pr_check_plan(&root, "node").unwrap();
            let mut ran = BTreeSet::new();
            let mut count = 0usize;
            for f in &fixtures {
                for c in f.calls.lock().unwrap().iter() {
                    if c.file == "node" && plan.sql.contains(&c.args[0]) {
                        assert!(ran.insert(c.args[0].clone()));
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
