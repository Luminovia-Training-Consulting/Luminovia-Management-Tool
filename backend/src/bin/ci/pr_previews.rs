//! Explicit operator-only publication and cleanup of local-package PR deployment metadata.
//! Reads trusted GitHub REST metadata; never downloads artifacts or executes PR code.

use super::github::{
    GitHubTransport, HttpMethod, REPO_PREFIX, REPOSITORY, RequestOptions, ReqwestGitHubClient,
    encode_uri_component,
};
use super::pr_previews_cleanup::{
    KIND, TASK, cleanup_previews, environment_name, list_pages, owned_deployment, req_val,
    update_status, web_base,
};
use super::{
    CiError, append_file_text, is_sha40, parse_github_timestamp_ms, parse_positive_decimal,
    safe_positive_int,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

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

fn is_sha256_digest_prefixed(s: &str) -> bool {
    s.strip_prefix("sha256:")
        .is_some_and(|hex| luminovia_backend::hex::is_lower_hex(hex, 64))
}

/// Inputs required for `publish_pull_request_preview`.
#[derive(Clone, Debug)]
pub struct PreviewContext<'a> {
    pub event: &'a Value,
    pub event_name: Option<&'a str>,
    pub current_ref: Option<&'a str>,
    pub current_repository: Option<&'a str>,
    pub now_ms: i64,
}

/// Publish or expire local PR preview deployment metadata using only GitHub REST metadata.
pub async fn publish_pull_request_preview<T: GitHubTransport>(
    ctx: PreviewContext<'_>,
    transport: &T,
) -> Result<Vec<String>, CiError> {
    let event_repo = ctx
        .event
        .get("repository")
        .and_then(|r| r.get("full_name"))
        .and_then(Value::as_str);
    req_val(
        ctx.current_repository == Some(REPOSITORY) && event_repo == Some(REPOSITORY),
        "Preview publication is restricted to the owning repository.",
    )?;
    req_val(
        ctx.event_name == Some("workflow_dispatch") && ctx.current_ref == Some("refs/heads/main"),
        "Preview metadata requires an explicit manual dispatch from main.",
    )?;
    let inputs = ctx.event.get("inputs");
    let action = inputs.and_then(|i| i.get("action")).and_then(Value::as_str);
    req_val(
        matches!(action, Some("publish" | "cleanup")),
        "Choose the explicit publish or cleanup action.",
    )?;

    if action == Some("cleanup") {
        return cleanup_previews(transport, ctx.now_ms).await;
    }

    let run_id_raw = inputs
        .and_then(|i| i.get("run_id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let run_attempt_raw = inputs
        .and_then(|i| i.get("run_attempt"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let (Some(run_id), Some(run_attempt)) = (
        parse_positive_decimal(run_id_raw),
        parse_positive_decimal(run_attempt_raw),
    ) else {
        return Err(CiError::Policy(
            "Publication requires a positive exact run_id and run_attempt.".to_owned(),
        ));
    };

    let run = transport
        .request(
            &format!("{REPO_PREFIX}/actions/runs/{run_id}"),
            RequestOptions::default(),
        )
        .await?
        .ok_or_else(|| CiError::GitHub("Missing workflow run.".to_owned()))?;
    let run_head = run.get("head_sha").and_then(Value::as_str).unwrap_or("");
    let workflow_id = run.get("workflow_id").and_then(safe_positive_int);
    req_val(
        run.get("id").and_then(safe_positive_int) == Some(run_id)
            && run
                .get("repository")
                .and_then(|r| r.get("full_name"))
                .and_then(Value::as_str)
                == Some(REPOSITORY)
            && run.get("event").and_then(Value::as_str) == Some("pull_request")
            && is_sha40(run_head)
            && run.get("run_attempt").and_then(safe_positive_int).is_some()
            && workflow_id.is_some(),
        "Preview source must be an actual PR workflow run of the owning repository.",
    )?;
    let workflow_id = workflow_id.unwrap_or(0);
    if run.get("run_attempt").and_then(safe_positive_int) != Some(run_attempt) {
        return Ok(vec!["Superseded run attempt ignored.".to_owned()]);
    }
    req_val(
        run.get("status").and_then(Value::as_str) == Some("completed")
            && run.get("conclusion").and_then(Value::as_str) == Some("success"),
        "Only a completed successful application run may publish a preview.",
    )?;
    let workflow = transport
        .request(
            &format!("{REPO_PREFIX}/actions/workflows/{workflow_id}"),
            RequestOptions::default(),
        )
        .await?
        .ok_or_else(|| CiError::GitHub("Missing workflow definition.".to_owned()))?;
    req_val(
        workflow.get("path").and_then(Value::as_str) == Some(".github/workflows/ci.yml")
            && workflow.get("name").and_then(Value::as_str) == Some("Portal checks"),
        "Only the complete application workflow can publish local previews.",
    )?;
    let runs = list_pages(
        transport,
        &format!(
            "{REPO_PREFIX}/actions/workflows/{workflow_id}/runs?event=pull_request&head_sha={run_head}"
        ),
        Some("workflow_runs"),
    )
    .await?;
    if runs.iter().any(|item| {
        item.get("id")
            .and_then(safe_positive_int)
            .is_some_and(|id| id > run_id)
            && item.get("head_sha").and_then(Value::as_str) == Some(run_head)
    }) {
        return Ok(vec![
            "A newer exact-head workflow run supersedes this result.".to_owned(),
        ]);
    }

    let candidates = match run.get("pull_requests").and_then(Value::as_array) {
        Some(prs) if !prs.is_empty() => prs.clone(),
        _ => {
            list_pages(
                transport,
                &format!("{REPO_PREFIX}/commits/{run_head}/pulls"),
                None,
            )
            .await?
        }
    };
    let mut pr_numbers = Vec::new();
    let mut seen_prs = BTreeSet::new();
    for item in &candidates {
        let num = item
            .get("number")
            .and_then(safe_positive_int)
            .ok_or_else(|| CiError::Policy("Invalid associated pull requests.".to_owned()))?;
        if seen_prs.insert(num) {
            pr_numbers.push(num);
        }
    }

    let mut results = Vec::new();
    for number in pr_numbers {
        let mut pr = transport
            .request(
                &format!("{REPO_PREFIX}/pulls/{number}"),
                RequestOptions::default(),
            )
            .await?
            .ok_or_else(|| CiError::GitHub("Missing pull request metadata.".to_owned()))?;
        req_val(
            pr.get("number").and_then(safe_positive_int) == Some(number)
                && pr
                    .get("base")
                    .and_then(|b| b.get("repo"))
                    .and_then(|r| r.get("full_name"))
                    .and_then(Value::as_str)
                    == Some(REPOSITORY),
            "Foreign PR association refused.",
        )?;
        let records: Vec<Value> = list_pages(
            transport,
            &format!(
                "{REPO_PREFIX}/deployments?environment={}&task={}",
                environment_name(number),
                encode_uri_component(TASK)
            ),
            None,
        )
        .await?
        .into_iter()
        .filter(owned_deployment)
        .collect();

        let same_run = |item: &Value| {
            item["payload"]["run_id"].as_u64() == Some(run_id)
                && item["payload"]["run_attempt"].as_u64() == Some(run_attempt)
                && item.get("sha").and_then(Value::as_str) == Some(run_head)
        };
        if pr.get("state").and_then(Value::as_str) != Some("open")
            || pr
                .get("head")
                .and_then(|h| h.get("sha"))
                .and_then(Value::as_str)
                != Some(run_head)
        {
            for old in records.iter().filter(|item| same_run(item)) {
                update_status(
                    transport,
                    old,
                    "inactive",
                    "PR changed or closed; stale preview result ignored.",
                    None,
                    None,
                )
                .await?;
            }
            results.push(format!("PR #{number}: stale result ignored."));
            continue;
        }
        for old in records.iter().filter(|item| !same_run(item)) {
            update_status(
                transport,
                old,
                "inactive",
                "Superseded by a newer exact-head local preview run.",
                None,
                None,
            )
            .await?;
        }
        let deployment = match records.into_iter().find(|item| same_run(item)) {
            Some(existing) => existing,
            None => {
                let body = json!({
                    "ref": run_head,
                    "task": TASK,
                    "auto_merge": false,
                    "required_contexts": [],
                    "environment": environment_name(number),
                    "transient_environment": true,
                    "production_environment": false,
                    "description": format!("PR #{number}: downloadable local preview, no hosted website"),
                    "payload": {
                        "kind": KIND,
                        "pull_request": number,
                        "run_id": run_id,
                        "run_attempt": run_attempt,
                    }
                });
                let created = transport
                    .request(
                        &format!("{REPO_PREFIX}/deployments"),
                        RequestOptions {
                            method: HttpMethod::Post,
                            body: Some(&body),
                            allow_missing: false,
                        },
                    )
                    .await?
                    .ok_or_else(|| {
                        CiError::GitHub(
                            "GitHub did not create the requested preview record.".to_owned(),
                        )
                    })?;
                req_val(
                    owned_deployment(&created)
                        && created.get("sha").and_then(Value::as_str) == Some(run_head),
                    "GitHub did not create the requested preview record.",
                )?;
                created
            }
        };

        let log_url = format!(
            "{}/actions/runs/{run_id}/attempts/{run_attempt}",
            web_base()
        );
        let jobs = list_pages(
            transport,
            &format!("{REPO_PREFIX}/actions/runs/{run_id}/attempts/{run_attempt}/jobs"),
            Some("jobs"),
        )
        .await?;
        let complete = EXPECTED_JOBS.iter().all(|&name| {
            jobs.iter()
                .filter(|job| {
                    job.get("name").and_then(Value::as_str) == Some(name)
                        && job.get("conclusion").and_then(Value::as_str) == Some("success")
                })
                .count()
                == 1
        });
        let artifacts = list_pages(
            transport,
            &format!("{REPO_PREFIX}/actions/runs/{run_id}/artifacts"),
            Some("artifacts"),
        )
        .await?;
        let expected_art_name = format!("portal-pr-preview-{run_id}-{run_attempt}");
        let matching: Vec<Value> = artifacts
            .into_iter()
            .filter(|a| a.get("name").and_then(Value::as_str) == Some(&expected_art_name))
            .collect();
        let valid_artifact = if matching.len() == 1 {
            let art = &matching[0];
            let art_id = art.get("id").and_then(safe_positive_int);
            let valid = art_id.is_some()
                && art.get("expired").and_then(Value::as_bool) == Some(false)
                && art
                    .get("size_in_bytes")
                    .and_then(Value::as_u64)
                    .is_some_and(|s| s > 0)
                && art
                    .get("expires_at")
                    .and_then(Value::as_str)
                    .and_then(parse_github_timestamp_ms)
                    .is_some_and(|exp| exp > ctx.now_ms)
                && art
                    .get("digest")
                    .and_then(Value::as_str)
                    .is_some_and(is_sha256_digest_prefixed);
            if valid { art_id } else { None }
        } else {
            None
        };

        let Some(artifact_id) = valid_artifact.filter(|_| complete) else {
            update_status(
                transport,
                &deployment,
                "failure",
                "Required checks or the exact-run preview artifact are missing.",
                Some(&log_url),
                None,
            )
            .await?;
            return Err(CiError::Policy(
                "Successful workflow lacks the required complete checks and live exact-run package."
                    .to_owned(),
            ));
        };

        pr = transport
            .request(
                &format!("{REPO_PREFIX}/pulls/{number}"),
                RequestOptions::default(),
            )
            .await?
            .ok_or_else(|| CiError::GitHub("Missing pull request metadata.".to_owned()))?;
        if pr.get("state").and_then(Value::as_str) != Some("open")
            || pr
                .get("head")
                .and_then(|h| h.get("sha"))
                .and_then(Value::as_str)
                != Some(run_head)
        {
            update_status(
                transport,
                &deployment,
                "inactive",
                "PR changed or closed before preview publication.",
                Some(&log_url),
                None,
            )
            .await?;
            continue;
        }
        let artifact_url = format!(
            "{}/actions/runs/{run_id}/artifacts/{artifact_id}",
            web_base()
        );
        update_status(
            transport,
            &deployment,
            "success",
            "Local preview package ready to download; no hosted website.",
            Some(&log_url),
            Some(&artifact_url),
        )
        .await?;
        results.push(format!(
            "PR #{number}: exact-head local preview package ready; no hosted website."
        ));
    }
    Ok(results)
}

/// CLI entrypoint for `luminovia-ci pr-previews`.
pub async fn cli(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("pr-previews accepts no positional arguments.");
        return ExitCode::FAILURE;
    }
    let event_path = std::env::var("GITHUB_EVENT_PATH").unwrap_or_default();
    let token = std::env::var("GH_TOKEN").unwrap_or_default();
    if event_path.is_empty() || token.is_empty() {
        eprintln!("A trusted event and restricted GitHub token are required.");
        return ExitCode::FAILURE;
    }
    let raw_event = match tokio::fs::read_to_string(&event_path).await {
        Ok(s) => s,
        Err(_) => {
            eprintln!("Unable to read trusted GitHub event file.");
            return ExitCode::FAILURE;
        }
    };
    let event: Value = match serde_json::from_str(&raw_event) {
        Ok(v) => v,
        Err(_) => {
            eprintln!("GitHub event file is not valid JSON.");
            return ExitCode::FAILURE;
        }
    };
    let client = match ReqwestGitHubClient::new(
        token,
        Duration::from_secs(15),
        false,
        "GitHub preview metadata request",
    ) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    let event_name = std::env::var("GITHUB_EVENT_NAME").ok();
    let current_ref = std::env::var("GITHUB_REF").ok();
    let current_repo = std::env::var("GITHUB_REPOSITORY").ok();
    let now_ms = jiff::Timestamp::now().as_millisecond();
    let results = match publish_pull_request_preview(
        PreviewContext {
            event: &event,
            event_name: event_name.as_deref(),
            current_ref: current_ref.as_deref(),
            current_repository: current_repo.as_deref(),
            now_ms,
        },
        &client,
    )
    .await
    {
        Ok(res) => res,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    for line in &results {
        println!("{line}");
    }
    if let Some(summary) = std::env::var_os("GITHUB_STEP_SUMMARY").filter(|v| !v.is_empty()) {
        let content = format!("{}\n", results.join("\n\n"));
        if let Err(err) = append_file_text(&PathBuf::from(summary), &content) {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
