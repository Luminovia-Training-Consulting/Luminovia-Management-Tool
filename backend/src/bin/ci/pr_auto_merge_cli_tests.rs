//! End-to-end HTTP mock and workflow tests ported from `scripts/runtime-pr-auto-merge-cli.test.mjs`.

use super::github::{HttpMethod, PUSH_QUERY, REPO_PREFIX, REPOSITORY, ReqwestGitHubClient};
use super::pr_auto_merge::{AutoMergeMode, RoutedClient, parse_cli_args, run_cli_with};
use super::pr_auto_merge_tests::{default_acceptance_jobs, default_pr, native_rules};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const HEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const SOURCE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TESTED: &str = "cccccccccccccccccccccccccccccccccccccccc";
const COMMITTED: &str = "dddddddddddddddddddddddddddddddddddddddd";
const TREE: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const READ_TOKEN: &str = "fictional-cli-reader-credential";
const WRITE_TOKEN: &str = "fictional-cli-promotion-credential";

#[derive(Clone)]
struct HttpRoute {
    method: String,
    path: String,
    status: u16,
    body: Option<String>,
    after_merge: Option<String>,
}

impl HttpRoute {
    fn get(path: impl Into<String>, data: Value) -> Self {
        Self {
            method: "GET".to_owned(),
            path: path.into(),
            status: 200,
            body: Some(data.to_string()),
            after_merge: None,
        }
    }

    fn post(path: impl Into<String>, status: u16, data: Option<Value>) -> Self {
        Self {
            method: "POST".to_owned(),
            path: path.into(),
            status,
            body: data.map(|v| v.to_string()),
            after_merge: None,
        }
    }

    fn put(path: impl Into<String>, data: Value) -> Self {
        Self {
            method: "PUT".to_owned(),
            path: path.into(),
            status: 200,
            body: Some(data.to_string()),
            after_merge: None,
        }
    }
}

#[derive(Clone, Debug)]
struct RecordedCall {
    method: String,
    path: String,
    credential: String,
}

async fn spawn_api_server(
    routes: Vec<HttpRoute>,
) -> (
    String,
    Arc<Mutex<Vec<RecordedCall>>>,
    tokio::task::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let merged = Arc::new(Mutex::new(false));
    let handle = tokio::spawn({
        let recorded = Arc::clone(&recorded);
        let merged = Arc::clone(&merged);
        async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut raw = Vec::new();
                while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
                    let mut byte = [0u8; 1];
                    if socket.read_exact(&mut byte).await.is_err() {
                        break;
                    }
                    raw.push(byte[0]);
                }
                let header_end = raw
                    .windows(4)
                    .position(|w| w == b"\r\n\r\n")
                    .unwrap_or(raw.len());
                let header_str = String::from_utf8_lossy(&raw[..header_end]);
                let mut lines = header_str.lines();
                let req_line = lines.next().unwrap_or("");
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("").to_owned();
                let path = parts.next().unwrap_or("").to_owned();

                let mut auth = String::new();
                let mut content_len = 0usize;
                for line in lines {
                    if let Some((k, v)) = line.split_once(':') {
                        if k.eq_ignore_ascii_case("authorization") {
                            auth = v.trim().to_owned();
                        } else if k.eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
                let mut body_bytes = vec![0u8; content_len];
                if content_len > 0 {
                    let _ = socket.read_exact(&mut body_bytes).await;
                }
                let credential = if auth == format!("Bearer {READ_TOKEN}") {
                    "read"
                } else if auth == format!("Bearer {WRITE_TOKEN}") {
                    "promotion"
                } else {
                    "unexpected"
                };
                assert_eq!(
                    credential,
                    if method == "GET" || path == "/graphql" {
                        "read"
                    } else {
                        "promotion"
                    },
                    "{method} {path}"
                );
                recorded.lock().unwrap().push(RecordedCall {
                    method: method.clone(),
                    path: path.clone(),
                    credential: credential.to_owned(),
                });
                let matched = routes.iter().find(|r| r.method == method && r.path == path);
                let Some(route) = matched else {
                    let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
                    let _ = socket.write_all(resp.as_bytes()).await;
                    continue;
                };
                let is_merged = *merged.lock().unwrap();
                let payload = if is_merged && route.after_merge.is_some() {
                    route.after_merge.clone().unwrap()
                } else {
                    route.body.clone().unwrap_or_default()
                };
                if method == "PUT" && path.ends_with("/merge") {
                    *merged.lock().unwrap() = true;
                }
                let reason = match route.status {
                    200 => "OK",
                    204 => "No Content",
                    403 => "Forbidden",
                    _ => "Status",
                };
                let resp = format!(
                    "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    route.status,
                    reason,
                    payload.len(),
                    payload
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        }
    });
    (origin, recorded, handle)
}

fn build_routed(
    origin: &str,
    with_writer: bool,
) -> RoutedClient<ReqwestGitHubClient, ReqwestGitHubClient> {
    let reader = ReqwestGitHubClient::new_for_test(
        origin,
        READ_TOKEN,
        Duration::from_secs(5),
        true,
        "GitHub refused request",
    )
    .unwrap();
    let writer = with_writer.then(|| {
        ReqwestGitHubClient::new_for_test(
            origin,
            WRITE_TOKEN,
            Duration::from_secs(5),
            false,
            "GitHub refused request",
        )
        .unwrap()
    });
    RoutedClient::new(reader, writer)
}

fn ready_http_routes() -> Vec<HttpRoute> {
    let mut pr = default_pr();
    pr["base"]["sha"] = json!(HEAD);
    pr["head"]["sha"] = json!(SOURCE);
    pr["merge_commit_sha"] = json!(TESTED);
    pr["user"] = json!({ "id": 1, "type": "User", "login": "admin-author" });

    let checks: Vec<Value> = [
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
        "Isolated browser acceptance (desktop-chromium)",
        "Isolated browser acceptance (mobile-chromium)",
    ]
    .iter()
    .enumerate()
    .map(|(i, &name)| {
        let suite = if name == "PR metadata" {
            1002
        } else if name.starts_with("CodeQL (") || name == "Dependency review" {
            1001
        } else {
            1000
        };
        json!({
            "id": i + 1,
            "name": name,
            "status": "completed",
            "conclusion": "success",
            "head_sha": SOURCE,
            "app": { "id": if name == "CodeQL" { 57789 } else { 15368 } },
            "check_suite": { "id": suite },
            "started_at": "2026-11-16T04:00:00Z",
        })
    })
    .collect();
    let commit = |sha: &str| {
        json!({
            "sha": sha,
            "tree": { "sha": TREE },
            "parents": [{ "sha": HEAD }, { "sha": SOURCE }],
            "verification": { "verified": true, "reason": "valid" },
        })
    };

    let mut routes = vec![
        HttpRoute::get(
            format!(
                "{REPO_PREFIX}/pulls?state=open&base=main&sort=created&direction=asc&per_page=100&page=1"
            ),
            json!([pr]),
        ),
        HttpRoute {
            method: "GET".to_owned(),
            path: format!("{REPO_PREFIX}/pulls/31"),
            status: 200,
            body: Some(pr.to_string()),
            after_merge: Some(
                json!({
                    "number": 31, "state": "open", "draft": false,
                    "base": { "sha": HEAD, "ref": "main", "repo": { "full_name": REPOSITORY } },
                    "head": { "sha": SOURCE },
                    "merged": true,
                    "merge_commit_sha": COMMITTED
                })
                .to_string(),
            ),
        },
        HttpRoute::get(format!("{REPO_PREFIX}/rules/branches/main"), native_rules()),
        HttpRoute {
            method: "GET".to_owned(),
            path: format!("{REPO_PREFIX}/git/ref/heads/main"),
            status: 200,
            body: Some(json!({ "object": { "sha": HEAD } }).to_string()),
            after_merge: Some(json!({ "object": { "sha": COMMITTED } }).to_string()),
        },
        HttpRoute::get(
            format!("{REPO_PREFIX}/git/commits/{TESTED}"),
            commit(TESTED),
        ),
        HttpRoute::get(
            format!("{REPO_PREFIX}/git/commits/{COMMITTED}"),
            commit(COMMITTED),
        ),
        HttpRoute::get(
            format!("{REPO_PREFIX}/commits/{SOURCE}/check-runs?filter=all&per_page=100&page=1"),
            json!({ "check_runs": checks }),
        ),
        HttpRoute::get(
            format!("{REPO_PREFIX}/commits/{SOURCE}/status"),
            json!({ "total_count": 0, "statuses": [], "state": "pending" }),
        ),
        HttpRoute::get(
            format!("{REPO_PREFIX}/actions/runs/100/jobs?filter=all&per_page=100&page=1"),
            json!({ "total_count": 4, "jobs": default_acceptance_jobs(SOURCE, 100) }),
        ),
        HttpRoute::get(
            format!(
                "{REPO_PREFIX}/code-scanning/analyses?ref=refs%2Fpull%2F31%2Fmerge&per_page=100&page=1"
            ),
            json!([
                { "id": 300, "category": "/language:javascript-typescript", "analysis_key": ".github/workflows/security.yml:codeql", "commit_sha": TESTED, "error": "", "results_count": 0 },
                { "id": 301, "category": "/language:actions", "analysis_key": ".github/workflows/security.yml:codeql", "commit_sha": TESTED, "error": "", "results_count": 0 }
            ]),
        ),
        HttpRoute::post(
            "/graphql",
            200,
            Some(json!({
                "data": {
                    "node": {
                        "__typename": "CheckSuite",
                        "id": "CS_1000",
                        "databaseId": 1000,
                        "commit": { "oid": SOURCE, "repository": { "nameWithOwner": REPOSITORY } },
                        "push": {
                            "nextSha": SOURCE,
                            "previousSha": HEAD,
                            "repository": { "nameWithOwner": REPOSITORY },
                            "pusher": { "__typename": "User", "login": "source-writer", "databaseId": 20 }
                        }
                    }
                }
            })),
        ),
        HttpRoute::get(
            format!("{REPO_PREFIX}/pulls/31/reviews?per_page=100&page=1"),
            json!([{ "id": 1, "state": "APPROVED", "commit_id": SOURCE, "user": { "id": 99, "login": "reviewer", "type": "User" } }]),
        ),
        HttpRoute::get(
            format!("{REPO_PREFIX}/collaborators/source-writer/permission"),
            json!({ "permission": "write", "role_name": "write", "user": { "id": 20, "login": "source-writer", "type": "User" } }),
        ),
        HttpRoute::get(
            format!("{REPO_PREFIX}/collaborators/reviewer/permission"),
            json!({ "permission": "write", "role_name": "write", "user": { "id": 99, "login": "reviewer", "type": "User" } }),
        ),
        HttpRoute::get(
            format!("{REPO_PREFIX}/pulls?state=open&base=main&per_page=100&page=1"),
            json!([pr]),
        ),
        HttpRoute::put(
            format!("{REPO_PREFIX}/pulls/31/merge"),
            json!({ "merged": true, "sha": COMMITTED }),
        ),
        HttpRoute::get(
            format!("{REPO_PREFIX}/actions/runs/100"),
            json!({
                "id": 100,
                "head_sha": SOURCE,
                "repository": { "full_name": REPOSITORY },
                "path": ".github/workflows/ci.yml",
                "event": "pull_request",
                "check_suite_id": 1000,
                "check_suite_node_id": "CS_1000",
                "status": "in_progress",
                "conclusion": null,
            }),
        ),
    ];
    for (wf, suite_id) in [
        ("ci.yml", 1000),
        ("security.yml", 1001),
        ("pr-metadata.yml", 1002),
    ] {
        routes.push(HttpRoute::get(
            format!("{REPO_PREFIX}/actions/workflows/{wf}/runs?event=pull_request&head_sha={SOURCE}&per_page=100&page=1"),
            json!({ "workflow_runs": [{
                "id": 100, "run_attempt": 1, "path": format!(".github/workflows/{wf}"),
                "check_suite_id": suite_id, "check_suite_node_id": format!("CS_{suite_id}"),
                "event": "pull_request", "head_sha": SOURCE, "status": "completed", "conclusion": "success",
                "repository": { "full_name": REPOSITORY },
                "pull_requests": [{ "number": 31, "head": { "sha": SOURCE }, "base": { "ref": "main", "sha": HEAD } }]
            }]}),
        ));
    }
    for wf in ["ci.yml", "security.yml"] {
        routes.push(HttpRoute::get(
            format!("{REPO_PREFIX}/actions/workflows/{wf}/runs?branch=main&head_sha={HEAD}&per_page=100&page=1"),
            json!({ "workflow_runs": [{ "id": 100, "head_sha": HEAD, "head_branch": "main", "repository": { "full_name": REPOSITORY }, "path": format!(".github/workflows/{wf}"), "event": "workflow_dispatch", "status": "queued" }] }),
        ));
        routes.push(HttpRoute::get(
            format!("{REPO_PREFIX}/actions/workflows/{wf}/runs?branch=main&head_sha={COMMITTED}&per_page=100&page=1"),
            json!({ "workflow_runs": [] }),
        ));
        routes.push(HttpRoute::post(
            format!("{REPO_PREFIX}/actions/workflows/{wf}/dispatches"),
            204,
            None,
        ));
    }
    routes
}

#[test]
fn cli_arg_parser_rejects_mixed_and_unknown_arguments() {
    for bad in [
        vec!["--probe-source"],
        vec!["--probe-source", "100", "--apply"],
        vec!["--apply", "--probe-source", "100"],
        vec!["--probe-source", "100", "--unknown"],
        vec!["--has-work", "--apply"],
        vec!["--unknown"],
        vec!["--apply", "--apply"],
    ] {
        let owned: Vec<String> = bad.into_iter().map(str::to_owned).collect();
        assert!(parse_cli_args(&owned).is_err(), "{owned:?}");
    }
    assert_eq!(
        parse_cli_args(&[]).unwrap(),
        AutoMergeMode::Inspect { apply: false }
    );
    assert_eq!(
        parse_cli_args(&["--apply".to_owned()]).unwrap(),
        AutoMergeMode::Inspect { apply: true }
    );
    assert_eq!(
        parse_cli_args(&["--has-work".to_owned()]).unwrap(),
        AutoMergeMode::HasWork
    );
    assert_eq!(
        parse_cli_args(&["--probe-source".to_owned(), "100".to_owned()]).unwrap(),
        AutoMergeMode::ProbeSource("100".to_owned())
    );
}

#[tokio::test(flavor = "current_thread")]
async fn http_end_to_end_preflight_probe_and_apply_route_tokens_correctly() {
    let cat_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/labels.json");
    let catalogue: Value =
        serde_json::from_str(&std::fs::read_to_string(cat_path).unwrap()).unwrap();

    let (origin, recorded, server) = spawn_api_server(ready_http_routes()).await;
    let (out, err, ok) = run_cli_with(
        AutoMergeMode::HasWork,
        Some(REPOSITORY),
        build_routed(&origin, false),
        None,
    )
    .await
    .unwrap();
    assert!(ok && err.is_empty());
    assert_eq!(out, vec!["true"]);
    assert!(
        recorded
            .lock()
            .unwrap()
            .iter()
            .all(|c| c.credential == "read")
    );

    let (out, err, ok) = run_cli_with(
        AutoMergeMode::Inspect { apply: true },
        Some(REPOSITORY),
        build_routed(&origin, true),
        Some(&catalogue),
    )
    .await
    .unwrap();
    assert!(ok && err.is_empty());
    let parsed: Value = serde_json::from_str(&out[0]).unwrap();
    assert_eq!(parsed["nativeMerged"], json!(true));
    assert_eq!(parsed["merged"], json!(true));
    assert_eq!(parsed["commit"], json!(COMMITTED));
    let writes: Vec<RecordedCall> = recorded
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.credential == "promotion")
        .cloned()
        .collect();
    assert_eq!(writes.len(), 3);
    assert_eq!(writes[0].method, "PUT");
    assert_eq!(writes[0].path, format!("{REPO_PREFIX}/pulls/31/merge"));
    drop(server);

    let (origin2, recorded2, server2) = spawn_api_server(ready_http_routes()).await;
    let (out2, _, ok2) = run_cli_with(
        AutoMergeMode::ProbeSource("100".to_owned()),
        Some(REPOSITORY),
        build_routed(&origin2, false),
        None,
    )
    .await
    .unwrap();
    assert!(ok2);
    let proof: Value = serde_json::from_str(&out2[0]).unwrap();
    assert_eq!(proof["sourceProof"], json!(true));
    assert_eq!(proof["pusherId"], json!(20));
    assert!(
        recorded2
            .lock()
            .unwrap()
            .iter()
            .all(|c| c.credential == "read")
    );
    let _ = (HttpMethod::Get, PUSH_QUERY);
    drop(server2);
}

#[test]
fn auto_merge_and_ci_workflows_wire_rust_controller_without_leaks() {
    let am_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows/auto-merge.yml");
    let am = std::fs::read_to_string(am_path).unwrap();
    assert!(am.contains("luminovia-ci -- pr-auto-merge --has-work"));
    assert!(am.contains("luminovia-ci -- pr-auto-merge --apply"));
    assert!(am.contains("steps.app.outputs.configured == 'true'"));

    let ci_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows/ci.yml");
    let ci = std::fs::read_to_string(ci_path).unwrap();
    let quality = &ci[ci.find("  quality:").unwrap()..ci.find("  coverage:").unwrap()];
    assert!(quality.contains("actions: read"));
    assert!(quality.contains("checks: read"));
    assert!(quality.contains("contents: read"));
    assert!(quality.contains("pull-requests: read"));
    assert!(quality.contains("security-events: read"));
    assert!(quality.contains("statuses: read"));
    assert!(quality.contains("luminovia-ci -- pr-auto-merge --probe-source \"$GITHUB_RUN_ID\""));
    assert!(!quality.contains("PROMOTION_TOKEN"));
    assert!(!quality.contains("maintenance-signing"));
}
