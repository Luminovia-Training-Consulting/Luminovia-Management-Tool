//! Provenance, review, recovery, and router tests split from `pr_auto_merge_tests.rs`.

use super::github::{GitHubTransport, HttpMethod, PUSH_QUERY, REPO_PREFIX, RequestOptions};
use super::pr_auto_merge::{RoutedClient, ensure_main_verification, process_pull_request};
use super::pr_auto_merge_inspect::inspect_pull_request;
use super::pr_auto_merge_policy::{evaluate_checks, evaluate_native_policy};
use super::pr_auto_merge_probe::{probe_source, read_source_pusher};
use super::pr_auto_merge_tests::{
    BROWSER_CHECKS, COMMITTED, HEAD, MockGitHub, MockState, REQUIRED_NAMES, assert_blocked,
    checks_for, default_acceptance_jobs, default_pr, default_run, load_catalogue, native_rules,
};
use serde_json::{Value, json};

#[test]
fn checks_and_native_policy_require_exact_fourteen_contexts() {
    assert_eq!(REQUIRED_NAMES.len(), 14);
    assert!(
        evaluate_checks(&Value::Array(checks_for(HEAD)), HEAD)
            .unwrap()
            .is_eligible()
    );

    for &name in REQUIRED_NAMES {
        let mut checks = checks_for(HEAD);
        checks.iter_mut().find(|c| c["name"] == name).unwrap()["conclusion"] = json!("failure");
        assert!(
            !evaluate_checks(&Value::Array(checks.clone()), HEAD)
                .unwrap()
                .is_eligible()
        );
        let missing: Vec<Value> = checks.into_iter().filter(|c| c["name"] != name).collect();
        assert!(
            !evaluate_checks(&Value::Array(missing), HEAD)
                .unwrap()
                .is_eligible()
        );
    }

    let mut retried = checks_for(HEAD);
    retried[0]["conclusion"] = json!("failure");
    let mut pass = retried[0].clone();
    pass["id"] = json!(100);
    pass["conclusion"] = json!("success");
    retried.push(pass);
    assert!(
        evaluate_checks(&Value::Array(retried), HEAD)
            .unwrap()
            .is_eligible()
    );

    let mut skipped_pub = checks_for(HEAD);
    let mut pub_check = skipped_pub[0].clone();
    pub_check["id"] = json!(100);
    pub_check["name"] = json!("Publish tested CMS update");
    pub_check["conclusion"] = json!("skipped");
    skipped_pub.push(pub_check);
    assert!(
        evaluate_checks(&Value::Array(skipped_pub), HEAD)
            .unwrap()
            .is_eligible()
    );

    assert!(evaluate_native_policy(&native_rules()).is_eligible());
    let mut dropped_rule = native_rules();
    dropped_rule.as_array_mut().unwrap().pop();
    assert!(!evaluate_native_policy(&dropped_rule).is_eligible());
    for bad in [Value::Null, json!([]), json!({})] {
        assert!(!evaluate_native_policy(&bad).is_eligible());
    }
}

#[tokio::test(flavor = "current_thread")]
async fn blocks_draft_hold_conflicts_labels_stale_base_and_untested_merge() {
    let mut s = MockState::default();
    s.pr["draft"] = json!(true);
    assert_blocked(s, "draft-or-closed").await;

    let mut s = MockState::default();
    s.pr["labels"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "name": "merge:hold" }));
    assert_blocked(s, "maintainer-hold").await;

    let mut s = MockState::default();
    s.pr["mergeable"] = serde_json::Value::Null;
    assert_blocked(s, "merge-not-clean").await;

    let mut s = MockState::default();
    s.pr["base"]["ref"] = json!("elsewhere");
    assert_blocked(s, "foreign-base").await;

    let mut s = MockState::default();
    s.pr["labels"] = json!([]);
    assert_blocked(s, "labels").await;

    let mut s = MockState::default();
    s.pr["base"]["sha"] = json!(COMMITTED);
    assert_blocked(s, "stale-base").await;

    let mut s = MockState::default();
    s.merge_commit["verification"] = json!({ "verified": false, "reason": "unsigned" });
    assert_blocked(s, "untested-merge").await;
}

#[tokio::test(flavor = "current_thread")]
async fn acceptance_steps_provenance_and_minute_precision_findings_work() {
    let mut s = MockState::default();
    s.jobs[0]["steps"][0]["conclusion"] = json!("skipped");
    assert_blocked(s, "acceptance-steps").await;

    let mut s = MockState::default();
    s.jobs[1]["run_id"] = json!(101);
    assert_blocked(s, "acceptance-job-provenance").await;

    let mut s = MockState::default();
    s.checks.retain(|c| c["name"] != BROWSER_CHECKS[0]);
    s.jobs.retain(|j| j["name"] != BROWSER_CHECKS[0]);
    assert_blocked(s, "acceptance-job-provenance").await;

    let mut s = MockState::default();
    let mut sec_run = default_run("security.yml", &s.pr);
    sec_run["run_started_at"] = json!("2026-11-16T05:00Z");
    sec_run["run_attempt"] = json!(2);
    s.runs.insert("security.yml".to_owned(), vec![sec_run]);
    assert!(
        inspect_pull_request(&MockGitHub::new(s), 31, &load_catalogue())
            .await
            .unwrap()
            .is_eligible()
    );

    let mut s = MockState::default();
    s.checks.iter_mut().find(|c| c["name"] == "CodeQL").unwrap()["started_at"] =
        json!("2026-11-16T03:00Z");
    assert_blocked(s, "stale-findings").await;
}

#[tokio::test(flavor = "current_thread")]
async fn bot_identity_external_review_recovery_and_router_work() {
    let mut s = MockState::default();
    s.graphql["data"]["node"]["push"]["pusher"] =
        json!({ "__typename": "Bot", "login": "dependabot", "databaseId": 49699333 });
    s.permissions.insert(
        "dependabot[bot]".to_owned(),
        json!({ "permission": "none", "user": { "id": 49699333, "login": "dependabot[bot]", "type": "Bot" } }),
    );
    let mock = MockGitHub::new(s);
    let res = process_pull_request(&mock, 31, &load_catalogue(), true)
        .await
        .unwrap();
    assert!(res.is_native_merged());
    assert!(
        mock.calls()
            .iter()
            .any(|(_, p, _)| p.contains("dependabot%5Bbot%5D/permission"))
    );

    let mut self_rev = MockState::default();
    self_rev.reviews[0]["user"] = json!({ "login": "source-writer", "id": 20, "type": "User" });
    assert_blocked(self_rev, "external-review").await;

    let lost = MockState {
        lost_merge_response: true,
        ..MockState::default()
    };
    let lost_mock = MockGitHub::new(lost);
    assert!(
        process_pull_request(&lost_mock, 31, &load_catalogue(), true)
            .await
            .is_err()
    );
    ensure_main_verification(&lost_mock).await.unwrap();
    assert_eq!(
        lost_mock
            .writes()
            .iter()
            .filter(|(m, _, _)| *m == HttpMethod::Put)
            .count(),
        1
    );
    assert_eq!(
        lost_mock
            .writes()
            .iter()
            .filter(|(m, p, _)| *m == HttpMethod::Post && p.ends_with("ci.yml/dispatches"))
            .count(),
        1
    );

    let probe_mock = MockGitHub::new(MockState::default());
    let proof = probe_source(&probe_mock, "100").await.unwrap();
    assert_eq!(proof["sourceProof"], json!(true));
    assert_eq!(proof["pusherId"], json!(20));

    let routed = RoutedClient::new(
        MockGitHub::new(MockState::default()),
        Some(MockGitHub::new(MockState::default())),
    );
    assert!(
        routed
            .request(
                "/graphql",
                RequestOptions {
                    method: HttpMethod::Post,
                    body: Some(&json!({ "query": "mutation { deleteRef }", "variables": { "id": "CS_1000" } })),
                    allow_missing: false
                }
            )
            .await
            .is_err()
    );
    assert!(
        routed
            .request(
                &format!("{REPO_PREFIX}/pulls/31/merge"),
                RequestOptions {
                    method: HttpMethod::Put,
                    body: Some(&json!({ "sha": HEAD, "merge_method": "squash" })),
                    allow_missing: false
                }
            )
            .await
            .is_err()
    );
    assert!(
        routed
            .request(
                &format!("{REPO_PREFIX}/pulls/31/merge"),
                RequestOptions {
                    method: HttpMethod::Put,
                    body: Some(
                        &json!({ "sha": HEAD, "merge_method": "merge", "bypass_rules": true })
                    ),
                    allow_missing: false
                }
            )
            .await
            .is_err()
    );
    assert!(
        read_source_pusher(
            &MockGitHub::new(MockState::default()),
            &default_run("ci.yml", &default_pr()),
            HEAD
        )
        .await
        .unwrap()
        .is_some()
    );
    let _ = PUSH_QUERY;
}

#[tokio::test(flavor = "current_thread")]
async fn page_cardinality_and_changed_during_inspection_are_rejected() {
    let mut s = MockState::default();
    let mut extra_jobs = (0..100)
        .map(|i| json!({ "id": 9000 + i, "check_run_url": format!("https://api.github.com{REPO_PREFIX}/check-runs/{}", 9000 + i) }))
        .collect::<Vec<_>>();
    extra_jobs.extend(default_acceptance_jobs(HEAD, 100));
    s.jobs = extra_jobs;
    s.total_count_delta_on_page2 = true;
    let mock = MockGitHub::new(s);
    assert!(
        process_pull_request(&mock, 31, &load_catalogue(), true)
            .await
            .is_err()
    );
    assert!(mock.writes().is_empty());

    let mut s2 = MockState::default();
    let mut pr2 = default_pr();
    pr2["merge_commit_sha"] = json!(COMMITTED);
    s2.inspections = vec![default_pr(), pr2];
    assert_blocked(s2, "changed-during-inspection").await;
}
