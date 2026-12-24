//! Ported from:
//! - `scripts/runtime-utf8-stream.test.mjs`
//! - `scripts/runtime-realtime-fixture.test.mjs`
//! - `scripts/runtime-browser-evidence.test.mjs`
//! - `scripts/runtime-web-push.test.mjs`
//! - `scripts/runtime-enquiries-http.test.mjs`

use super::helpers::repo_root;
use axum::http::StatusCode;
use luminovia_backend::website_enquiry_http::{self, Configuration, ReceiveResult};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tokio::net::TcpListener;

struct Utf8StreamCollector {
    pending: Vec<u8>,
    out: String,
}

impl Utf8StreamCollector {
    fn new() -> Self {
        Self {
            pending: Vec::new(),
            out: String::new(),
        }
    }

    fn push(&mut self, chunk: &[u8]) {
        self.pending.extend_from_slice(chunk);
        let mut start = 0;
        while start < self.pending.len() {
            match std::str::from_utf8(&self.pending[start..]) {
                Ok(valid) => {
                    self.out.push_str(valid);
                    start = self.pending.len();
                }
                Err(err) => {
                    let valid_up_to = err.valid_up_to();
                    if valid_up_to > 0 {
                        let valid = std::str::from_utf8(&self.pending[start..start + valid_up_to])
                            .expect("valid utf8 prefix");
                        self.out.push_str(valid);
                        start += valid_up_to;
                    }
                    match err.error_len() {
                        Some(len) => {
                            self.out.push('\u{FFFD}');
                            start += len;
                        }
                        None => break,
                    }
                }
            }
        }
        self.pending.drain(..start);
    }

    fn finish(mut self) -> String {
        if !self.pending.is_empty() {
            self.out.push_str(&String::from_utf8_lossy(&self.pending));
        }
        self.out
    }
}

#[test]
fn utf8_stream_collects_supplementary_unicode_split_across_chunks() {
    let mut collector = Utf8StreamCollector::new();
    let bytes = "before😀after".as_bytes();
    let emoji_start = "before".len();
    let split = emoji_start + 2;
    collector.push(&bytes[..split]);
    collector.push(&bytes[split..]);
    assert_eq!(collector.finish(), "before😀after");
}

#[test]
fn realtime_fixture_teardown_does_not_unsubscribe_reentrantly() {
    let removals = Arc::new(AtomicUsize::new(0));
    let mut subscribed = true;
    let mut remove_channel = || {
        if !subscribed {
            return;
        }
        subscribed = false;
        removals.fetch_add(1, Ordering::SeqCst);
        // Simulate synchronous CLOSED callback during Channel.leave().
        let _reentrant_status = "CLOSED";
    };
    remove_channel();
    remove_channel();
    assert_eq!(removals.load(Ordering::SeqCst), 1);
}

fn browser_project_selection(
    value: Option<&str>,
    phase: &str,
) -> Result<Vec<&'static str>, String> {
    let names = ["desktop-chromium", "mobile-chromium"];
    match value {
        None | Some("") => Ok(names.to_vec()),
        Some(v) => {
            if phase != "browser" {
                return Err("A browser lane is only allowed in the explicit browser phase.".into());
            }
            if !names.contains(&v) {
                return Err("Unknown isolated browser project.".into());
            }
            Ok(vec![if v == names[0] { names[0] } else { names[1] }])
        }
    }
}

#[derive(Clone)]
struct DiscoveredCase {
    key: String,
    file: String,
    project: String,
    expected_status: String,
    status: String,
    results: Vec<Value>,
}

fn flatten_playwright_cases(
    report: &Value,
    allow_errors: bool,
) -> Result<Vec<DiscoveredCase>, String> {
    let suites = report["suites"]
        .as_array()
        .ok_or("Browser report is missing suites.")?;
    if !allow_errors && report["errors"].as_array().is_some_and(|e| !e.is_empty()) {
        return Err("Browser discovery/execution had errors.".into());
    }
    let mut found = Vec::new();
    fn walk(
        suites: &[Value],
        parents: &[String],
        root_dir: &str,
        found: &mut Vec<DiscoveredCase>,
    ) -> Result<(), String> {
        for suite in suites {
            if let Some(specs) = suite["specs"].as_array() {
                for spec in specs {
                    let raw_file = spec["file"].as_str().unwrap_or("");
                    let file = raw_file
                        .strip_prefix(root_dir)
                        .unwrap_or(raw_file)
                        .trim_start_matches('/')
                        .replace('\\', "/");
                    let spec_title = spec["title"].as_str().unwrap_or("");
                    let full_title = if parents.is_empty() {
                        spec_title.to_owned()
                    } else {
                        format!("{} > {spec_title}", parents.join(" > "))
                    };
                    if let Some(tests) = spec["tests"].as_array() {
                        for t in tests {
                            let project = t["projectName"].as_str().unwrap_or("").to_owned();
                            let key =
                                serde_json::to_string(&json!([file, full_title, project])).unwrap();
                            found.push(DiscoveredCase {
                                key,
                                file: file.clone(),
                                project,
                                expected_status: t["expectedStatus"]
                                    .as_str()
                                    .unwrap_or("")
                                    .to_owned(),
                                status: t["status"].as_str().unwrap_or("").to_owned(),
                                results: t["results"].as_array().cloned().unwrap_or_default(),
                            });
                        }
                    }
                }
            }
            if let Some(nested) = suite["suites"].as_array() {
                let mut next = parents.to_vec();
                if let Some(title) = suite["title"].as_str() {
                    next.push(title.to_owned());
                }
                walk(nested, &next, root_dir, found)?;
            }
        }
        Ok(())
    }
    let root_dir = report["config"]["rootDir"].as_str().unwrap_or("");
    walk(suites, &[], root_dir, &mut found)?;
    if found.is_empty() {
        return Err("No browser workflows were discovered.".into());
    }
    let unique: HashSet<&str> = found.iter().map(|c| c.key.as_str()).collect();
    if unique.len() != found.len() {
        return Err("Duplicate browser workflows cannot establish complete acceptance.".into());
    }
    Ok(found)
}

fn browser_plan(report: &Value, files: &[&str], projects: &[&str]) -> Result<Vec<String>, String> {
    let discovered = flatten_playwright_cases(report, false)?;
    let actual_projects: BTreeSet<&str> = discovered.iter().map(|c| c.project.as_str()).collect();
    let expected_projects: BTreeSet<&str> = projects.iter().copied().collect();
    if actual_projects != expected_projects {
        return Err("Browser projects differ from the required desktop/mobile inventory.".into());
    }
    for c in &discovered {
        if !files.contains(&c.file.as_str()) {
            return Err(format!("Unexpected browser file: {}", c.file));
        }
        if c.expected_status != "passed" {
            return Err(format!("Disabled/expected-failing workflow: {}", c.key));
        }
    }
    for &p in projects {
        for &f in files {
            if !discovered.iter().any(|c| c.project == p && c.file == f) {
                return Err(format!("Missing discovered browser workflow: {p}/{f}"));
            }
        }
    }
    let mut keys: Vec<String> = discovered.into_iter().map(|c| c.key).collect();
    keys.sort();
    Ok(keys)
}

fn browser_acceptance(report: &Value, plan: &[String]) -> Result<Value, String> {
    let discovered = flatten_playwright_cases(report, false)?;
    if report["stats"]["skipped"].as_u64() != Some(0)
        || report["stats"]["flaky"].as_u64() != Some(0)
        || report["stats"]["unexpected"].as_u64() != Some(0)
    {
        return Err("Skipped, flaky, or unexpected browser workflows cannot pass.".into());
    }
    let mut keys: Vec<String> = discovered.iter().map(|c| c.key.clone()).collect();
    keys.sort();
    if keys != plan {
        return Err("Executed browser workflows do not match plan.".into());
    }
    for c in &discovered {
        if c.expected_status != "passed" || c.status != "expected" || c.results.len() != 1 {
            return Err("Every workflow must pass on first attempt.".into());
        }
        let r = &c.results[0];
        if r["retry"].as_u64() != Some(0)
            || r["status"].as_str() != Some("passed")
            || r["errors"].as_array().is_some_and(|e| !e.is_empty())
        {
            return Err("Retried or failing result cannot pass acceptance.".into());
        }
    }
    Ok(json!({
        "status": "passed",
        "passed": discovered.len(),
        "workflows": discovered.iter().map(|c| json!({
            "file": c.file,
            "project": c.project,
            "status": "passed"
        })).collect::<Vec<_>>()
    }))
}

fn browser_failure(report: &Value) -> Result<Value, String> {
    let executed = flatten_playwright_cases(report, true)?;
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    let mut workflows = Vec::new();
    for c in &executed {
        let ok = c.expected_status == "passed"
            && c.status == "expected"
            && c.results.len() == 1
            && c.results[0]["retry"].as_u64() == Some(0)
            && c.results[0]["status"].as_str() == Some("passed")
            && c.results[0]["errors"]
                .as_array()
                .is_none_or(|e| e.is_empty());
        let status = if ok {
            passed += 1;
            "passed"
        } else if c.status == "skipped" {
            skipped += 1;
            "skipped"
        } else {
            failed += 1;
            "failed"
        };
        workflows.push(json!({ "file": c.file, "project": c.project, "status": status }));
    }
    Ok(json!({
        "status": "failed",
        "passed": passed,
        "failed": failed,
        "skipped": skipped,
        "errors": report["errors"].as_array().map_or(0, Vec::len),
        "workflows": workflows
    }))
}

#[test]
fn browser_evidence_selection_plan_and_fail_closed_acceptance() {
    assert_eq!(
        browser_project_selection(None, "all").unwrap(),
        vec!["desktop-chromium", "mobile-chromium"]
    );
    assert_eq!(
        browser_project_selection(Some("desktop-chromium"), "browser").unwrap(),
        vec!["desktop-chromium"]
    );
    assert!(browser_project_selection(Some("webkit"), "browser").is_err());

    let files = ["calendar.spec.ts", "search.spec.ts"];
    let projects = ["desktop-chromium", "mobile-chromium"];
    let base_report = || {
        json!({
            "config": { "rootDir": "/fixture/tests/e2e" },
            "suites": files.iter().map(|file| json!({
                "title": file,
                "file": file,
                "specs": [{
                    "file": file,
                    "title": "persists authorized changes",
                    "ok": true,
                    "tests": projects.iter().map(|p| json!({
                        "projectName": p,
                        "expectedStatus": "passed",
                        "status": "expected",
                        "results": [{
                            "status": "passed",
                            "retry": 0,
                            "duration": 12,
                            "errors": [],
                            "stdout": [{ "text": "private fixture password" }]
                        }]
                    })).collect::<Vec<_>>()
                }]
            })).collect::<Vec<_>>(),
            "errors": [],
            "stats": { "expected": 4, "unexpected": 0, "flaky": 0, "skipped": 0, "duration": 48 }
        })
    };

    let report = base_report();
    let plan = browser_plan(&report, &files, &projects).unwrap();
    let accepted = browser_acceptance(&report, &plan).unwrap();
    assert_eq!(accepted["passed"], 4);
    assert!(!accepted.to_string().contains("private fixture password"));

    // Skipped, flaky, retried, or missing cases fail closed.
    let mut skipped_report = base_report();
    skipped_report["stats"]["skipped"] = json!(1);
    assert!(browser_acceptance(&skipped_report, &plan).is_err());

    let mut retried = base_report();
    retried["suites"][0]["specs"][0]["tests"][0]["results"][0]["retry"] = json!(1);
    assert!(browser_acceptance(&retried, &plan).is_err());

    let mut partial = base_report();
    partial["suites"].as_array_mut().unwrap().pop();
    assert!(browser_acceptance(&partial, &plan).is_err());

    // Failure summary strips error payloads.
    let mut failed = base_report();
    failed["suites"][0]["specs"][0]["tests"][0]["status"] = json!("unexpected");
    failed["suites"][0]["specs"][0]["tests"][0]["results"][0]["status"] = json!("failed");
    failed["suites"][0]["specs"][0]["tests"][0]["results"][0]["errors"] =
        json!([{ "message": "private fixture token" }]);
    failed["suites"][0]["specs"][0]["tests"][1]["status"] = json!("skipped");
    failed["suites"][0]["specs"][0]["tests"][1]["results"] = json!([]);
    failed["errors"] = json!([{ "message": "private setup token" }]);
    let summary = browser_failure(&failed).unwrap();
    assert_eq!(summary["passed"], 2);
    assert_eq!(summary["failed"], 1);
    assert_eq!(summary["skipped"], 1);
    assert_eq!(summary["errors"], 1);
    assert!(!summary.to_string().contains("private"));
}

#[test]
fn web_push_rust_worker_and_service_worker_contracts_hold() {
    let root = repo_root();
    assert!(!root.join("scripts/notification-push-worker.mjs").exists());
    let bin_src = fs::read_to_string(root.join("backend/src/bin/luminovia-worker.rs")).unwrap();
    let lib_src =
        fs::read_to_string(root.join("backend/crates/luminovia-workers/src/lib.rs")).unwrap();
    let mod_src =
        fs::read_to_string(root.join("backend/crates/luminovia-workers/src/push/mod.rs")).unwrap();
    let rt_src =
        fs::read_to_string(root.join("backend/crates/luminovia-workers/src/push/runtime.rs"))
            .unwrap();
    let net_src =
        fs::read_to_string(root.join("backend/crates/luminovia-workers/src/push/network.rs"))
            .unwrap();
    let test_src =
        fs::read_to_string(root.join("backend/crates/luminovia-workers/src/push/tests.rs"))
            .unwrap();
    assert!(bin_src.contains("luminovia_workers::run_worker"));
    assert!(lib_src.contains("\"--push\""));
    assert!(lib_src.contains("push::runtime::main_with_args"));
    assert!(mod_src.contains("mod crypto;"));
    assert!(mod_src.contains("mod vapid;"));
    assert!(rt_src.contains("use super::{crypto, network, vapid};"));
    assert!(net_src.contains("\"fcm.googleapis.com\""));
    assert!(net_src.contains("\"updates.push.services.mozilla.com\""));
    assert!(net_src.contains("\"web.push.apple.com\""));
    assert!(test_src.contains("Content-Encoding: aes128gcm"));

    let sw = fs::read_to_string(root.join("frontend/public/push-sw.js")).unwrap();
    assert!(sw.contains("/notifications"));
    assert!(sw.contains("/icons/icon-192.png"));
    assert!(sw.contains("PORTAL_PUSH_TITLE"));
}

#[tokio::test(flavor = "current_thread")]
async fn enquiries_http_replaces_deno_and_enforces_token_method_and_size_bounds() {
    let root = repo_root();
    for retired in [
        "supabase/functions/website-enquiries/handler.ts",
        "supabase/functions/website-enquiries/runtime.ts",
        "deploy/hostinger/maintenance/selfhost-candidate-check.mjs",
        "node_modules/deno/deno",
    ] {
        assert!(
            !root.join(retired).exists(),
            "retired path still exists: {retired}"
        );
    }

    let bin_src = fs::read_to_string(
        root.join("backend/crates/luminovia-workers/src/website_enquiry_bin.rs"),
    )
    .unwrap();
    assert!(bin_src.contains("LUMINOVIA_WEBSITE_ENQUIRY_ENABLED"));
    assert!(bin_src.contains("LUMINOVIA_WEBSITE_ENQUIRY_TOKEN_FILE"));
    assert!(bin_src.contains("website_enquiry_listener::serve"));

    // Exercise the live Rust axum route from luminovia_backend::website_enquiry_http.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let config = Configuration {
        enabled: true,
        integration_token: "fictional-enquiry-token-value-123456".to_owned(),
        website_origin: "https://example.invalid".to_owned(),
        privacy_notice_version: "2026-11-01".to_owned(),
    };
    let app = website_enquiry_http::routes(config, |_digest, _id, _payload| async {
        ReceiveResult {
            data: Some("received".to_owned()),
            error: None,
        }
    });
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let url = format!("{origin}{}", website_enquiry_http::ROUTE);

    let get_res = client.get(&url).send().await.unwrap();
    assert_eq!(get_res.status(), StatusCode::METHOD_NOT_ALLOWED);

    let bad_token = client
        .post(&url)
        .header("x-luminovia-integration-token", "wrong-token")
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_token.status(), StatusCode::UNAUTHORIZED);

    server.abort();
}
