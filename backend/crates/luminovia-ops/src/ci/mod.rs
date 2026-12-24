//! Unified CI, pull-request, and security-scan subcommand dispatcher for `luminovia-ci`.

pub mod change_scope;
pub mod github;
pub mod pr_auto_merge;
pub mod pr_auto_merge_inspect;
pub mod pr_auto_merge_policy;
pub mod pr_auto_merge_probe {
    //! Sealed GraphQL push-attribution reader and CI metadata probe for `luminovia-ci pr-auto-merge`.

    use super::github::{
        GitHubTransport, HttpMethod, PUSH_QUERY, REPO_PREFIX, REPOSITORY, RequestOptions,
        encode_uri_component,
    };
    use super::pr_auto_merge_policy::{
        Identity, current_identity_matches, invalid_resp, is_valid_login, req,
    };
    use super::{CiError, is_sha40, parse_positive_decimal, safe_positive_int};
    use serde_json::{Value, json};

    fn is_valid_node_id(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= 256
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'=' | b'-'))
    }

    /// Bind the actual GraphQL push event (when present) to the validated CI suite.
    pub async fn read_source_pusher<T: GitHubTransport>(
        transport: &T,
        run: &Value,
        head: &str,
    ) -> Result<Option<Identity>, CiError> {
        let suite_id = run.get("check_suite_id").and_then(safe_positive_int);
        let suite_node_id = run.get("check_suite_node_id").and_then(Value::as_str);
        let run_event = run.get("event").and_then(Value::as_str);
        req(is_sha40(head)
            && run.get("head_sha").and_then(Value::as_str) == Some(head)
            && run
                .get("repository")
                .and_then(|r| r.get("full_name"))
                .and_then(Value::as_str)
                == Some(REPOSITORY)
            && run.get("path").and_then(Value::as_str) == Some(".github/workflows/ci.yml")
            && matches!(
                run_event,
                Some("pull_request" | "push" | "workflow_dispatch")
            )
            && suite_id.is_some()
            && suite_node_id.is_some_and(is_valid_node_id))?;
        let (Some(suite_id), Some(suite_node_id)) = (suite_id, suite_node_id) else {
            return Err(invalid_resp());
        };
        let gql_body = json!({
            "query": PUSH_QUERY,
            "variables": { "id": suite_node_id }
        });
        let resp = transport
            .request(
                "/graphql",
                RequestOptions {
                    method: HttpMethod::Post,
                    body: Some(&gql_body),
                    allow_missing: false,
                },
            )
            .await?
            .ok_or_else(invalid_resp)?;
        if let Some(errors) = resp.get("errors") {
            req(errors.as_array().is_some_and(Vec::is_empty))?;
        }
        let suite = resp
            .get("data")
            .and_then(|d| d.get("node"))
            .ok_or_else(invalid_resp)?;
        req(
            suite.get("__typename").and_then(Value::as_str) == Some("CheckSuite")
                && suite.get("id").and_then(Value::as_str) == Some(suite_node_id)
                && suite.get("databaseId").and_then(safe_positive_int) == Some(suite_id)
                && suite
                    .get("commit")
                    .and_then(|c| c.get("oid"))
                    .and_then(Value::as_str)
                    == Some(head)
                && suite
                    .get("commit")
                    .and_then(|c| c.get("repository"))
                    .and_then(|r| r.get("nameWithOwner"))
                    .and_then(Value::as_str)
                    == Some(REPOSITORY),
        )?;
        let Some(push) = suite.get("push") else {
            return Err(invalid_resp());
        };
        if push.is_null() {
            return Ok(None);
        }
        let prev_sha = push.get("previousSha").ok_or_else(invalid_resp)?;
        req(push.get("nextSha").and_then(Value::as_str) == Some(head)
            && push
                .get("repository")
                .and_then(|r| r.get("nameWithOwner"))
                .and_then(Value::as_str)
                == Some(REPOSITORY)
            && (prev_sha.is_null() || prev_sha.as_str().is_some_and(is_sha40)))?;
        let actor = push.get("pusher").ok_or_else(invalid_resp)?;
        let typename = actor
            .get("__typename")
            .and_then(Value::as_str)
            .ok_or_else(invalid_resp)?;
        let login = actor
            .get("login")
            .and_then(Value::as_str)
            .ok_or_else(invalid_resp)?;
        let db_id = actor
            .get("databaseId")
            .and_then(safe_positive_int)
            .ok_or_else(invalid_resp)?;
        req(matches!(typename, "User" | "Bot") && is_valid_login(login, true))?;
        if typename == "User" {
            req(!(login.len() >= 5 && login[login.len() - 5..].eq_ignore_ascii_case("[bot]")))?;
            return Ok(Some(Identity {
                id: db_id,
                login: login.to_owned(),
                account_type: "User".to_owned(),
            }));
        }
        let bare = if login.len() >= 5 && login[login.len() - 5..].eq_ignore_ascii_case("[bot]") {
            &login[..login.len() - 5]
        } else {
            login
        };
        Ok(Some(Identity {
            id: db_id,
            login: format!("{bare}[bot]"),
            account_type: "Bot".to_owned(),
        }))
    }

    /// CI metadata-access probe only: validate one canonical `ci.yml` run and its REST pusher identity.
    pub async fn probe_source<T: GitHubTransport>(
        transport: &T,
        run_id: &str,
    ) -> Result<Value, CiError> {
        let parsed_id = parse_positive_decimal(run_id)
            .filter(|_| run_id.len() <= 16)
            .ok_or_else(invalid_resp)?;
        let run = transport
            .request(
                &format!("{REPO_PREFIX}/actions/runs/{run_id}"),
                RequestOptions::default(),
            )
            .await?
            .ok_or_else(invalid_resp)?;
        let head = run
            .get("head_sha")
            .and_then(Value::as_str)
            .filter(|s| is_sha40(s))
            .ok_or_else(invalid_resp)?;
        req(run.get("id").and_then(safe_positive_int) == Some(parsed_id))?;
        let suite_id = run
            .get("check_suite_id")
            .and_then(safe_positive_int)
            .ok_or_else(invalid_resp)?;
        let pusher = read_source_pusher(transport, &run, head).await?;
        if let Some(ref p) = pusher {
            let perm = transport
                .request(
                    &format!(
                        "{REPO_PREFIX}/collaborators/{}/permission",
                        encode_uri_component(&p.login)
                    ),
                    RequestOptions::default(),
                )
                .await?
                .ok_or_else(invalid_resp)?;
            let current = perm.get("user").ok_or_else(invalid_resp)?;
            req(current_identity_matches(current, p))?;
        }
        let mut obj = serde_json::Map::new();
        obj.insert("sourceProof".to_owned(), json!(true));
        obj.insert("runId".to_owned(), json!(parsed_id));
        obj.insert("suiteId".to_owned(), json!(suite_id));
        obj.insert("head".to_owned(), json!(head));
        obj.insert("pusherKnown".to_owned(), json!(pusher.is_some()));
        if let Some(p) = pusher {
            obj.insert("pusherId".to_owned(), json!(p.id));
        }
        Ok(Value::Object(obj))
    }
}
pub mod pr_check;
pub mod pr_check_runner;
pub mod pr_check_sql {
    //! Parallel SQL shard runner and CLI entrypoint for `luminovia-ci pr-check`.

    use super::pr_check::{ImagePullCache, PrCheckOptions, pr_sql_shard_count, run_pr_check};
    use super::pr_check_runner::{CancelSignal, SystemRunner, assert_local_docker};
    use super::{CiError, append_file_text};
    use std::collections::HashMap;
    use std::future::Future;
    use std::path::PathBuf;
    use std::process::ExitCode;
    use std::sync::{Arc, Mutex};
    use tokio::task::JoinSet;

    /// Run exhaustive SQL shards concurrently across separate owned PostgreSQL clusters.
    pub async fn run_pr_sql_checks<FWorker, FutWorker>(
        sql_shards: usize,
        external_signal: Option<CancelSignal>,
        worker: FWorker,
    ) -> Result<(), CiError>
    where
        FWorker: Fn(usize, usize, CancelSignal, Arc<ImagePullCache>) -> FutWorker + Send + Sync,
        FutWorker: Future<Output = Result<(), CiError>> + Send + 'static,
    {
        if !(1..=4).contains(&sql_shards) {
            return Err(CiError::InvalidInput(
                "Use one to four valid SQL shards.".to_owned(),
            ));
        }
        let cancellation = CancelSignal::new();
        if external_signal
            .as_ref()
            .is_some_and(CancelSignal::is_aborted)
        {
            cancellation.cancel();
        }
        let pulls = Arc::new(Mutex::new(HashMap::new()));
        let mut set = JoinSet::new();
        for shard in 0..sql_shards {
            let cancel_clone = cancellation.clone();
            let pulls_clone = Arc::clone(&pulls);
            let fut = worker(shard, sql_shards, cancel_clone.clone(), pulls_clone);
            set.spawn(async move {
                let res = fut.await;
                if res.is_err() {
                    cancel_clone.cancel();
                }
                res
            });
        }

        let mut failures = Vec::new();
        loop {
            tokio::select! {
                _ = async {
                    if let Some(ref ext) = external_signal {
                        ext.aborted().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                }, if !cancellation.is_aborted() => {
                    cancellation.cancel();
                }
                joined = set.join_next() => {
                    match joined {
                        None => break,
                        Some(Ok(Ok(()))) => {}
                        Some(Ok(Err(err))) => failures.push(err),
                        Some(Err(join_err)) => failures.push(CiError::Subprocess(format!("SQL worker panicked: {join_err}"))),
                    }
                }
            }
        }

        if !failures.is_empty() {
            let detail = failures
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ");
            return Err(CiError::Aggregate(format!(
                "PR SQL workers failed; owned cleanup completed or its errors are included. ({detail})"
            )));
        }
        if cancellation.is_aborted() {
            return Err(CiError::Subprocess("PR SQL checks cancelled.".to_owned()));
        }
        Ok(())
    }

    /// CLI entrypoint for `luminovia-ci pr-check <guards|sql|catalogue>`.
    pub async fn cli(args: &[String]) -> ExitCode {
        let [mode] = args else {
            eprintln!("Choose guards, sql or catalogue.");
            return ExitCode::FAILURE;
        };
        let cwd = match std::env::current_dir() {
            Ok(dir) => dir,
            Err(err) => {
                eprintln!("Unable to determine current directory: {err}");
                return ExitCode::FAILURE;
            }
        };

        let cancel = CancelSignal::new();
        let cancel_sig = cancel.clone();
        tokio::spawn(async move {
            #[cfg(unix)]
            {
                use tokio::signal::unix::{SignalKind, signal};
                let mut sigterm = signal(SignalKind::terminate()).ok();
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = async {
                        if let Some(ref mut s) = sigterm {
                            s.recv().await;
                        } else {
                            std::future::pending::<()>().await;
                        }
                    } => {}
                }
                cancel_sig.cancel();
            }
            #[cfg(not(unix))]
            {
                let _ = tokio::signal::ctrl_c().await;
                cancel_sig.cancel();
            }
        });

        let runner = Arc::new(SystemRunner);
        let summary_path = std::env::var_os("GITHUB_STEP_SUMMARY")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);

        let res = if mode == "sql" {
            let cpus = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1);
            match pr_sql_shard_count(cpus) {
                Ok(shards) => {
                    let cwd = Arc::new(cwd);
                    let summary_path = Arc::new(summary_path);
                    run_pr_sql_checks(shards, Some(cancel), move |shard, total, sig, pulls| {
                        let cwd = Arc::clone(&cwd);
                        let runner = Arc::clone(&runner);
                        let summary_path = Arc::clone(&summary_path);
                        async move {
                            run_pr_check(
                                "sql",
                                PrCheckOptions {
                                    cwd: &cwd,
                                    node_executable: "node",
                                    runner: runner.as_ref(),
                                    docker: || assert_local_docker(runner.as_ref(), &cwd),
                                    signal: Some(&sig),
                                    report: |msg| println!("{msg}"),
                                    sql_shard: shard,
                                    sql_shards: total,
                                    image_pulls: &pulls,
                                    record_timing: |t| {
                                        if let Some(ref path) = *summary_path {
                                            let _ = append_file_text(
                                                path,
                                                &format!(
                                                    "- SQL worker {}/{}: {} — {}s\n",
                                                    t.worker, t.workers, t.suite, t.seconds
                                                ),
                                            );
                                        }
                                    },
                                },
                            )
                            .await
                        }
                    })
                    .await
                }
                Err(err) => Err(err),
            }
        } else {
            let pulls = Mutex::new(HashMap::new());
            run_pr_check(
                mode,
                PrCheckOptions {
                    cwd: &cwd,
                    node_executable: "node",
                    runner: runner.as_ref(),
                    docker: || assert_local_docker(runner.as_ref(), &cwd),
                    signal: Some(&cancel),
                    report: |msg| println!("{msg}"),
                    sql_shard: 0,
                    sql_shards: 1,
                    image_pulls: &pulls,
                    record_timing: |_| {},
                },
            )
            .await
        };

        match res {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("{err}");
                ExitCode::FAILURE
            }
        }
    }
}
pub mod pr_metadata;
pub mod pr_previews;
pub mod pr_previews_cleanup;
pub mod security_inventory;
pub mod security_source_archive;
pub mod security_source_scan;

#[cfg(test)]
mod change_scope_tests;
#[cfg(test)]
mod change_scope_workflow_tests {
    //! Workflow evidence and non-PR/Git failure tests split from `change_scope_tests.rs`.

    use super::change_scope::{ScopeInputs, ScopeProfile, detect_change_scope_with};
    use super::change_scope_tests::{
        MergeGitFixture, PanicGit, base_sha, contrib_sha, draft_inputs, draft_payload, head_sha,
    };

    #[tokio::test(flavor = "current_thread")]
    async fn non_pr_events_and_git_failures_require_full() {
        for event_name in [
            Some("push"),
            Some("workflow_dispatch"),
            Some("schedule"),
            Some("pull_request_target"),
            Some(""),
            None,
        ] {
            let inputs = ScopeInputs {
                event_name: event_name.map(str::to_owned),
                expected_sha: Some(head_sha()),
                ..Default::default()
            };
            let decision = detect_change_scope_with(
                &inputs,
                |_| panic!("non-PR events do not read event files"),
                &PanicGit("non-PR events do not need Git"),
            )
            .await;
            assert_eq!(decision.profile, ScopeProfile::Full);
        }

        let head = head_sha();
        let base = base_sha();
        let contrib = contrib_sha();
        let payload_str = draft_payload(true, "synchronize").to_string();
        let scenarios = vec![
            MergeGitFixture {
                checkout: contrib.clone(),
                ..MergeGitFixture::new()
            },
            MergeGitFixture {
                parents: format!("{head} {base}\n"),
                ..MergeGitFixture::new()
            },
            MergeGitFixture {
                parents: format!("{head}\n"),
                ..MergeGitFixture::new()
            },
            MergeGitFixture {
                parents: format!("{head} {base} {contrib} {base}\n"),
                ..MergeGitFixture::new()
            },
            MergeGitFixture {
                parents: format!("{contrib} {base} {head}\n"),
                ..MergeGitFixture::new()
            },
            MergeGitFixture {
                parents: format!("{head} invalid {contrib}\n"),
                ..MergeGitFixture::new()
            },
            MergeGitFixture {
                diff: String::new(),
                ..MergeGitFixture::new()
            },
            MergeGitFixture {
                diff: "README.md".to_owned(),
                ..MergeGitFixture::new()
            },
            MergeGitFixture {
                fail_at: Some(1),
                ..MergeGitFixture::new()
            },
            MergeGitFixture {
                fail_at: Some(2),
                ..MergeGitFixture::new()
            },
            MergeGitFixture {
                fail_at: Some(3),
                ..MergeGitFixture::new()
            },
        ];
        for fixture in scenarios {
            let decision =
                detect_change_scope_with(&draft_inputs(), |_| Ok(payload_str.clone()), &fixture)
                    .await;
            assert_eq!(decision.profile, ScopeProfile::Full);
        }
    }

    #[test]
    fn independent_acceptance_phases_upload_distinct_safe_evidence_in_ci_workflow() {
        let ci_path = crate::repo_root().join(".github/workflows/ci.yml");
        let workflow = std::fs::read_to_string(&ci_path).unwrap();
        let mut names = Vec::new();
        for (job_name, step_id, suffix) in [
            ("verify", "application", "verify"),
            (
                "verify-browser",
                "browser",
                "browser-${{ matrix.browser-project }}",
            ),
        ] {
            let marker = format!("\n  {job_name}:\n");
            let start = workflow.find(&marker).unwrap();
            let after = &workflow[start + marker.len()..];
            let end = after
                .lines()
                .scan(0usize, |offset, line| {
                    let start_off = *offset;
                    *offset += line.len() + 1;
                    Some((start_off, line))
                })
                .find(|(_, line)| {
                    line.starts_with("  ")
                        && !line.starts_with("   ")
                        && !line.trim_start().is_empty()
                })
                .map_or(after.len(), |(off, _)| off);
            let job = &after[..end];

            let upload_marker =
                "      - name: Preserve actual functional and integration acceptance\n";
            assert_eq!(
                job.matches(upload_marker).count(),
                1,
                "{job_name} needs one unique evidence upload"
            );
            assert_eq!(
                job.matches(&format!("        id: {step_id}\n")).count(),
                1,
                "evidence gate must refer to unique step id"
            );
            let u_start = job.find(upload_marker).unwrap();
            let upload_tail = &job[u_start + upload_marker.len()..];
            let u_end = upload_tail
                .find("\n      - name:")
                .unwrap_or(upload_tail.len());
            let upload = &upload_tail[..u_end];
            let cond_line = upload
                .lines()
                .find(|line| line.starts_with("        if: "))
                .unwrap();
            assert!(cond_line.contains("always()"));
            assert!(cond_line.contains(&format!("steps.{step_id}.outcome == 'success'")));
            assert!(cond_line.contains(&format!("steps.{step_id}.outcome == 'failure'")));
            assert!(cond_line.contains(&format!("steps.{step_id}.outcome == 'cancelled'")));
            let name_line = upload
                .lines()
                .find(|line| line.starts_with("          name: "))
                .unwrap()
                .trim_start_matches("          name: ");
            assert_eq!(
                name_line,
                format!(
                    "portal-functional-acceptance-{suffix}-${{{{ github.run_id }}}}-${{{{ github.run_attempt }}}}"
                )
            );
            names.push(name_line.to_owned());
            assert!(upload.contains("          if-no-files-found: error\n"));
            assert!(upload.contains("          path: .local/tests/*/acceptance.json\n"));
            assert!(upload.contains("          include-hidden-files: true\n"));
        }
        assert_eq!(
            names
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            2
        );
    }
}
#[cfg(test)]
mod pr_auto_merge_cli_tests;
#[cfg(test)]
mod pr_auto_merge_provenance_tests;
#[cfg(test)]
mod pr_auto_merge_tests;
#[cfg(test)]
mod pr_check_tests;
#[cfg(test)]
mod pr_metadata_tests;
#[cfg(test)]
mod pr_previews_tests;
#[cfg(test)]
mod security_scans_tests {
    //! Unit tests ported from `scripts/runtime-security-scans.test.mjs`, plus git-archive extraction tests.

    use super::security_inventory::{deno_npm_components, deployed_images, verify_edge_inventory};
    use super::security_source_archive::{extract_git_archive, verify_snapshot};
    use super::security_source_scan::secret_fixture_key;
    use serde_json::{Value, json};
    use std::process::Command;

    #[test]
    fn source_scan_fixture_exceptions_follow_exact_bytes_and_path() {
        let match_key = |file: &str, content: &str, start: usize, end: usize| {
            secret_fixture_key(file, "fictional-example", content, start, end)
        };
        let original = match_key("tests/fixture.ts", "synthetic fixture\n", 1, 1).unwrap();
        assert_eq!(
            match_key("tests/fixture.ts", "\nsynthetic fixture\n", 2, 2).unwrap(),
            original
        );
        assert_ne!(
            match_key("tests/other.ts", "synthetic fixture\n", 1, 1).unwrap(),
            original
        );
        assert_ne!(
            match_key("tests/fixture.ts", "different value\n", 1, 1).unwrap(),
            original
        );
        assert_ne!(
            match_key("tests/fixture.ts", "synthetic fixture\nnew line\n", 1, 2).unwrap(),
            original
        );
        assert!(
            match_key("../outside.ts", "fictional", 1, 1)
                .unwrap_err()
                .to_string()
                .contains("finding path")
        );
        assert!(
            match_key("tests/fixture.ts", "fictional", 2, 2)
                .unwrap_err()
                .to_string()
                .contains("source span")
        );
    }

    #[test]
    fn deployed_image_scan_rejects_mutable_omitted_and_duplicate_service_pins() {
        let image = format!("test/library:1.0@sha256:{}", "a".repeat(64));
        let pinned = format!("services:\n  web:\n    image: {image}\n");
        assert_eq!(deployed_images(&pinned).unwrap(), vec![image.clone()]);
        assert!(
            deployed_images("services:\n  web:\n    image: test/library:latest\n")
                .unwrap_err()
                .to_string()
                .contains("immutable")
        );
        assert!(
            deployed_images(&format!("{pinned}    image: {image}\n"))
                .unwrap_err()
                .to_string()
                .contains("inventory")
        );
        assert!(
            deployed_images(&format!("{pinned}  another:\n    build: .\n"))
                .unwrap_err()
                .to_string()
                .contains("separate scan")
        );
    }

    #[test]
    fn edge_package_audit_includes_transitive_npm_dependencies_and_refuses_unsupported_inputs() {
        let lock = json!({
            "version": "5",
            "specifiers": { "npm:@example/edge@2.3.4": "2.3.4" },
            "npm": {
                "@example/edge@2.3.4": { "integrity": "sha512-AA==", "dependencies": ["fictional"] },
                "fictional@0.1.0": { "integrity": "sha512-BB==" }
            }
        });
        let purls: Vec<String> = deno_npm_components(&lock)
            .unwrap()
            .into_iter()
            .map(|c| c.purl)
            .collect();
        assert_eq!(
            purls,
            vec!["pkg:npm/%40example/edge@2.3.4", "pkg:npm/fictional@0.1.0"]
        );

        let mut with_jsr = lock.clone();
        with_jsr["jsr"] = json!({});
        assert!(
            deno_npm_components(&with_jsr)
                .unwrap_err()
                .to_string()
                .contains("Unsupported")
        );

        let mut bad_spec = lock.clone();
        bad_spec["specifiers"] = json!({ "npm:@example/edge@^2": "2.3.4" });
        assert!(
            deno_npm_components(&bad_spec)
                .unwrap_err()
                .to_string()
                .contains("exact npm version")
        );

        let mut empty_npm = lock;
        empty_npm["npm"] = json!({});
        assert!(
            deno_npm_components(&empty_npm)
                .unwrap_err()
                .to_string()
                .contains("exact npm version")
        );
    }

    #[test]
    fn edge_vulnerability_reports_prove_every_locked_package_was_seen() {
        let bom = json!({ "components": [{ "name": "@example/data", "version": "1.2.3" }] });
        let full = json!({
            "Results": [{
                "Class": "lang-pkgs",
                "Type": "node-pkg",
                "Packages": [{ "Name": "@example/data", "Version": "1.2.3" }]
            }]
        });
        assert!(verify_edge_inventory(&bom, &full).unwrap().is_empty());
        assert!(
            verify_edge_inventory(&bom, &json!({ "Results": [] }))
                .unwrap_err()
                .to_string()
                .contains("omits")
        );
        assert!(
            verify_edge_inventory(&json!({ "components": [] }), &full)
                .unwrap_err()
                .to_string()
                .contains("Empty")
        );
    }

    #[test]
    fn checked_in_compose_and_edge_manifests_pass_inventory_validation() {
        let root_buf = crate::repo_root();
        let root = root_buf.as_path();
        let lines = super::security_inventory::run_inventory(root, &["images".to_owned()]).unwrap();
        assert!(!lines.is_empty());
        let sbom =
            super::security_inventory::run_inventory(root, &["edge-sbom".to_owned()]).unwrap();
        let bom: Value = serde_json::from_str(&sbom[0]).unwrap();
        assert!(!bom["components"].as_array().unwrap().is_empty());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn extract_git_archive_and_verify_snapshot_handle_nested_and_long_paths() {
        let scratch = tempfile::Builder::new()
            .prefix("luminovia-git-archive-test-")
            .tempdir()
            .unwrap();
        let repo = scratch.path().join("repo");
        let dest = scratch.path().join("extracted");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&dest).unwrap();

        let run_git = |args: &[&str]| -> String {
            let out = Command::new("git")
                .args(args)
                .current_dir(&repo)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?} failed");
            String::from_utf8(out.stdout).unwrap()
        };
        run_git(&["init", "--quiet"]);
        run_git(&["config", "user.name", "Test"]);
        run_git(&["config", "user.email", "test@example.invalid"]);
        run_git(&["config", "core.autocrlf", "false"]);
        run_git(&["config", "core.eol", "lf"]);

        let long_dir = repo.join("a".repeat(60)).join("b".repeat(60));
        std::fs::create_dir_all(&long_dir).unwrap();
        std::fs::write(long_dir.join("nested-long-file.txt"), "hello world\n").unwrap();
        std::fs::write(repo.join("root.txt"), "root bytes\n").unwrap();

        run_git(&["add", "."]);
        run_git(&[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "-m",
            "fixture",
        ]);
        let rev = run_git(&["rev-parse", "HEAD"]).trim().to_owned();

        extract_git_archive(&repo, &rev, &dest).await.unwrap();
        verify_snapshot(&repo, &rev, &dest).await.unwrap();

        // Tampered extracted file must fail blob verification.
        std::fs::write(dest.join("root.txt"), "tampered\n").unwrap();
        assert!(
            verify_snapshot(&repo, &rev, &dest)
                .await
                .unwrap_err()
                .to_string()
                .contains("differs from its Git object")
        );
    }
}
use jiff::Timestamp;
use luminovia_domain::hex::is_lower_hex;
use serde_json::Value;
use std::ffi::OsString;
use std::fmt;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// JavaScript safe integer upper bound (`2^53 - 1`) preserved for JSON protocol compatibility.
pub const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

/// Subcommands supported by `luminovia-ci`.
pub const SUBCOMMANDS: &[&str] = &[
    "change-scope",
    "pr-check",
    "pr-auto-merge",
    "pr-metadata",
    "pr-previews",
    "security-inventory",
    "security-source-scan",
    "ts-bindings",
    "package-release",
];

/// Typed error for CI and PR automation subcommands.
#[derive(Debug)]
pub enum CiError {
    InvalidInput(String),
    GitHub(String),
    Git(String),
    Docker(String),
    Io(String),
    Json(String),
    Policy(String),
    Subprocess(String),
    SecurityScan(String),
    Aggregate(String),
}

impl fmt::Display for CiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(msg)
            | Self::GitHub(msg)
            | Self::Git(msg)
            | Self::Docker(msg)
            | Self::Io(msg)
            | Self::Json(msg)
            | Self::Policy(msg)
            | Self::Subprocess(msg)
            | Self::SecurityScan(msg)
            | Self::Aggregate(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for CiError {}

/// Return `true` when `s` is a 40-character lowercase hexadecimal Git SHA.
pub fn is_sha40(s: &str) -> bool {
    is_lower_hex(s, 40)
}

/// Extract a JSON safe positive integer (`1..=2^53-1`).
pub fn safe_positive_int(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .filter(|&n| (1..=MAX_SAFE_INTEGER).contains(&n))
}

/// Extract a JSON safe non-negative integer (`0..=2^53-1`).
pub fn safe_non_negative_int(value: &Value) -> Option<u64> {
    value.as_u64().filter(|&n| n <= MAX_SAFE_INTEGER)
}

/// Parse an exact positive base-10 integer string without leading zeroes (`^[1-9][0-9]*$`).
pub fn parse_positive_decimal(raw: &str) -> Option<u64> {
    let bytes = raw.as_bytes();
    if bytes.is_empty() || bytes[0] == b'0' || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    raw.parse::<u64>()
        .ok()
        .filter(|&n| (1..=MAX_SAFE_INTEGER).contains(&n))
}

/// Parse an ISO-8601/RFC-3339 timestamp (including minute-precision `YYYY-MM-DDTHH:MMZ`)
/// into Unix epoch milliseconds.
pub fn parse_github_timestamp_ms(raw: &str) -> Option<i64> {
    if let Ok(ts) = raw.parse::<Timestamp>() {
        return Some(ts.as_millisecond());
    }
    // Support minute-precision timestamps such as "2026-11-16T05:00Z" that `Date.parse` accepts.
    if let Some((date_part, rest)) = raw.split_once('T')
        && rest.matches(':').count() == 1
        && let Some((hm, tz)) = split_minute_tz(rest)
    {
        let normalized = format!("{date_part}T{hm}:00{tz}");
        return normalized
            .parse::<Timestamp>()
            .ok()
            .map(|ts| ts.as_millisecond());
    }
    None
}

fn split_minute_tz(rest: &str) -> Option<(&str, &str)> {
    if let Some(idx) = rest.find(['Z', '+', '-']) {
        Some((&rest[..idx], &rest[idx..]))
    } else {
        None
    }
}

/// Resolve `.github/labels.json` relative to the repository working directory.
pub fn resolve_labels_path() -> Result<PathBuf, CiError> {
    let direct = PathBuf::from(".github/labels.json");
    if direct.is_file() {
        return Ok(direct);
    }
    let cwd = std::env::current_dir()
        .map_err(|e| CiError::Io(format!("Unable to resolve working directory: {e}")))?;
    if cwd.file_name().is_some_and(|name| name == "backend") {
        let parent = cwd.join("../.github/labels.json");
        if parent.is_file() {
            return Ok(parent);
        }
    }
    Err(CiError::Io(
        "Unable to locate .github/labels.json.".to_owned(),
    ))
}

/// Append UTF-8 text to a file synchronously (for small CI summary/output files).
pub fn append_file_text(path: &Path, content: &str) -> Result<(), CiError> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| CiError::Io(format!("Failed to open {}: {e}", path.display())))?;
    file.write_all(content.as_bytes())
        .map_err(|e| CiError::Io(format!("Failed to append {}: {e}", path.display())))
}

/// Create or overwrite a file with restrictive `0o600` permissions on Unix.
pub fn write_private_file(path: &Path, content: &[u8]) -> Result<(), CiError> {
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(path)
        .map_err(|e| CiError::Io(format!("Failed to write {}: {e}", path.display())))?;
    file.write_all(content)
        .map_err(|e| CiError::Io(format!("Failed to write {}: {e}", path.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(|e| {
            CiError::Io(format!(
                "Failed to set permissions on {}: {e}",
                path.display()
            ))
        })?;
    }
    Ok(())
}

fn print_usage() {
    eprintln!("Usage: luminovia-ci <subcommand> [args...]\n\nSubcommands:");
    for cmd in SUBCOMMANDS {
        eprintln!("  {cmd}");
    }
}

/// Dispatches CLI arguments (excluding `argv[0]`) to the matching CI subcommand.
pub async fn run(args: &[OsString]) -> ExitCode {
    if let Some((cmd, raw_rest)) = args.split_first() {
        if cmd == "ts-bindings" {
            #[cfg(feature = "ts-bindings")]
            {
                return crate::ts_bindings::run_cli(raw_rest);
            }
            #[cfg(not(feature = "ts-bindings"))]
            {
                let _ = raw_rest;
                eprintln!("ts-bindings feature is required");
                return ExitCode::from(2);
            }
        }
        if cmd == "package-release" {
            let needs_prefix = !matches!(
                raw_rest.first().and_then(|s| s.to_str()),
                Some("--package-release" | "--help" | "-h")
            );
            if needs_prefix {
                let mut forwarded = Vec::with_capacity(raw_rest.len() + 1);
                forwarded.push(OsString::from("--package-release"));
                forwarded.extend(raw_rest.iter().cloned());
                return crate::package_cli::run_cli(&forwarded);
            }
            return crate::package_cli::run_cli(raw_rest);
        }
    }

    let mut parsed = Vec::with_capacity(args.len());
    for arg in args {
        let Some(s) = arg.to_str() else {
            eprintln!("arguments must be valid UTF-8");
            return ExitCode::FAILURE;
        };
        parsed.push(s.to_owned());
    }

    let Some((cmd, rest)) = parsed.split_first() else {
        print_usage();
        return ExitCode::FAILURE;
    };

    if cmd == "--help" || cmd == "-h" {
        print_usage();
        return ExitCode::SUCCESS;
    }

    match cmd.as_str() {
        "change-scope" => change_scope::cli(rest).await,
        "pr-check" => pr_check_sql::cli(rest).await,
        "pr-auto-merge" => pr_auto_merge::cli(rest).await,
        "pr-metadata" => pr_metadata::cli(rest).await,
        "pr-previews" => pr_previews::cli(rest).await,
        "security-inventory" => security_inventory::cli(rest),
        "security-source-scan" => security_source_scan::cli(rest).await,
        other => {
            eprintln!("unknown subcommand: {other}");
            print_usage();
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn help_and_unknown_subcommand_return_expected_exit_codes() {
        assert_eq!(run(&[OsString::from("--help")]).await, ExitCode::SUCCESS);
        assert_eq!(run(&[]).await, ExitCode::FAILURE);
        assert_eq!(
            run(&[OsString::from("--nonexistent")]).await,
            ExitCode::FAILURE
        );
        assert_eq!(SUBCOMMANDS.len(), 9);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn package_release_and_ts_bindings_dispatch() {
        assert_eq!(
            run(&[OsString::from("package-release"), OsString::from("--help")]).await,
            ExitCode::SUCCESS
        );
        assert_eq!(
            run(&[OsString::from("package-release")]).await,
            ExitCode::FAILURE
        );
        assert_eq!(
            run(&[
                OsString::from("package-release"),
                OsString::from("--package-release"),
            ])
            .await,
            ExitCode::FAILURE
        );
        #[cfg(not(feature = "ts-bindings"))]
        assert_eq!(
            run(&[OsString::from("ts-bindings"), OsString::from("--check")]).await,
            ExitCode::from(2)
        );
    }

    #[test]
    fn github_timestamp_parses_seconds_and_minute_precision() {
        assert!(parse_github_timestamp_ms("2026-11-16T04:00:00Z").is_some());
        assert!(parse_github_timestamp_ms("2026-11-16T05:00Z").is_some());
        assert!(parse_github_timestamp_ms("2026-11-16T03:00Z").is_some());
        assert!(
            parse_github_timestamp_ms("2026-11-16T05:00Z").unwrap()
                > parse_github_timestamp_ms("2026-11-16T04:00:00Z").unwrap()
        );
        assert!(parse_github_timestamp_ms("not-a-timestamp").is_none());
    }
}
