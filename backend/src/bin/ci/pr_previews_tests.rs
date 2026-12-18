//! Unit tests ported from `scripts/runtime-pr-previews.test.mjs`.

use super::CiError;
use super::github::{GitHubTransport, HttpMethod, REPO_PREFIX, REPOSITORY, RequestOptions};
use super::parse_github_timestamp_ms;
use super::pr_previews::{PreviewContext, publish_pull_request_preview};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

const HEAD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const EXPECTED_JOBS: &[&str] = &[
    "Build",
    "Typecheck",
    "Lint",
    "Formatting",
    "Code quality",
    "Tests and coverage",
    "verify",
    "Actual isolated selfhost image compatibility",
    "PR preview package",
];

struct PreviewState {
    run: Value,
    newer_run: Option<Value>,
    pr: Value,
    pr_reads: usize,
    mutate_pr_on_second_read: bool,
    jobs: Vec<Value>,
    workflow: Value,
    artifacts: Vec<Value>,
    deployments: Vec<Value>,
    statuses: BTreeMap<u64, Vec<Value>>,
    writes: Vec<(String, Value)>,
    reads: Vec<String>,
    new_id: u64,
}

impl Default for PreviewState {
    fn default() -> Self {
        Self {
            run: json!({
                "id": 41,
                "workflow_id": 7,
                "run_attempt": 1,
                "event": "pull_request",
                "status": "completed",
                "conclusion": "success",
                "repository": { "full_name": REPOSITORY },
                "head_sha": HEAD,
                "head_branch": "feature/example",
                "pull_requests": [{ "number": 5 }],
            }),
            newer_run: None,
            pr: json!({
                "number": 5,
                "state": "open",
                "head": { "sha": HEAD, "repo": { "full_name": "external/fork" } },
                "base": { "repo": { "full_name": REPOSITORY } },
                "title": "$(touch /tmp/never-execute)",
                "body": "untrusted",
            }),
            pr_reads: 0,
            mutate_pr_on_second_read: false,
            jobs: EXPECTED_JOBS
                .iter()
                .map(|&name| json!({ "name": name, "conclusion": "success" }))
                .collect(),
            workflow: json!({ "name": "Portal checks", "path": ".github/workflows/ci.yml" }),
            artifacts: vec![json!({
                "id": 91,
                "name": "portal-pr-preview-41-1",
                "expired": false,
                "size_in_bytes": 12,
                "digest": format!("sha256:{}", "b".repeat(64)),
                "expires_at": "2026-11-23T10:00:00Z",
            })],
            deployments: Vec::new(),
            statuses: BTreeMap::new(),
            writes: Vec::new(),
            reads: Vec::new(),
            new_id: 70,
        }
    }
}

struct MockPreviewApi {
    state: Mutex<PreviewState>,
}

impl MockPreviewApi {
    fn new(state: PreviewState) -> Self {
        Self {
            state: Mutex::new(state),
        }
    }
}

impl GitHubTransport for MockPreviewApi {
    async fn request(
        &self,
        path: &str,
        options: RequestOptions<'_>,
    ) -> Result<Option<Value>, CiError> {
        let mut s = self.state.lock().unwrap();
        let route = path
            .strip_prefix(REPO_PREFIX)
            .unwrap()
            .split('?')
            .next()
            .unwrap();
        if options.method == HttpMethod::Post {
            let body = options.body.cloned().unwrap_or(Value::Null);
            s.writes.push((path.to_owned(), body.clone()));
            if route == "/deployments" {
                s.new_id += 1;
                let mut dep = body.as_object().unwrap().clone();
                dep.insert("id".to_owned(), json!(s.new_id));
                dep.insert("sha".to_owned(), body["ref"].clone());
                dep.insert("created_at".to_owned(), json!("2026-11-16T09:00:00Z"));
                let dep_val = Value::Object(dep);
                s.deployments.insert(0, dep_val.clone());
                return Ok(Some(dep_val));
            }
            if let Some(id_str) = route
                .strip_prefix("/deployments/")
                .and_then(|r| r.strip_suffix("/statuses"))
            {
                let id: u64 = id_str.parse().unwrap();
                s.statuses.entry(id).or_default().insert(0, body.clone());
                return Ok(Some(body));
            }
            panic!("Unexpected write: {route}");
        }
        s.reads.push(path.to_owned());
        if route == "/actions/runs/41" {
            return Ok(Some(s.run.clone()));
        }
        if route == "/actions/workflows/7" {
            return Ok(Some(s.workflow.clone()));
        }
        if route == "/actions/workflows/7/runs" {
            let list = match &s.newer_run {
                Some(newer) => vec![newer.clone(), s.run.clone()],
                None => vec![s.run.clone()],
            };
            return Ok(Some(json!({ "workflow_runs": list })));
        }
        if route == "/pulls/5" {
            s.pr_reads += 1;
            let mut pr = s.pr.clone();
            if s.mutate_pr_on_second_read && s.pr_reads > 1 {
                pr["head"]["sha"] = json!("c".repeat(40));
            }
            return Ok(Some(pr));
        }
        if route == format!("/commits/{HEAD}/pulls") {
            return Ok(Some(json!([{ "number": 5 }])));
        }
        if route == "/deployments" {
            return Ok(Some(Value::Array(s.deployments.clone())));
        }
        if let Some(id_str) = route
            .strip_prefix("/deployments/")
            .and_then(|r| r.strip_suffix("/statuses"))
        {
            let id: u64 = id_str.parse().unwrap();
            return Ok(Some(Value::Array(
                s.statuses.get(&id).cloned().unwrap_or_default(),
            )));
        }
        if route == "/actions/runs/41/attempts/1/jobs" {
            return Ok(Some(json!({ "jobs": s.jobs })));
        }
        if route == "/actions/runs/41/artifacts" {
            return Ok(Some(json!({ "artifacts": s.artifacts })));
        }
        if route == "/actions/artifacts/91" {
            return Ok(s.artifacts.first().cloned());
        }
        panic!("Unexpected read: {route}");
    }
}

fn default_event() -> Value {
    json!({
        "repository": { "full_name": REPOSITORY },
        "inputs": { "action": "publish", "run_id": "41", "run_attempt": "1" },
    })
}

fn now_ms() -> i64 {
    parse_github_timestamp_ms("2026-11-16T10:00:00Z").unwrap()
}

async fn run_publish(mock: &MockPreviewApi, event: &Value) -> Result<Vec<String>, CiError> {
    publish_pull_request_preview(
        PreviewContext {
            event,
            event_name: Some("workflow_dispatch"),
            current_ref: Some("refs/heads/main"),
            current_repository: Some(REPOSITORY),
            now_ms: now_ms(),
        },
        mock,
    )
    .await
}

#[tokio::test(flavor = "current_thread")]
async fn manual_publication_links_fork_pr_package_and_is_idempotent() {
    let mock = MockPreviewApi::new(PreviewState::default());
    let ev = default_event();
    let res = run_publish(&mock, &ev).await.unwrap();
    assert!(res[0].contains("no hosted website"));
    let count = {
        let s = mock.state.lock().unwrap();
        assert_eq!(s.deployments.len(), 1);
        let dep = &s.deployments[0];
        assert_eq!(dep["ref"], json!(HEAD));
        assert_eq!(dep["environment"], json!("pr-5-local-preview"));
        assert_eq!(dep["production_environment"], json!(false));
        assert_eq!(dep["transient_environment"], json!(true));
        let ready = &s.statuses.get(&dep["id"].as_u64().unwrap()).unwrap()[0];
        assert_eq!(ready["state"], json!("success"));
        assert_eq!(
            ready["environment_url"],
            json!(format!(
                "https://github.com/{REPOSITORY}/actions/runs/41/artifacts/91"
            ))
        );
        assert!(
            s.reads
                .iter()
                .all(|p| !p.contains("zip") && !p.contains("download") && !p.contains("archive"))
        );
        s.writes.len()
    };
    run_publish(&mock, &ev).await.unwrap();
    assert_eq!(mock.state.lock().unwrap().writes.len(), count);
}

#[tokio::test(flavor = "current_thread")]
async fn rejects_running_failed_runs_automatic_events_and_malformed_inputs() {
    for (status, conclusion) in [
        ("in_progress", Value::Null),
        ("completed", json!("failure")),
        ("completed", json!("cancelled")),
    ] {
        let mut s = PreviewState::default();
        s.run["status"] = json!(status);
        s.run["conclusion"] = conclusion;
        let mock = MockPreviewApi::new(s);
        assert!(run_publish(&mock, &default_event()).await.is_err());
        assert!(mock.state.lock().unwrap().writes.is_empty());
    }

    for event_name in ["workflow_run", "pull_request_target", "schedule", "push"] {
        let mock = MockPreviewApi::new(PreviewState::default());
        let ev = default_event();
        let err = publish_pull_request_preview(
            PreviewContext {
                event: &ev,
                event_name: Some(event_name),
                current_ref: Some("refs/heads/main"),
                current_repository: Some(REPOSITORY),
                now_ms: now_ms(),
            },
            &mock,
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("explicit manual dispatch"));
        assert!(mock.state.lock().unwrap().reads.is_empty());
    }

    for bad_val in [
        "",
        "0",
        "-1",
        "1.5",
        "01",
        "9007199254740992",
        "$(touch /tmp/never)",
    ] {
        let mock = MockPreviewApi::new(PreviewState::default());
        let ev = json!({
            "repository": { "full_name": REPOSITORY },
            "inputs": { "action": "publish", "run_id": bad_val, "run_attempt": "1" },
        });
        assert!(run_publish(&mock, &ev).await.is_err());
        assert!(mock.state.lock().unwrap().reads.is_empty());
    }
}

#[tokio::test(flavor = "current_thread")]
async fn stale_runs_fork_commit_pulls_and_missing_jobs_or_artifacts_behave_safely() {
    let mut s = PreviewState::default();
    s.run["pull_requests"] = json!([]);
    let mock = MockPreviewApi::new(s);
    run_publish(&mock, &default_event()).await.unwrap();
    assert!(
        mock.state
            .lock()
            .unwrap()
            .reads
            .iter()
            .any(|p| p.starts_with(&format!("{REPO_PREFIX}/commits/{HEAD}/pulls?")))
    );

    let mut s_old_head = PreviewState::default();
    s_old_head.pr["head"]["sha"] = json!("c".repeat(40));
    let mock = MockPreviewApi::new(s_old_head);
    run_publish(&mock, &default_event()).await.unwrap();
    assert!(mock.state.lock().unwrap().writes.is_empty());

    let mut s_bad_art = PreviewState::default();
    s_bad_art.artifacts[0]["expired"] = json!(true);
    let mock = MockPreviewApi::new(s_bad_art);
    assert!(run_publish(&mock, &default_event()).await.is_err());
    let s = mock.state.lock().unwrap();
    let dep_id = s.deployments[0]["id"].as_u64().unwrap();
    assert_eq!(
        s.statuses.get(&dep_id).unwrap()[0]["state"],
        json!("failure")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn pr_changed_during_publication_and_cleanup_handle_expiry_and_preserves_prod() {
    let s = PreviewState {
        mutate_pr_on_second_read: true,
        ..PreviewState::default()
    };
    let mock = MockPreviewApi::new(s);
    run_publish(&mock, &default_event()).await.unwrap();
    {
        let st = mock.state.lock().unwrap();
        let dep_id = st.deployments[0]["id"].as_u64().unwrap();
        assert_eq!(
            st.statuses.get(&dep_id).unwrap()[0]["state"],
            json!("inactive")
        );
        assert!(
            !st.writes
                .iter()
                .any(|(_, b)| b.get("state").and_then(Value::as_str) == Some("success"))
        );
    }

    let mock2 = MockPreviewApi::new(PreviewState::default());
    run_publish(&mock2, &default_event()).await.unwrap();
    {
        let mut st = mock2.state.lock().unwrap();
        st.deployments.push(json!({
            "id": 900,
            "task": "deploy",
            "environment": "production",
            "production_environment": true,
        }));
        st.pr["state"] = json!("closed");
    }
    let cleanup =
        json!({ "repository": { "full_name": REPOSITORY }, "inputs": { "action": "cleanup" } });
    run_publish(&mock2, &cleanup).await.unwrap();
    let st = mock2.state.lock().unwrap();
    let dep_id = st.deployments[0]["id"].as_u64().unwrap();
    assert_eq!(
        st.statuses.get(&dep_id).unwrap()[0]["state"],
        json!("inactive")
    );
    assert!(!st.statuses.contains_key(&900));
}

#[test]
fn preview_workflow_contract_stays_trusted_main_only() {
    let preview_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows/pr-previews.yml");
    let writer = std::fs::read_to_string(preview_path).unwrap();
    assert!(writer.contains("ref: ${{ github.event.repository.default_branch }}"));
    assert!(writer.contains("deployments: write"));
    assert!(writer.contains("workflow_dispatch:"));
    for bad in [
        "workflow_run:",
        "pull_request_target:",
        "schedule:",
        "secrets.",
        "npm ",
        "download-artifact@",
        "head.sha",
        "head_ref",
        "contents: write",
        "pull-requests: write",
    ] {
        assert!(!writer.contains(bad), "{bad}");
    }
}
