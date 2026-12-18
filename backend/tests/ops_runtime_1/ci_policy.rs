//! Ported from:
//! - `scripts/runtime-local-delivery-policy.test.mjs`
//! - `scripts/runtime-maintenance-app.test.mjs`
//! - `scripts/runtime-review-policy.test.mjs`

use super::helpers::repo_root;
use luminovia_backend::hex::sha256_hex;
use serde_json::{Value, json};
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

fn personal_review_actor() -> Value {
    json!({
        "actor_id": 29256704,
        "actor_type": "User",
        "bypass_mode": "pull_request",
    })
}

fn assert_review_policy(
    history: &Value,
    review: &Value,
    checks: &Value,
) -> Result<(), &'static str> {
    let expected_conditions = json!({
        "ref_name": { "exclude": [], "include": ["~DEFAULT_BRANCH"] },
    });
    for policy in [history, review, checks] {
        if policy["target"] != "branch"
            || policy["enforcement"] != "active"
            || policy["conditions"] != expected_conditions
        {
            return Err("policy target, enforcement or conditions mismatch");
        }
    }
    let expected_review_rule = json!({
        "type": "pull_request",
        "parameters": {
            "required_approving_review_count": 1,
            "dismiss_stale_reviews_on_push": true,
            "required_reviewers": [],
            "require_code_owner_review": false,
            "dismissal_restriction": { "enabled": false, "allowed_actors": [] },
            "require_last_push_approval": true,
            "required_review_thread_resolution": true,
            "require_extra_approval_for_unattributed_changes": true,
            "allowed_merge_methods": ["merge", "squash", "rebase"],
        },
    });
    let expected_history_rules = json!([
        { "type": "deletion" },
        { "type": "non_fast_forward" },
        { "type": "required_signatures" },
        { "type": "required_deployments", "parameters": { "required_deployment_environments": [] } },
        { "type": "code_quality", "parameters": { "severity": "errors" } },
    ]);
    let required_checks: Vec<Value> = [
        ("Build", 15368),
        ("Typecheck", 15368),
        ("Lint", 15368),
        ("Formatting", 15368),
        ("Code quality", 15368),
        ("Tests and coverage", 15368),
        ("verify", 15368),
        ("Actual isolated selfhost image compatibility", 15368),
        ("PR metadata", 15368),
        ("CodeQL (javascript-typescript)", 15368),
        ("CodeQL (actions)", 15368),
        ("Dependency review", 15368),
        ("CodeQL", 57789),
        ("PR preview package", 15368),
    ]
    .into_iter()
    .map(
        |(context, integration_id)| json!({ "context": context, "integration_id": integration_id }),
    )
    .collect();
    let expected_checks_rules = json!([{
        "type": "required_status_checks",
        "parameters": {
            "strict_required_status_checks_policy": true,
            "do_not_enforce_on_create": false,
            "required_status_checks": required_checks,
        },
    }]);

    if review["bypass_actors"] != json!([personal_review_actor()])
        || review["rules"] != json!([expected_review_rule])
        || history["bypass_actors"] != json!([])
        || history["rules"] != expected_history_rules
        || checks["bypass_actors"] != json!([])
        || checks["rules"] != expected_checks_rules
    {
        return Err("policy bypass_actors or rules mismatch");
    }
    Ok(())
}

#[test]
fn review_policy_rejects_adverse_mutations_and_preserves_fourteen_checks() {
    let root = repo_root();
    let read_json = |rel: &str| -> Value {
        serde_json::from_slice(&fs::read(root.join(rel)).expect("read json")).expect("parse json")
    };
    let base_history = read_json(".github/rulesets/history.json");
    let base_review = read_json(".github/rulesets/review.json");
    let base_checks = read_json(".github/rulesets/checks.json");
    assert_review_policy(&base_history, &base_review, &base_checks).unwrap();

    let role_actor = |actor_id: i64| json!({ "actor_id": actor_id, "actor_type": "RepositoryRole", "bypass_mode": "pull_request" });
    let app_actor = || {
        json!({
            "actor_id": 5776881,
            "actor_type": "Integration",
            "bypass_mode": "pull_request",
        })
    };

    type Mutation = (
        &'static str,
        Box<dyn Fn(&mut Value, &mut Value, &mut Value)>,
    );
    let mutations: Vec<Mutation> = vec![
        (
            "Maintain role 2 review exemption",
            Box::new(move |_, r, _| r["bypass_actors"] = json!([role_actor(2)])),
        ),
        (
            "Admin role 5 review exemption",
            Box::new(move |_, r, _| r["bypass_actors"] = json!([role_actor(5)])),
        ),
        (
            "another personal account",
            Box::new(|_, r, _| r["bypass_actors"][0]["actor_id"] = json!(29256705)),
        ),
        (
            "unconditional personal bypass",
            Box::new(|_, r, _| r["bypass_actors"][0]["bypass_mode"] = json!("always")),
        ),
        (
            "App review exemption",
            Box::new(move |_, r, _| r["bypass_actors"] = json!([app_actor()])),
        ),
        (
            "additional role beside Carina",
            Box::new(move |_, r, _| {
                r["bypass_actors"]
                    .as_array_mut()
                    .unwrap()
                    .push(role_actor(2))
            }),
        ),
        (
            "disabled review",
            Box::new(|_, r, _| r["enforcement"] = json!("disabled")),
        ),
        (
            "disabled checks",
            Box::new(|_, _, c| c["enforcement"] = json!("disabled")),
        ),
        (
            "disabled integrity",
            Box::new(|h, _, _| h["enforcement"] = json!("disabled")),
        ),
        (
            "extra review-layer rule",
            Box::new(|_, r, _| {
                r["rules"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({ "type": "required_signatures" }))
            }),
        ),
        (
            "missing PR rule",
            Box::new(|_, r, _| r["rules"] = json!([])),
        ),
        (
            "no independent approval",
            Box::new(|_, r, _| {
                r["rules"][0]["parameters"]["required_approving_review_count"] = json!(0)
            }),
        ),
        (
            "retained stale approvals",
            Box::new(|_, r, _| {
                r["rules"][0]["parameters"]["dismiss_stale_reviews_on_push"] = json!(false)
            }),
        ),
        (
            "unapproved latest push",
            Box::new(|_, r, _| {
                r["rules"][0]["parameters"]["require_last_push_approval"] = json!(false)
            }),
        ),
        (
            "unresolved conversations",
            Box::new(|_, r, _| {
                r["rules"][0]["parameters"]["required_review_thread_resolution"] = json!(false)
            }),
        ),
        (
            "personal CI bypass",
            Box::new(|_, _, c| {
                c["bypass_actors"]
                    .as_array_mut()
                    .unwrap()
                    .push(personal_review_actor())
            }),
        ),
        (
            "App CI bypass",
            Box::new(move |_, _, c| c["bypass_actors"].as_array_mut().unwrap().push(app_actor())),
        ),
        (
            "personal integrity bypass",
            Box::new(|h, _, _| {
                h["bypass_actors"]
                    .as_array_mut()
                    .unwrap()
                    .push(personal_review_actor())
            }),
        ),
        (
            "App integrity bypass",
            Box::new(move |h, _, _| h["bypass_actors"].as_array_mut().unwrap().push(app_actor())),
        ),
        (
            "missing signatures",
            Box::new(|h, _, _| {
                let filtered: Vec<Value> = h["rules"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|rule| rule["type"] != "required_signatures")
                    .cloned()
                    .collect();
                h["rules"] = Value::Array(filtered);
            }),
        ),
        (
            "non-strict base checks",
            Box::new(|_, _, c| {
                c["rules"][0]["parameters"]["strict_required_status_checks_policy"] = json!(false)
            }),
        ),
        (
            "unenforced branch creation",
            Box::new(|_, _, c| {
                c["rules"][0]["parameters"]["do_not_enforce_on_create"] = json!(true)
            }),
        ),
        (
            "missing preview acceptance",
            Box::new(|_, _, c| {
                let filtered: Vec<Value> = c["rules"][0]["parameters"]["required_status_checks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|item| item["context"] != "PR preview package")
                    .cloned()
                    .collect();
                c["rules"][0]["parameters"]["required_status_checks"] = Value::Array(filtered);
            }),
        ),
        (
            "wrong Actions producer",
            Box::new(|_, _, c| {
                c["rules"][0]["parameters"]["required_status_checks"][0]["integration_id"] =
                    json!(57789)
            }),
        ),
        (
            "wrong CodeQL findings producer",
            Box::new(|_, _, c| {
                for item in c["rules"][0]["parameters"]["required_status_checks"]
                    .as_array_mut()
                    .unwrap()
                {
                    if item["context"] == "CodeQL" {
                        item["integration_id"] = json!(15368);
                    }
                }
            }),
        ),
        (
            "duplicate status instead of the fourteenth context",
            Box::new(|_, _, c| {
                let first = c["rules"][0]["parameters"]["required_status_checks"][0].clone();
                c["rules"][0]["parameters"]["required_status_checks"][13] = first;
            }),
        ),
        (
            "default-branch exclusion",
            Box::new(|_, r, _| {
                r["conditions"]["ref_name"]["exclude"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!("refs/heads/main"))
            }),
        ),
    ];

    for (name, mutate) in mutations {
        let mut h = base_history.clone();
        let mut r = base_review.clone();
        let mut c = base_checks.clone();
        mutate(&mut h, &mut r, &mut c);
        assert!(
            assert_review_policy(&h, &r, &c).is_err(),
            "review policy should reject {name}"
        );
    }
}
