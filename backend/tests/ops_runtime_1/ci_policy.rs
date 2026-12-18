//! Ported from:
//! - `scripts/runtime-local-delivery-policy.test.mjs`
//! - `scripts/runtime-maintenance-app.test.mjs`

use super::helpers::repo_root;
use luminovia_backend::hex::sha256_hex;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

#[test]
fn maintenance_app_rulesets_and_workflow_keep_strict_isolation() {
    let root = repo_root();
    let read_json = |rel: &str| -> Value {
        serde_json::from_slice(&fs::read(root.join(rel)).expect("read json")).expect("parse json")
    };
    let history = read_json(".github/rulesets/history.json");
    let review = read_json(".github/rulesets/review.json");
    let checks = read_json(".github/rulesets/checks.json");

    assert_eq!(history["enforcement"], "active");
    assert_eq!(history["bypass_actors"], Value::Array(vec![]));
    assert_eq!(review["enforcement"], "active");
    assert_eq!(checks["enforcement"], "active");
    assert_eq!(
        review["bypass_actors"],
        serde_json::json!([{ "actor_id": 29256704, "actor_type": "User", "bypass_mode": "pull_request" }])
    );
    assert_eq!(checks["bypass_actors"], Value::Array(vec![]));

    let pr_params = review["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["type"] == "pull_request")
        .unwrap()["parameters"]
        .clone();
    assert_eq!(pr_params["required_approving_review_count"], 1);
    assert_eq!(pr_params["dismiss_stale_reviews_on_push"], true);
    assert_eq!(pr_params["require_last_push_approval"], true);
    assert_eq!(pr_params["required_review_thread_resolution"], true);

    let status_params = checks["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["type"] == "required_status_checks")
        .unwrap()["parameters"]
        .clone();
    assert_eq!(status_params["strict_required_status_checks_policy"], true);
    let required_contexts: Vec<&str> = status_params["required_status_checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["context"].as_str())
        .collect();
    assert_eq!(
        required_contexts,
        vec![
            "Build",
            "Typecheck",
            "Lint",
            "Formatting",
            "Code quality",
            "Tests and coverage",
            "verify",
            "Actual isolated selfhost image compatibility",
            "PR metadata",
            "CodeQL (javascript-typescript)",
            "CodeQL (actions)",
            "Dependency review",
            "CodeQL",
            "PR preview package",
        ]
    );

    let workflow = fs::read_to_string(root.join(".github/workflows/daily-maintenance.yml"))
        .expect("daily-maintenance.yml");
    assert!(workflow.contains("\npermissions:\n  contents: read\n"));
    let jobs_section = workflow.split("\njobs:\n").nth(1).expect("jobs section");
    let mut job_blocks: BTreeMap<String, String> = BTreeMap::new();
    let mut current_job: Option<String> = None;
    for line in jobs_section.lines() {
        if let Some(rest) = line.strip_prefix("  ")
            && !rest.starts_with(' ')
            && let Some(name) = rest.strip_suffix(':')
        {
            current_job = Some(name.to_owned());
            job_blocks.insert(name.to_owned(), String::new());
            continue;
        }
        if let Some(name) = &current_job {
            let entry = job_blocks.get_mut(name).unwrap();
            entry.push_str(line);
            entry.push('\n');
        }
    }
    let expected_jobs: BTreeSet<String> = [
        "signature-probe",
        "discover",
        "candidates",
        "combined",
        "fallback",
        "promote",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(
        job_blocks.keys().cloned().collect::<BTreeSet<_>>(),
        expected_jobs
    );

    for (name, block) in &job_blocks {
        if !matches!(name.as_str(), "signature-probe" | "promote") {
            assert!(!block.contains("secrets."));
            assert!(!block.contains("MAINTENANCE_APP_PRIVATE_KEY"));
            assert!(!block.contains("create-github-app-token"));
            assert!(!block.contains("environment: maintenance-signing"));
        } else {
            assert!(block.contains("environment: maintenance-signing"));
            assert!(block.contains("test \"$APP_ID\" = \"5776881\""));
            assert!(block.contains("test \"$APP_SLUG\" = \"luminovia-portal-maintenance\""));
            assert!(block.contains("MAINTENANCE_APP_PRIVATE_KEY"));
            assert!(block.contains("luminovia-maintenance -- --daily-updates"));
            assert!(!block.contains("persist-credentials: true"));
            assert!(!block.contains("secrets.GITHUB_TOKEN"));
        }
    }
}

#[test]
fn ci_delivery_and_pr_preview_workflows_enforce_trusted_boundaries() {
    let root = repo_root();
    let ci = fs::read_to_string(root.join(".github/workflows/ci.yml")).expect("ci.yml");
    let security =
        fs::read_to_string(root.join(".github/workflows/security.yml")).expect("security.yml");
    let auto_release = fs::read_to_string(root.join(".github/workflows/automatic-cms-release.yml"))
        .expect("automatic-cms-release.yml");
    let pr_previews = fs::read_to_string(root.join(".github/workflows/pr-previews.yml"))
        .expect("pr-previews.yml");

    for wf in [&ci, &security] {
        assert!(wf.contains("github.head_ref || github.ref_name"));
        assert!(wf.contains("github.event_name == 'workflow_dispatch'"));
        assert!(wf.contains("github.event_name == 'push'"));
    }
    assert!(ci.contains("contents: read"));
    assert!(ci.contains("luminovia-maintenance"));
    assert!(ci.contains("candidate-check --run"));
    assert!(ci.contains("publish_release:"));
    assert!(ci.contains("expected_commit:"));

    assert!(auto_release.contains("actions: read"));
    assert!(auto_release.contains("contents: write"));
    assert!(auto_release.contains("cms-release-${{ github.sha }}"));
    assert!(auto_release.contains("verify-cms-release.sh"));
    assert!(auto_release.contains("reconcile-cms-release.sh"));

    assert!(pr_previews.contains("workflow_dispatch:"));
    assert!(pr_previews.contains("deployments: write"));
    assert!(pr_previews.contains("refs/heads/main"));
    assert_eq!(sha256_hex(b"").len(), 64);
}
