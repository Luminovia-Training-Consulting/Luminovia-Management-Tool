//! Policy evaluation, check validation, and acceptance-step binding for `luminovia-ci pr-auto-merge`.

use super::github::REPO_PREFIX;
use super::{CiError, is_sha40, safe_non_negative_int, safe_positive_int};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const WORKFLOWS: &[&str] = &["ci.yml", "security.yml", "pr-metadata.yml"];
pub const MAIN_VERIFICATION_WORKFLOWS: &[&str] = &["ci.yml", "security.yml"];

pub const REQUIRED_CHECKS: &[(&str, u64)] = &[
    ("Build", 15368),
    ("Typecheck", 15368),
    ("Lint", 15368),
    ("Formatting", 15368),
    ("Code quality", 15368),
    ("Tests and coverage", 15368),
    ("verify", 15368),
    ("Actual isolated selfhost image compatibility", 15368),
    ("PR preview package", 15368),
    ("PR metadata", 15368),
    ("CodeQL (javascript-typescript)", 15368),
    ("CodeQL (actions)", 15368),
    ("Dependency review", 15368),
    ("CodeQL", 57789),
];

const ACCEPTANCE_STEPS: &[(&str, &str)] = &[
    ("verify", "Complete isolated local verification"),
    (
        "Isolated browser acceptance (desktop-chromium)",
        "Complete isolated browser acceptance",
    ),
    (
        "Isolated browser acceptance (mobile-chromium)",
        "Complete isolated browser acceptance",
    ),
    (
        "Actual isolated selfhost image compatibility",
        "Complete isolated native selfhost verification",
    ),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub id: u64,
    pub login: String,
    pub account_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MergeDecision {
    Blocked {
        reason: &'static str,
    },
    Eligible {
        number: u64,
        head: String,
        base: String,
        merge: String,
        tree: String,
    },
    Merged {
        number: u64,
        head: String,
        base: String,
        tree: String,
        tested_merge: String,
        commit: String,
        signature_verified: bool,
        merged: bool,
    },
}

impl MergeDecision {
    pub fn is_eligible(&self) -> bool {
        !matches!(self, Self::Blocked { .. })
    }

    pub fn is_native_merged(&self) -> bool {
        matches!(self, Self::Merged { .. })
    }

    pub fn to_json(&self) -> Value {
        match self {
            Self::Blocked { reason } => json!({ "eligible": false, "reason": reason }),
            Self::Eligible {
                number,
                head,
                base,
                merge,
                tree,
            } => json!({
                "eligible": true,
                "number": number,
                "head": head,
                "base": base,
                "merge": merge,
                "tree": tree,
            }),
            Self::Merged {
                number,
                head,
                base,
                tree,
                tested_merge,
                commit,
                signature_verified,
                merged,
            } => json!({
                "eligible": true,
                "number": number,
                "head": head,
                "base": base,
                "tree": tree,
                "testedMerge": tested_merge,
                "nativeMerged": true,
                "commit": commit,
                "signatureVerified": signature_verified,
                "merged": merged,
            }),
        }
    }
}

pub fn blocked(reason: &'static str) -> MergeDecision {
    MergeDecision::Blocked { reason }
}

pub fn invalid_resp() -> CiError {
    CiError::GitHub("Invalid or incomplete GitHub response.".to_owned())
}

pub fn req(cond: bool) -> Result<(), CiError> {
    if cond { Ok(()) } else { Err(invalid_resp()) }
}

pub fn is_valid_login(login: &str, case_insensitive_bot: bool) -> bool {
    let base = if case_insensitive_bot
        && login.len() >= 5
        && login[login.len() - 5..].eq_ignore_ascii_case("[bot]")
    {
        &login[..login.len() - 5]
    } else if !case_insensitive_bot && let Some(stripped) = login.strip_suffix("[bot]") {
        stripped
    } else {
        login
    };
    !base.is_empty() && base.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub fn parse_rest_identity(user: &Value) -> Option<Identity> {
    let id = user.get("id").and_then(safe_positive_int)?;
    let account_type = user.get("type").and_then(Value::as_str)?;
    if !matches!(account_type, "User" | "Bot") {
        return None;
    }
    let login = user.get("login").and_then(Value::as_str)?;
    if !is_valid_login(login, false) {
        return None;
    }
    Some(Identity {
        id,
        login: login.to_owned(),
        account_type: account_type.to_owned(),
    })
}

pub fn current_identity_matches(current: &Value, expected: &Identity) -> bool {
    parse_rest_identity(current).is_some_and(|cur| {
        cur.id == expected.id
            && cur.login.eq_ignore_ascii_case(&expected.login)
            && cur.account_type == expected.account_type
    })
}

pub fn same_identity(a: Option<&Identity>, b: &Identity) -> bool {
    a.is_some_and(|left| left.id == b.id || left.login.eq_ignore_ascii_case(&b.login))
}

/// Evaluate GitHub main-branch ruleset invariants; fail closed on any weakening or unknown rule.
pub fn evaluate_native_policy(rules: &Value) -> MergeDecision {
    const KNOWN: &[&str] = &[
        "deletion",
        "non_fast_forward",
        "required_signatures",
        "required_deployments",
        "code_quality",
        "pull_request",
        "required_status_checks",
    ];
    let Some(rules_arr) = rules.as_array() else {
        return blocked("native-policy");
    };
    if rules_arr.len() != KNOWN.len() {
        return blocked("native-policy");
    }
    let mut types = BTreeSet::new();
    for rule in rules_arr {
        let Some(t) = rule.get("type").and_then(Value::as_str) else {
            return blocked("native-policy");
        };
        if !KNOWN.contains(&t) || !types.insert(t) {
            return blocked("native-policy");
        }
    }
    let params = |rule_type: &str| -> Option<&Value> {
        rules_arr
            .iter()
            .find(|r| r.get("type").and_then(Value::as_str) == Some(rule_type))
            .and_then(|r| r.get("parameters"))
    };
    let Some(checks) = params("required_status_checks") else {
        return blocked("native-policy");
    };
    if checks
        .get("strict_required_status_checks_policy")
        .and_then(Value::as_bool)
        != Some(true)
        || checks
            .get("do_not_enforce_on_create")
            .and_then(Value::as_bool)
            != Some(false)
    {
        return blocked("native-policy");
    }
    let Some(contexts) = checks
        .get("required_status_checks")
        .and_then(Value::as_array)
    else {
        return blocked("native-policy");
    };
    if contexts.len() != REQUIRED_CHECKS.len() {
        return blocked("native-policy");
    }
    let mut seen_contexts = BTreeSet::new();
    for item in contexts {
        let Some(ctx) = item.get("context").and_then(Value::as_str) else {
            return blocked("native-policy");
        };
        let Some(app_id) = item.get("integration_id").and_then(safe_positive_int) else {
            return blocked("native-policy");
        };
        if !seen_contexts.insert(ctx) || !REQUIRED_CHECKS.contains(&(ctx, app_id)) {
            return blocked("native-policy");
        }
    }
    let Some(reviews) = params("pull_request") else {
        return blocked("native-policy");
    };
    let merge_methods = reviews
        .get("allowed_merge_methods")
        .and_then(Value::as_array);
    if reviews
        .get("required_approving_review_count")
        .and_then(safe_non_negative_int)
        != Some(1)
        || reviews
            .get("require_last_push_approval")
            .and_then(Value::as_bool)
            != Some(true)
        || reviews
            .get("required_review_thread_resolution")
            .and_then(Value::as_bool)
            != Some(true)
        || reviews
            .get("dismiss_stale_reviews_on_push")
            .and_then(Value::as_bool)
            != Some(true)
        || !merge_methods.is_some_and(|m| m.iter().any(|v| v.as_str() == Some("merge")))
    {
        return blocked("native-policy");
    }
    let deployments = params("required_deployments")
        .and_then(|d| d.get("required_deployment_environments"))
        .and_then(Value::as_array);
    let severity = params("code_quality")
        .and_then(|c| c.get("severity"))
        .and_then(Value::as_str);
    if !deployments.is_some_and(Vec::is_empty) || severity != Some("errors") {
        return blocked("native-policy");
    }
    MergeDecision::Eligible {
        number: 0,
        head: String::new(),
        base: String::new(),
        merge: String::new(),
        tree: String::new(),
    }
}

/// Evaluate check-runs against all 14 required contexts and any extra checks.
pub fn evaluate_checks(checks: &Value, head: &str) -> Result<MergeDecision, CiError> {
    let arr = checks.as_array().ok_or_else(invalid_resp)?;
    req(is_sha40(head))?;
    let mut latest: BTreeMap<(Option<u64>, &str), (u64, &Value)> = BTreeMap::new();
    for check in arr {
        let id = check
            .get("id")
            .and_then(safe_non_negative_int)
            .ok_or_else(invalid_resp)?;
        let name = check
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(invalid_resp)?;
        let app_id = check
            .get("app")
            .and_then(|a| a.get("id"))
            .and_then(Value::as_u64);
        let key = (app_id, name);
        if latest.get(&key).is_none_or(|(prev_id, _)| id > *prev_id) {
            latest.insert(key, (id, check));
        }
    }
    for &(name, app) in REQUIRED_CHECKS {
        let Some((_, check)) = latest.get(&(Some(app), name)) else {
            return Ok(blocked("required-checks"));
        };
        if check.get("head_sha").and_then(Value::as_str) != Some(head)
            || check.get("status").and_then(Value::as_str) != Some("completed")
            || check.get("conclusion").and_then(Value::as_str) != Some("success")
        {
            return Ok(blocked("required-checks"));
        }
    }
    for (&(app_id, name), &(_, check)) in &latest {
        if app_id == Some(15368)
            && name == "Publish tested CMS update"
            && check.get("conclusion").and_then(Value::as_str) == Some("skipped")
        {
            continue;
        }
        if check.get("head_sha").and_then(Value::as_str) != Some(head)
            || check.get("status").and_then(Value::as_str) != Some("completed")
            || check.get("conclusion").and_then(Value::as_str) != Some("success")
        {
            return Ok(blocked("additional-checks"));
        }
    }
    Ok(MergeDecision::Eligible {
        number: 0,
        head: head.to_owned(),
        base: String::new(),
        merge: String::new(),
        tree: String::new(),
    })
}

pub fn latest_check<'a>(checks: &'a [Value], name: &str, app_id: u64) -> Option<&'a Value> {
    checks
        .iter()
        .filter(|item| {
            item.get("name").and_then(Value::as_str) == Some(name)
                && item
                    .get("app")
                    .and_then(|a| a.get("id"))
                    .and_then(safe_positive_int)
                    == Some(app_id)
        })
        .max_by_key(|item| item.get("id").and_then(safe_non_negative_int).unwrap_or(0))
}

pub fn evaluate_acceptance_jobs(
    jobs: &[Value],
    run: &Value,
    head: &str,
    checks: &[Value],
) -> Option<&'static str> {
    let run_attempt = run.get("run_attempt").and_then(safe_positive_int)?;
    let run_id = run.get("id").and_then(safe_positive_int)?;
    let run_suite_id = run.get("check_suite_id").and_then(safe_positive_int)?;
    let mut job_ids = BTreeSet::new();
    for job in jobs {
        let Some(id) = job.get("id").and_then(safe_positive_int) else {
            return Some("acceptance-job-provenance");
        };
        if !job_ids.insert(id) {
            return Some("acceptance-job-provenance");
        }
    }
    for &(name, step_name) in ACCEPTANCE_STEPS {
        let Some(check) = latest_check(checks, name, 15368) else {
            return Some("acceptance-job-provenance");
        };
        let Some(check_id) = check.get("id").and_then(safe_positive_int) else {
            return Some("acceptance-job-provenance");
        };
        if check.get("head_sha").and_then(Value::as_str) != Some(head)
            || check.get("status").and_then(Value::as_str) != Some("completed")
            || check.get("conclusion").and_then(Value::as_str) != Some("success")
        {
            return Some("acceptance-job-provenance");
        }
        if check
            .get("check_suite")
            .and_then(|s| s.get("id"))
            .and_then(safe_positive_int)
            != Some(run_suite_id)
        {
            return Some("check-suite-provenance");
        }
        let expected_check_url =
            format!("https://api.github.com{REPO_PREFIX}/check-runs/{check_id}");
        let matches: Vec<&Value> = jobs
            .iter()
            .filter(|j| j.get("check_run_url").and_then(Value::as_str) == Some(&expected_check_url))
            .collect();
        if matches.len() != 1 {
            return Some("acceptance-job-provenance");
        }
        let job = matches[0];
        let job_attempt = job.get("run_attempt").and_then(safe_positive_int);
        let expected_run_url = format!("https://api.github.com{REPO_PREFIX}/actions/runs/{run_id}");
        if job.get("run_id").and_then(safe_positive_int) != Some(run_id)
            || !job_attempt.is_some_and(|a| a <= run_attempt)
            || job.get("run_url").and_then(Value::as_str) != Some(&expected_run_url)
            || job.get("head_sha").and_then(Value::as_str) != Some(head)
            || job.get("name").and_then(Value::as_str) != Some(name)
            || job.get("status").and_then(Value::as_str) != Some("completed")
            || job.get("conclusion").and_then(Value::as_str) != Some("success")
        {
            return Some("acceptance-job-provenance");
        }
        let Some(steps) = job.get("steps").and_then(Value::as_array) else {
            return Some("acceptance-steps");
        };
        let mut step_numbers = BTreeSet::new();
        let mut matching_steps = Vec::new();
        for step in steps {
            let Some(sname) = step.get("name").and_then(Value::as_str) else {
                return Some("acceptance-steps");
            };
            let Some(snum) = step.get("number").and_then(safe_positive_int) else {
                return Some("acceptance-steps");
            };
            if !step_numbers.insert(snum) {
                return Some("acceptance-steps");
            }
            if sname == step_name {
                matching_steps.push(step);
            }
        }
        if matching_steps.len() != 1
            || matching_steps[0].get("status").and_then(Value::as_str) != Some("completed")
            || matching_steps[0].get("conclusion").and_then(Value::as_str) != Some("success")
        {
            return Some("acceptance-steps");
        }
    }
    None
}
