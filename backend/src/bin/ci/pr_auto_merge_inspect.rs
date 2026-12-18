//! Candidate pull request inspection and bounded GitHub API pagination helpers.

use super::github::{
    GitHubTransport, REPO_PREFIX, REPOSITORY, RequestOptions, encode_uri_component,
};
use super::pr_auto_merge_policy::{
    Identity, MergeDecision, REQUIRED_CHECKS, WORKFLOWS, blocked, current_identity_matches,
    evaluate_acceptance_jobs, evaluate_checks, evaluate_native_policy, invalid_resp, latest_check,
    parse_rest_identity, req, same_identity,
};
use super::pr_auto_merge_probe::read_source_pusher;
use super::pr_metadata::{MetadataContext, validate_pull_request_metadata};
use super::{
    CiError, is_sha40, parse_github_timestamp_ms, safe_non_negative_int, safe_positive_int,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, btree_map::Entry};

pub async fn pages<T: GitHubTransport>(
    transport: &T,
    path: &str,
    key: Option<&str>,
) -> Result<Vec<Value>, CiError> {
    let mut items = Vec::new();
    let mut job_count: Option<u64> = None;
    let sep = if path.contains('?') { "&" } else { "?" };
    for page in 1..=100 {
        let resp = transport
            .request(
                &format!("{path}{sep}per_page=100&page={page}"),
                RequestOptions::default(),
            )
            .await?
            .ok_or_else(invalid_resp)?;
        let batch = match key {
            Some(k) => resp.get(k).and_then(Value::as_array),
            None => resp.as_array(),
        }
        .ok_or_else(invalid_resp)?;
        if key == Some("jobs") {
            let total = resp
                .get("total_count")
                .and_then(safe_non_negative_int)
                .ok_or_else(invalid_resp)?;
            match job_count {
                None => job_count = Some(total),
                Some(prev) => req(total == prev)?,
            }
        }
        items.extend(batch.iter().cloned());
        if let Some(expected) = job_count {
            req((items.len() as u64) <= expected)?;
        }
        if batch.len() < 100 {
            if let Some(expected) = job_count {
                req((items.len() as u64) == expected)?;
            }
            return Ok(items);
        }
    }
    Err(CiError::GitHub(
        "GitHub pagination limit reached; no merge confirmed.".to_owned(),
    ))
}

pub async fn current_base<T: GitHubTransport>(transport: &T) -> Result<String, CiError> {
    let ref_obj = transport
        .request(
            &format!("{REPO_PREFIX}/git/ref/heads/main"),
            RequestOptions::default(),
        )
        .await?
        .ok_or_else(invalid_resp)?;
    let sha = ref_obj
        .get("object")
        .and_then(|o| o.get("sha"))
        .and_then(Value::as_str)
        .filter(|s| is_sha40(s))
        .ok_or_else(invalid_resp)?;
    Ok(sha.to_owned())
}

async fn lookup_permission<T: GitHubTransport>(
    transport: &T,
    cache: &mut BTreeMap<u64, Value>,
    user: &Identity,
) -> Result<Option<Value>, CiError> {
    if let Entry::Vacant(entry) = cache.entry(user.id) {
        let resp = transport
            .request(
                &format!(
                    "{REPO_PREFIX}/collaborators/{}/permission",
                    encode_uri_component(&user.login)
                ),
                RequestOptions::default(),
            )
            .await?
            .ok_or_else(invalid_resp)?;
        entry.insert(resp);
    }
    let Some(perm) = cache.get(&user.id) else {
        return Ok(None);
    };
    let Some(current) = perm.get("user") else {
        return Ok(None);
    };
    if !current_identity_matches(current, user) {
        return Ok(None);
    }
    Ok(Some(perm.clone()))
}

/// Read-only candidate PR inspection returning a `MergeDecision`.
pub async fn inspect_pull_request<T: GitHubTransport>(
    transport: &T,
    number: u64,
    catalogue: &Value,
) -> Result<MergeDecision, CiError> {
    req((1..=super::MAX_SAFE_INTEGER).contains(&number))?;
    let pr = transport
        .request(
            &format!("{REPO_PREFIX}/pulls/{number}"),
            RequestOptions::default(),
        )
        .await?
        .ok_or_else(invalid_resp)?;
    let pr_head = pr
        .get("head")
        .and_then(|h| h.get("sha"))
        .and_then(Value::as_str)
        .filter(|s| is_sha40(s))
        .ok_or_else(invalid_resp)?
        .to_owned();
    req(pr.get("number").and_then(safe_positive_int) == Some(number))?;

    if pr.get("state").and_then(Value::as_str) != Some("open")
        || pr.get("draft").and_then(Value::as_bool) == Some(true)
    {
        return Ok(blocked("draft-or-closed"));
    }
    if pr
        .get("base")
        .and_then(|b| b.get("repo"))
        .and_then(|r| r.get("full_name"))
        .and_then(Value::as_str)
        != Some(REPOSITORY)
        || pr
            .get("base")
            .and_then(|b| b.get("ref"))
            .and_then(Value::as_str)
            != Some("main")
    {
        return Ok(blocked("foreign-base"));
    }
    if pr
        .get("labels")
        .and_then(Value::as_array)
        .is_some_and(|labels| {
            labels
                .iter()
                .any(|l| l.get("name").and_then(Value::as_str) == Some("merge:hold"))
        })
    {
        return Ok(blocked("maintainer-hold"));
    }
    let mergeable_state = pr.get("mergeable_state").and_then(Value::as_str);
    if pr.get("mergeable").and_then(Value::as_bool) != Some(true)
        || !matches!(mergeable_state, Some("clean" | "blocked"))
    {
        return Ok(blocked("merge-not-clean"));
    }
    let rules = transport
        .request(
            &format!("{REPO_PREFIX}/rules/branches/main"),
            RequestOptions::default(),
        )
        .await?
        .ok_or_else(invalid_resp)?;
    let native = evaluate_native_policy(&rules);
    if !native.is_eligible() {
        return Ok(native);
    }
    let meta_event = json!({
        "number": number,
        "repository": { "full_name": REPOSITORY },
        "pull_request": pr,
    });
    let meta_ctx = MetadataContext {
        event_name: Some("pull_request"),
        repository: Some(REPOSITORY),
        git_ref: None,
        live_pull_request: None,
    };
    if validate_pull_request_metadata(&meta_event, catalogue, &meta_ctx).is_err() {
        return Ok(blocked("labels"));
    }
    let base = current_base(transport).await?;
    let merge_commit_sha = pr
        .get("merge_commit_sha")
        .and_then(Value::as_str)
        .unwrap_or("");
    if pr
        .get("base")
        .and_then(|b| b.get("sha"))
        .and_then(Value::as_str)
        != Some(&base)
        || !is_sha40(merge_commit_sha)
    {
        return Ok(blocked("stale-base"));
    }
    let merge = transport
        .request(
            &format!("{REPO_PREFIX}/git/commits/{merge_commit_sha}"),
            RequestOptions::default(),
        )
        .await?
        .ok_or_else(invalid_resp)?;
    let tree_sha = merge
        .get("tree")
        .and_then(|t| t.get("sha"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let parents = merge.get("parents").and_then(Value::as_array);
    if merge.get("sha").and_then(Value::as_str) != Some(merge_commit_sha)
        || merge
            .get("verification")
            .and_then(|v| v.get("verified"))
            .and_then(Value::as_bool)
            != Some(true)
        || merge
            .get("verification")
            .and_then(|v| v.get("reason"))
            .and_then(Value::as_str)
            != Some("valid")
        || !is_sha40(tree_sha)
        || parents.as_ref().is_none_or(|p| {
            p.len() != 2
                || p[0].get("sha").and_then(Value::as_str) != Some(&base)
                || p[1].get("sha").and_then(Value::as_str) != Some(&pr_head)
        })
    {
        return Ok(blocked("untested-merge"));
    }

    let checks = pages(
        transport,
        &format!("{REPO_PREFIX}/commits/{pr_head}/check-runs?filter=all"),
        Some("check_runs"),
    )
    .await?;
    let check_decision = evaluate_checks(&Value::Array(checks.clone()), &pr_head)?;
    if !check_decision.is_eligible() {
        return Ok(check_decision);
    }
    let statuses = transport
        .request(
            &format!("{REPO_PREFIX}/commits/{pr_head}/status"),
            RequestOptions::default(),
        )
        .await?
        .ok_or_else(invalid_resp)?;
    let total_status_count = statuses
        .get("total_count")
        .and_then(safe_non_negative_int)
        .ok_or_else(invalid_resp)?;
    req(statuses.get("statuses").and_then(Value::as_array).is_some())?;
    if total_status_count > 0 && statuses.get("state").and_then(Value::as_str) != Some("success") {
        return Ok(blocked("commit-status"));
    }

    let mut selected_runs: BTreeMap<&str, Value> = BTreeMap::new();
    for &workflow in WORKFLOWS {
        let runs = pages(
            transport,
            &format!(
                "{REPO_PREFIX}/actions/workflows/{workflow}/runs?event=pull_request&head_sha={pr_head}"
            ),
            Some("workflow_runs"),
        )
        .await?;
        let best = runs
            .into_iter()
            .filter(|item| {
                item.get("pull_requests")
                    .and_then(Value::as_array)
                    .is_some_and(|prs| {
                        prs.iter()
                            .any(|p| p.get("number").and_then(safe_positive_int) == Some(number))
                    })
            })
            .max_by_key(|item| item.get("id").and_then(safe_non_negative_int).unwrap_or(0));
        let Some(run) = best else {
            return Ok(blocked("workflow-provenance"));
        };
        let expected_path = format!(".github/workflows/{workflow}");
        let pr_match = run
            .get("pull_requests")
            .and_then(Value::as_array)
            .is_some_and(|prs| {
                prs.iter().any(|p| {
                    p.get("number").and_then(safe_positive_int) == Some(number)
                        && p.get("head")
                            .and_then(|h| h.get("sha"))
                            .and_then(Value::as_str)
                            == Some(&pr_head)
                        && p.get("base")
                            .and_then(|b| b.get("sha"))
                            .and_then(Value::as_str)
                            == Some(&base)
                        && p.get("base")
                            .and_then(|b| b.get("ref"))
                            .and_then(Value::as_str)
                            == Some("main")
                })
            });
        if run.get("id").and_then(safe_positive_int).is_none()
            || run
                .get("repository")
                .and_then(|r| r.get("full_name"))
                .and_then(Value::as_str)
                != Some(REPOSITORY)
            || run.get("path").and_then(Value::as_str) != Some(&expected_path)
            || run.get("event").and_then(Value::as_str) != Some("pull_request")
            || run.get("head_sha").and_then(Value::as_str) != Some(&pr_head)
            || run.get("status").and_then(Value::as_str) != Some("completed")
            || run.get("conclusion").and_then(Value::as_str) != Some("success")
            || !pr_match
        {
            return Ok(blocked("workflow-provenance"));
        }
        req(run
            .get("check_suite_id")
            .and_then(safe_positive_int)
            .is_some())?;
        selected_runs.insert(workflow, run);
    }

    for &(name, app) in REQUIRED_CHECKS {
        if app != 15368 {
            continue;
        }
        let workflow = if name == "PR metadata" {
            "pr-metadata.yml"
        } else if name.starts_with("CodeQL (") || name == "Dependency review" {
            "security.yml"
        } else {
            "ci.yml"
        };
        let check = latest_check(&checks, name, app).ok_or_else(invalid_resp)?;
        let expected_suite = selected_runs
            .get(workflow)
            .and_then(|r| r.get("check_suite_id"))
            .and_then(safe_positive_int);
        if check
            .get("check_suite")
            .and_then(|s| s.get("id"))
            .and_then(safe_positive_int)
            != expected_suite
        {
            return Ok(blocked("check-suite-provenance"));
        }
    }

    let ci_run = selected_runs.get("ci.yml").ok_or_else(invalid_resp)?;
    let ci_run_id = ci_run
        .get("id")
        .and_then(safe_positive_int)
        .ok_or_else(invalid_resp)?;
    let jobs = pages(
        transport,
        &format!("{REPO_PREFIX}/actions/runs/{ci_run_id}/jobs?filter=all"),
        Some("jobs"),
    )
    .await?;
    if let Some(reason) = evaluate_acceptance_jobs(&jobs, ci_run, &pr_head, &checks) {
        return Ok(blocked(reason));
    }

    let analyses = pages(
        transport,
        &format!(
            "{REPO_PREFIX}/code-scanning/analyses?ref={}",
            encode_uri_component(&format!("refs/pull/{number}/merge"))
        ),
        None,
    )
    .await?;
    for language in ["javascript-typescript", "actions"] {
        let category = format!("/language:{language}");
        let analysis = analyses
            .iter()
            .filter(|item| {
                item.get("category").and_then(Value::as_str) == Some(&category)
                    && item.get("analysis_key").and_then(Value::as_str)
                        == Some(".github/workflows/security.yml:codeql")
            })
            .max_by_key(|item| item.get("id").and_then(safe_non_negative_int).unwrap_or(0));
        let Some(analysis) = analysis else {
            return Ok(blocked("analysis-provenance"));
        };
        if analysis.get("commit_sha").and_then(Value::as_str) != Some(merge_commit_sha)
            || analysis.get("error").and_then(Value::as_str) != Some("")
            || analysis
                .get("results_count")
                .and_then(safe_non_negative_int)
                != Some(0)
        {
            return Ok(blocked("analysis-provenance"));
        }
    }

    let findings = latest_check(&checks, "CodeQL", 57789).ok_or_else(invalid_resp)?;
    let findings_started = findings
        .get("started_at")
        .and_then(Value::as_str)
        .and_then(parse_github_timestamp_ms);
    let mut max_codeql_start: Option<i64> = None;
    for language in ["javascript-typescript", "actions"] {
        let check_name = format!("CodeQL ({language})");
        let started = latest_check(&checks, &check_name, 15368)
            .and_then(|c| c.get("started_at"))
            .and_then(Value::as_str)
            .and_then(parse_github_timestamp_ms);
        let Some(ms) = started else {
            return Ok(blocked("stale-findings"));
        };
        max_codeql_start = Some(max_codeql_start.map_or(ms, |cur| cur.max(ms)));
    }
    if let (Some(f_ms), Some(c_ms)) = (findings_started, max_codeql_start) {
        if f_ms < c_ms {
            return Ok(blocked("stale-findings"));
        }
    } else {
        return Ok(blocked("stale-findings"));
    }

    let pusher = read_source_pusher(transport, ci_run, &pr_head).await?;

    let mut reviews = pages(
        transport,
        &format!("{REPO_PREFIX}/pulls/{number}/reviews"),
        None,
    )
    .await?;
    reviews.sort_by_key(|r| r.get("id").and_then(Value::as_i64).unwrap_or(0));
    let mut latest_reviews: BTreeMap<Option<String>, Value> = BTreeMap::new();
    for review in reviews {
        if matches!(
            review.get("state").and_then(Value::as_str),
            Some("APPROVED" | "CHANGES_REQUESTED" | "DISMISSED")
        ) {
            let login = review
                .get("user")
                .and_then(|u| u.get("login"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            latest_reviews.insert(login, review);
        }
    }
    if latest_reviews
        .values()
        .any(|r| r.get("state").and_then(Value::as_str) == Some("CHANGES_REQUESTED"))
    {
        return Ok(blocked("changes-requested"));
    }

    let mut permissions: BTreeMap<u64, Value> = BTreeMap::new();
    let pr_author =
        parse_rest_identity(pr.get("user").unwrap_or(&Value::Null)).ok_or_else(invalid_resp)?;

    if let Some(ref p) = pusher {
        let perm = lookup_permission(transport, &mut permissions, p).await?;
        req(perm.is_some())?;
    }

    let mut approved = false;
    for review in latest_reviews.values() {
        if review.get("state").and_then(Value::as_str) != Some("APPROVED")
            || review.get("commit_id").and_then(Value::as_str) != Some(&pr_head)
        {
            continue;
        }
        let Some(rev_user) = review.get("user").and_then(parse_rest_identity) else {
            continue;
        };
        if same_identity(Some(&rev_user), &pr_author)
            || pusher
                .as_ref()
                .is_some_and(|p| same_identity(Some(&rev_user), p))
        {
            continue;
        }
        if let Some(perm) = lookup_permission(transport, &mut permissions, &rev_user).await?
            && matches!(
                perm.get("permission").and_then(Value::as_str),
                Some("admin" | "write")
            )
        {
            approved = true;
        }
    }
    if !approved {
        return Ok(blocked("external-review"));
    }
    if mergeable_state != Some("clean") {
        return Ok(blocked("native-review-blocked"));
    }
    Ok(MergeDecision::Eligible {
        number,
        head: pr_head,
        base,
        merge: merge_commit_sha.to_owned(),
        tree: tree_sha.to_owned(),
    })
}
