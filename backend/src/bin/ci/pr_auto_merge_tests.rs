//! Unit tests ported from `scripts/runtime-pr-auto-merge.test.mjs`.

use super::CiError;
use super::github::{GitHubTransport, HttpMethod, REPO_PREFIX, REPOSITORY, RequestOptions};
use super::pr_auto_merge::process_pull_request;
use super::pr_auto_merge_policy::MergeDecision;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

pub const HEAD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BASE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const MERGE: &str = "cccccccccccccccccccccccccccccccccccccccc";
pub const COMMITTED: &str = "dddddddddddddddddddddddddddddddddddddddd";
const TREE: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const STARTED: &str = "2026-11-16T04:00:00Z";

pub const REQUIRED_NAMES: &[&str] = &[
    "Build",
    "Typecheck",
    "Lint",
    "Formatting",
    "Code quality",
    "Tests and coverage",
    "verify",
    "Actual isolated selfhost image compatibility",
    "PR preview package",
    "PR metadata",
    "CodeQL (javascript-typescript)",
    "CodeQL (actions)",
    "Dependency review",
    "CodeQL",
];
pub const BROWSER_CHECKS: &[&str] = &[
    "Isolated browser acceptance (desktop-chromium)",
    "Isolated browser acceptance (mobile-chromium)",
];

pub fn load_catalogue() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/labels.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn workflow_for(name: &str) -> (&'static str, u64) {
    if name == "PR metadata" {
        ("pr-metadata.yml", 1002)
    } else if name.starts_with("CodeQL (") || name == "Dependency review" {
        ("security.yml", 1001)
    } else {
        ("ci.yml", 1000)
    }
}

pub fn native_rules() -> Value {
    let checks: Vec<Value> = REQUIRED_NAMES
        .iter()
        .map(|&context| {
            json!({
                "context": context,
                "integration_id": if context == "CodeQL" { 57789 } else { 15368 },
            })
        })
        .collect();
    json!([
        { "type": "deletion", "parameters": null },
        { "type": "non_fast_forward", "parameters": null },
        { "type": "required_signatures", "parameters": null },
        { "type": "required_deployments", "parameters": { "required_deployment_environments": [] } },
        { "type": "code_quality", "parameters": { "severity": "errors" } },
        {
            "type": "pull_request",
            "parameters": {
                "required_approving_review_count": 1,
                "require_last_push_approval": true,
                "required_review_thread_resolution": true,
                "dismiss_stale_reviews_on_push": true,
                "allowed_merge_methods": ["merge", "squash", "rebase"],
            }
        },
        {
            "type": "required_status_checks",
            "parameters": {
                "strict_required_status_checks_policy": true,
                "do_not_enforce_on_create": false,
                "required_status_checks": checks,
            }
        }
    ])
}

pub fn checks_for(sha: &str) -> Vec<Value> {
    REQUIRED_NAMES
        .iter()
        .chain(BROWSER_CHECKS.iter())
        .enumerate()
        .map(|(i, &name)| {
            let (_, suite_id) = workflow_for(name);
            json!({
                "id": i + 1,
                "name": name,
                "head_sha": sha,
                "app": { "id": if name == "CodeQL" { 57789 } else { 15368 } },
                "status": "completed",
                "conclusion": "success",
                "started_at": STARTED,
                "check_suite": { "id": suite_id },
            })
        })
        .collect()
}

pub fn default_pr() -> Value {
    json!({
        "number": 31,
        "state": "open",
        "draft": false,
        "base": { "sha": BASE, "ref": "main", "repo": { "full_name": REPOSITORY } },
        "head": { "sha": HEAD },
        "merge_commit_sha": MERGE,
        "mergeable": true,
        "mergeable_state": "clean",
        "user": { "login": "maintainer", "id": 1, "type": "User" },
        "labels": [
            { "name": "type:tests" },
            { "name": "area:github" },
            { "name": "risk:high" }
        ]
    })
}

pub fn default_run(workflow: &str, pr: &Value) -> Value {
    let (_, suite_id) = if workflow == "pr-metadata.yml" {
        ("pr-metadata.yml", 1002)
    } else if workflow == "security.yml" {
        ("security.yml", 1001)
    } else {
        ("ci.yml", 1000)
    };
    json!({
        "id": 100,
        "run_attempt": 1,
        "check_suite_id": suite_id,
        "check_suite_node_id": format!("CS_{suite_id}"),
        "repository": { "full_name": REPOSITORY },
        "path": format!(".github/workflows/{workflow}"),
        "event": "pull_request",
        "head_sha": pr["head"]["sha"],
        "status": "completed",
        "conclusion": "success",
        "actor": { "login": "maintainer", "id": 1, "type": "User" },
        "triggering_actor": { "login": "maintainer", "id": 1, "type": "User" },
        "run_started_at": STARTED,
        "pull_requests": [{
            "number": pr["number"],
            "head": { "sha": pr["head"]["sha"] },
            "base": { "sha": pr["base"]["sha"], "ref": "main" }
        }]
    })
}

pub fn default_push_response() -> Value {
    json!({
        "data": {
            "node": {
                "__typename": "CheckSuite",
                "id": "CS_1000",
                "databaseId": 1000,
                "commit": { "oid": HEAD, "repository": { "nameWithOwner": REPOSITORY } },
                "push": {
                    "nextSha": HEAD,
                    "previousSha": BASE,
                    "repository": { "nameWithOwner": REPOSITORY },
                    "pusher": { "__typename": "User", "login": "source-writer", "databaseId": 20 }
                }
            }
        }
    })
}

fn default_analyses(sha: &str) -> Vec<Value> {
    ["javascript-typescript", "actions"]
        .iter()
        .enumerate()
        .map(|(i, lang)| {
            json!({
                "id": 300 + i,
                "category": format!("/language:{lang}"),
                "analysis_key": ".github/workflows/security.yml:codeql",
                "commit_sha": sha,
                "error": "",
                "results_count": 0
            })
        })
        .collect()
}

fn default_git_commit(sha: &str) -> Value {
    json!({
        "sha": sha,
        "parents": [{ "sha": BASE }, { "sha": HEAD }],
        "tree": { "sha": TREE },
        "verification": { "verified": true, "reason": "valid" }
    })
}

pub fn default_acceptance_jobs(sha: &str, run_id: u64) -> Vec<Value> {
    let checks = checks_for(sha);
    [
        ("verify", "Complete isolated local verification"),
        (
            "Actual isolated selfhost image compatibility",
            "Complete isolated native selfhost verification",
        ),
        (
            "Isolated browser acceptance (desktop-chromium)",
            "Complete isolated browser acceptance",
        ),
        (
            "Isolated browser acceptance (mobile-chromium)",
            "Complete isolated browser acceptance",
        ),
    ]
    .iter()
    .enumerate()
    .map(|(idx, &(name, step))| {
        let cid = checks.iter().find(|c| c["name"] == name).unwrap()["id"]
            .as_u64()
            .unwrap();
        json!({
            "id": 7001 + idx,
            "run_id": run_id,
            "run_url": format!("https://api.github.com{REPO_PREFIX}/actions/runs/{run_id}"),
            "run_attempt": 1,
            "head_sha": sha,
            "name": name,
            "status": "completed",
            "conclusion": "success",
            "check_run_url": format!("https://api.github.com{REPO_PREFIX}/check-runs/{cid}"),
            "steps": [{ "name": step, "number": 7, "status": "completed", "conclusion": "success" }]
        })
    })
    .collect()
}

pub struct MockState {
    pub pr: Value,
    pub inspections: Vec<Value>,
    pub inspection_idx: usize,
    pub rules: Value,
    pub rule_inspections: Vec<Value>,
    pub initial_main: String,
    pub final_main: String,
    pub did_merge: bool,
    pub checks: Vec<Value>,
    pub statuses: Value,
    pub merge_commit: Value,
    pub actual_commit: Value,
    pub commit_error: bool,
    pub runs: BTreeMap<String, Vec<Value>>,
    pub jobs: Vec<Value>,
    pub job_inspections: Vec<Vec<Value>>,
    pub analyses: Vec<Value>,
    pub graphql: Value,
    pub graphql_inspections: Vec<Value>,
    pub reviews: Vec<Value>,
    pub review_inspections: Vec<Vec<Value>>,
    pub permissions: BTreeMap<String, Value>,
    pub permission_inspections: Vec<BTreeMap<String, Value>>,
    pub open_pulls: Option<Vec<Value>>,
    pub compare_status: String,
    pub native_error: Option<String>,
    pub lost_merge_response: bool,
    pub observed_override: Option<Value>,
    pub observed_error: bool,
    pub main_runs: BTreeMap<String, Vec<Value>>,
    pub dispatch_failures: BTreeMap<String, usize>,
    pub calls: Vec<(HttpMethod, String, Option<Value>)>,
    pub total_count_delta_on_page2: bool,
}

impl Default for MockState {
    fn default() -> Self {
        let pr = default_pr();
        let mut runs = BTreeMap::new();
        for wf in ["ci.yml", "security.yml", "pr-metadata.yml"] {
            runs.insert(wf.to_owned(), vec![default_run(wf, &pr)]);
        }
        let mut permissions = BTreeMap::new();
        permissions.insert(
            "source-writer".to_owned(),
            json!({ "permission": "write", "role_name": "write", "user": { "id": 20, "login": "source-writer", "type": "User" } }),
        );
        permissions.insert(
            "reviewer".to_owned(),
            json!({ "permission": "write", "role_name": "write", "user": { "id": 99, "login": "reviewer", "type": "User" } }),
        );
        permissions.insert(
            "maintainer".to_owned(),
            json!({ "permission": "write", "role_name": "write", "user": { "id": 1, "login": "maintainer", "type": "User" } }),
        );
        Self {
            pr,
            inspections: Vec::new(),
            inspection_idx: 0,
            rules: native_rules(),
            rule_inspections: Vec::new(),
            initial_main: BASE.to_owned(),
            final_main: COMMITTED.to_owned(),
            did_merge: false,
            checks: checks_for(HEAD),
            statuses: json!({ "total_count": 0, "state": "pending", "statuses": [] }),
            merge_commit: default_git_commit(MERGE),
            actual_commit: default_git_commit(COMMITTED),
            commit_error: false,
            runs,
            jobs: default_acceptance_jobs(HEAD, 100),
            job_inspections: Vec::new(),
            analyses: Vec::new(),
            graphql: default_push_response(),
            graphql_inspections: Vec::new(),
            reviews: vec![json!({
                "id": 1,
                "user": { "login": "reviewer", "id": 99, "type": "User" },
                "state": "APPROVED",
                "commit_id": HEAD
            })],
            review_inspections: Vec::new(),
            permissions,
            permission_inspections: Vec::new(),
            open_pulls: None,
            compare_status: "diverged".to_owned(),
            native_error: None,
            lost_merge_response: false,
            observed_override: None,
            observed_error: false,
            main_runs: BTreeMap::new(),
            dispatch_failures: BTreeMap::new(),
            calls: Vec::new(),
            total_count_delta_on_page2: false,
        }
    }
}

pub struct MockGitHub {
    pub state: Mutex<MockState>,
}

impl MockGitHub {
    pub fn new(state: MockState) -> Self {
        Self {
            state: Mutex::new(state),
        }
    }

    pub fn writes(&self) -> Vec<(HttpMethod, String, Option<Value>)> {
        self.state
            .lock()
            .unwrap()
            .calls
            .iter()
            .filter(|(m, p, _)| *m != HttpMethod::Get && p != "/graphql")
            .cloned()
            .collect()
    }

    pub fn calls(&self) -> Vec<(HttpMethod, String, Option<Value>)> {
        self.state.lock().unwrap().calls.clone()
    }
}

impl GitHubTransport for MockGitHub {
    async fn request(
        &self,
        path: &str,
        options: RequestOptions<'_>,
    ) -> Result<Option<Value>, CiError> {
        let mut s = self.state.lock().unwrap();
        s.calls
            .push((options.method, path.to_owned(), options.body.cloned()));
        if path == "/graphql" {
            assert_eq!(options.method, HttpMethod::Post);
            let idx = s.inspection_idx.saturating_sub(1);
            let val = s
                .graphql_inspections
                .get(idx)
                .cloned()
                .unwrap_or_else(|| s.graphql.clone());
            return Ok(Some(val));
        }
        let (raw_route, query) = path.split_once('?').unwrap_or((path, ""));
        let route = raw_route.strip_prefix(REPO_PREFIX).unwrap();
        let page: usize = query
            .split('&')
            .find_map(|kv| kv.strip_prefix("page="))
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);

        if route == "/pulls/31" && options.method == HttpMethod::Get {
            if s.did_merge {
                if s.observed_error {
                    return Err(CiError::GitHub("Fictional readback failure".to_owned()));
                }
                if let Some(obs) = &s.observed_override {
                    return Ok(Some(obs.clone()));
                }
                let mut merged_pr = s.pr.clone();
                merged_pr["merged"] = json!(true);
                merged_pr["merge_commit_sha"] = json!(COMMITTED);
                return Ok(Some(merged_pr));
            }
            let idx = s.inspection_idx;
            s.inspection_idx += 1;
            if let Some(next_pr) = s.inspections.get(idx).cloned() {
                s.pr = next_pr;
            }
            return Ok(Some(s.pr.clone()));
        }
        if route == "/rules/branches/main" {
            let idx = s.inspection_idx.saturating_sub(1);
            return Ok(Some(
                s.rule_inspections
                    .get(idx)
                    .cloned()
                    .unwrap_or_else(|| s.rules.clone()),
            ));
        }
        if route == "/git/ref/heads/main" {
            let sha = if s.did_merge {
                s.final_main.clone()
            } else {
                s.initial_main.clone()
            };
            return Ok(Some(json!({ "object": { "sha": sha } })));
        }
        if route == format!("/git/commits/{COMMITTED}") {
            if s.commit_error {
                return Err(CiError::GitHub("Fictional commit read failure".to_owned()));
            }
            return Ok(Some(s.actual_commit.clone()));
        }
        if route.starts_with("/git/commits/") {
            return Ok(Some(s.merge_commit.clone()));
        }
        if route.ends_with("/check-runs") {
            let slice: Vec<Value> = s
                .checks
                .iter()
                .skip((page - 1) * 100)
                .take(100)
                .cloned()
                .collect();
            return Ok(Some(json!({ "check_runs": slice })));
        }
        if route.ends_with("/status") {
            return Ok(Some(s.statuses.clone()));
        }
        if let Some(wf) = route
            .strip_prefix("/actions/workflows/")
            .and_then(|r| r.strip_suffix("/runs"))
        {
            let all = if query.contains("branch=main") {
                s.main_runs.get(wf).cloned().unwrap_or_default()
            } else {
                s.runs.get(wf).cloned().unwrap_or_default()
            };
            let slice: Vec<Value> = all
                .iter()
                .skip((page - 1) * 100)
                .take(100)
                .cloned()
                .collect();
            return Ok(Some(
                json!({ "total_count": all.len(), "workflow_runs": slice }),
            ));
        }
        if route.starts_with("/actions/runs/") && route.ends_with("/jobs") {
            assert!(query.contains("filter=all"));
            let idx = s.inspection_idx.saturating_sub(1);
            let all = s
                .job_inspections
                .get(idx)
                .cloned()
                .unwrap_or_else(|| s.jobs.clone());
            let mut total = all.len();
            if s.total_count_delta_on_page2 && page == 2 {
                total += 1;
            }
            let slice: Vec<Value> = all
                .iter()
                .skip((page - 1) * 100)
                .take(100)
                .cloned()
                .collect();
            return Ok(Some(json!({ "total_count": total, "jobs": slice })));
        }
        if route == "/code-scanning/analyses" {
            let merge_sha = s.pr["merge_commit_sha"].as_str().unwrap_or(MERGE);
            let analyses = if s.analyses.is_empty() {
                default_analyses(merge_sha)
            } else {
                s.analyses.clone()
            };
            return Ok(Some(Value::Array(analyses)));
        }
        if route == "/actions/runs/100" {
            return Ok(Some(default_run("ci.yml", &s.pr)));
        }
        if route == "/pulls/31/reviews" {
            let idx = s.inspection_idx.saturating_sub(1);
            let all = s
                .review_inspections
                .get(idx)
                .cloned()
                .unwrap_or_else(|| s.reviews.clone());
            return Ok(Some(Value::Array(all)));
        }
        if let Some(enc_login) = route
            .strip_prefix("/collaborators/")
            .and_then(|r| r.strip_suffix("/permission"))
        {
            let login = enc_login
                .replace("%5B", "[")
                .replace("%5D", "]")
                .to_ascii_lowercase();
            let idx = s.inspection_idx.saturating_sub(1);
            let perm = s
                .permission_inspections
                .get(idx)
                .and_then(|m| m.get(&login))
                .or_else(|| s.permissions.get(&login))
                .cloned()
                .unwrap_or_else(|| json!({ "permission": "none", "user": Value::Null }));
            return Ok(Some(perm));
        }
        if route == "/pulls" {
            let list = s.open_pulls.clone().unwrap_or_else(|| vec![s.pr.clone()]);
            return Ok(Some(Value::Array(list)));
        }
        if route.starts_with("/compare/") {
            return Ok(Some(json!({ "status": s.compare_status })));
        }
        if route == "/pulls/31/merge" && options.method == HttpMethod::Put {
            if let Some(err) = &s.native_error {
                return Err(CiError::GitHub(err.clone()));
            }
            s.did_merge = true;
            if s.lost_merge_response {
                return Err(CiError::GitHub("Fictional lost native response".to_owned()));
            }
            return Ok(Some(json!({ "merged": true, "sha": COMMITTED })));
        }
        if let Some(wf) = route
            .strip_prefix("/actions/workflows/")
            .and_then(|r| r.strip_suffix("/dispatches"))
            && options.method == HttpMethod::Post
        {
            if let Some(left) = s.dispatch_failures.get_mut(wf)
                && *left > 0
            {
                *left -= 1;
                return Err(CiError::GitHub("Fictional dispatch failure".to_owned()));
            }
            let current_main = if s.did_merge {
                s.final_main.clone()
            } else {
                s.initial_main.clone()
            };
            s.main_runs.entry(wf.to_owned()).or_default().push(json!({
                "id": 500,
                "head_sha": current_main,
                "head_branch": "main",
                "repository": { "full_name": REPOSITORY },
                "path": format!(".github/workflows/{wf}"),
                "event": "push",
                "status": "queued"
            }));
            return Ok(None);
        }
        panic!(
            "Unexpected fixture API request: {:?} {path}",
            options.method
        );
    }
}

pub async fn assert_blocked(state: MockState, reason: &'static str) -> MockGitHub {
    let cat = load_catalogue();
    let mock = MockGitHub::new(state);
    let decision = process_pull_request(&mock, 31, &cat, true).await.unwrap();
    assert_eq!(decision, MergeDecision::Blocked { reason });
    assert!(mock.writes().is_empty());
    mock
}
