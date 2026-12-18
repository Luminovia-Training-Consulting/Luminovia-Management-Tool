//! Trusted-main controller for ordinary, server-protected pull request merges.
//! Read evidence uses only `GH_TOKEN` (including one fixed GraphQL push query).
//! `PROMOTION_TOKEN` is read only with `--apply` for native merges and main CI dispatches.

use super::github::{
    GitHubTransport, HttpMethod, REPO_PREFIX, REPOSITORY, RequestOptions, ReqwestGitHubClient,
    is_push_read,
};
use super::pr_auto_merge_inspect::{current_base, inspect_pull_request, pages};
use super::pr_auto_merge_policy::{
    MAIN_VERIFICATION_WORKFLOWS, MergeDecision, blocked, invalid_resp, req,
};
use super::pr_auto_merge_probe::probe_source;
use super::{CiError, is_sha40, parse_positive_decimal, resolve_labels_path, safe_positive_int};
use serde_json::{Value, json};
use std::process::ExitCode;
use std::time::Duration;

/// Inspect and optionally apply a native GitHub PR merge after repeating fresh verification.
pub async fn process_pull_request<T: GitHubTransport>(
    transport: &T,
    number: u64,
    catalogue: &Value,
    apply: bool,
) -> Result<MergeDecision, CiError> {
    let decision = inspect_pull_request(transport, number, catalogue).await?;
    if !decision.is_eligible() || !apply {
        return Ok(decision);
    }
    let fresh = inspect_pull_request(transport, number, catalogue).await?;
    if !fresh.is_eligible() {
        return Ok(fresh);
    }
    let (
        MergeDecision::Eligible {
            head,
            base,
            merge,
            tree,
            ..
        },
        MergeDecision::Eligible {
            head: f_head,
            base: f_base,
            merge: f_merge,
            tree: f_tree,
            ..
        },
    ) = (&decision, &fresh)
    else {
        return Ok(fresh);
    };
    if f_head != head || f_base != base || f_merge != merge || f_tree != tree {
        return Ok(blocked("changed-during-inspection"));
    }

    let open = pages(
        transport,
        &format!("{REPO_PREFIX}/pulls?state=open&base=main"),
        None,
    )
    .await?;
    for other in open {
        let other_num = other.get("number").and_then(safe_positive_int);
        if other_num == Some(number) {
            continue;
        }
        let other_head = other
            .get("head")
            .and_then(|h| h.get("sha"))
            .and_then(Value::as_str)
            .filter(|s| is_sha40(s))
            .ok_or_else(invalid_resp)?;
        let comparison = transport
            .request(
                &format!("{REPO_PREFIX}/compare/{other_head}...{merge}"),
                RequestOptions::default(),
            )
            .await?
            .ok_or_else(invalid_resp)?;
        let status = comparison.get("status").and_then(Value::as_str);
        req(matches!(
            status,
            Some("ahead" | "behind" | "identical" | "diverged")
        ))?;
        if matches!(status, Some("ahead" | "identical")) {
            return Ok(blocked("contains-open-pr"));
        }
    }

    let merge_body = json!({ "sha": head, "merge_method": "merge" });
    let result = transport
        .request(
            &format!("{REPO_PREFIX}/pulls/{number}/merge"),
            RequestOptions {
                method: HttpMethod::Put,
                body: Some(&merge_body),
                allow_missing: false,
            },
        )
        .await?
        .ok_or_else(invalid_resp)?;
    let committed_sha = result
        .get("sha")
        .and_then(Value::as_str)
        .filter(|s| is_sha40(s))
        .ok_or_else(invalid_resp)?
        .to_owned();
    req(result.get("merged").and_then(Value::as_bool) == Some(true))?;

    let mut verification = false;
    let mut pending: Option<&str> = None;
    let commit_check = transport
        .request(
            &format!("{REPO_PREFIX}/git/commits/{committed_sha}"),
            RequestOptions::default(),
        )
        .await;
    let provenance_ok = match commit_check {
        Ok(Some(actual)) => {
            let parents = actual.get("parents").and_then(Value::as_array);
            actual.get("sha").and_then(Value::as_str) == Some(&committed_sha)
                && parents.is_some_and(|p| {
                    p.len() == 2
                        && p[0].get("sha").and_then(Value::as_str) == Some(base)
                        && p[1].get("sha").and_then(Value::as_str) == Some(head)
                })
                && actual
                    .get("tree")
                    .and_then(|t| t.get("sha"))
                    .and_then(Value::as_str)
                    == Some(tree)
                && actual
                    .get("verification")
                    .and_then(|v| v.get("verified"))
                    .and_then(Value::as_bool)
                    == Some(true)
                && actual
                    .get("verification")
                    .and_then(|v| v.get("reason"))
                    .and_then(Value::as_str)
                    == Some("valid")
        }
        _ => false,
    };
    if provenance_ok {
        verification = true;
    } else {
        pending = Some("commit provenance could not be confirmed");
    }

    if ensure_main_verification(transport).await.is_err() && pending.is_none() {
        pending = Some("main verification dispatch is pending");
    }
    if let Some(reason) = pending {
        return Err(CiError::GitHub(format!(
            "Native merge confirmed; {reason}."
        )));
    }

    let observed = transport
        .request(
            &format!("{REPO_PREFIX}/pulls/{number}"),
            RequestOptions::default(),
        )
        .await
        .map_err(|_| {
            CiError::GitHub("Native merge confirmed; pull request readback is pending.".to_owned())
        })?
        .ok_or_else(|| {
            CiError::GitHub("Native merge confirmed; pull request readback is pending.".to_owned())
        })?;
    let observed_merged = observed.get("merged").and_then(Value::as_bool) == Some(true)
        && observed
            .get("head")
            .and_then(|h| h.get("sha"))
            .and_then(Value::as_str)
            == Some(head)
        && observed.get("merge_commit_sha").and_then(Value::as_str) == Some(&committed_sha);

    Ok(MergeDecision::Merged {
        number,
        head: head.clone(),
        base: base.clone(),
        tree: tree.clone(),
        tested_merge: merge.clone(),
        commit: committed_sha,
        signature_verified: verification,
        merged: observed_merged,
    })
}

async fn pending_main_verification<T: GitHubTransport>(
    transport: &T,
) -> Result<(String, Vec<&'static str>), CiError> {
    let head = current_base(transport).await?;
    let mut missing = Vec::new();
    for &workflow in MAIN_VERIFICATION_WORKFLOWS {
        let runs = pages(
            transport,
            &format!("{REPO_PREFIX}/actions/workflows/{workflow}/runs?branch=main&head_sha={head}"),
            Some("workflow_runs"),
        )
        .await?;
        let expected_path = format!(".github/workflows/{workflow}");
        let covered = runs.iter().any(|run| {
            run.get("head_sha").and_then(Value::as_str) == Some(&head)
                && run.get("head_branch").and_then(Value::as_str) == Some("main")
                && run
                    .get("repository")
                    .and_then(|r| r.get("full_name"))
                    .and_then(Value::as_str)
                    == Some(REPOSITORY)
                && run.get("path").and_then(Value::as_str) == Some(&expected_path)
                && matches!(
                    run.get("event").and_then(Value::as_str),
                    Some("push" | "workflow_dispatch")
                )
        });
        if !covered {
            missing.push(workflow);
        }
    }
    Ok((head, missing))
}

/// Dispatch missing main verification runs (`ci.yml` and `security.yml`) for current `main` HEAD.
pub async fn ensure_main_verification<T: GitHubTransport>(
    transport: &T,
) -> Result<String, CiError> {
    let (head, workflows) = pending_main_verification(transport).await?;
    for workflow in workflows {
        let body = if workflow == "ci.yml" {
            json!({ "ref": "main", "inputs": { "expected_commit": head } })
        } else {
            json!({ "ref": "main" })
        };
        transport
            .request(
                &format!("{REPO_PREFIX}/actions/workflows/{workflow}/dispatches"),
                RequestOptions {
                    method: HttpMethod::Post,
                    body: Some(&body),
                    allow_missing: false,
                },
            )
            .await?;
    }
    Ok(head)
}

/// Determine if there are missing main checks or non-draft open PRs (read-only).
pub async fn has_merge_controller_work<T: GitHubTransport>(transport: &T) -> Result<bool, CiError> {
    let (_, missing) = pending_main_verification(transport).await?;
    if !missing.is_empty() {
        return Ok(true);
    }
    let pulls = pages(
        transport,
        &format!("{REPO_PREFIX}/pulls?state=open&base=main&sort=created&direction=asc"),
        None,
    )
    .await?;
    Ok(pulls
        .iter()
        .any(|p| p.get("draft").and_then(Value::as_bool) != Some(true)))
}

/// Transport router isolating reads (including sealed GraphQL) from merge/dispatch writes.
pub struct RoutedClient<R, W = R> {
    read: R,
    write: Option<W>,
}

impl<R, W> RoutedClient<R, W> {
    pub fn new(read: R, write: Option<W>) -> Self {
        Self { read, write }
    }
}

impl<R: GitHubTransport, W: GitHubTransport> GitHubTransport for RoutedClient<R, W> {
    async fn request(
        &self,
        path: &str,
        options: RequestOptions<'_>,
    ) -> Result<Option<Value>, CiError> {
        if path == "/graphql" {
            req(is_push_read(path, options.method, options.body))?;
            return self.read.request(path, options).await;
        }
        if options.method == HttpMethod::Get {
            return self.read.request(path, options).await;
        }
        let valid_merge = options.method == HttpMethod::Put
            && path
                .strip_prefix(REPO_PREFIX)
                .and_then(|rest| rest.strip_prefix("/pulls/"))
                .and_then(|rest| rest.strip_suffix("/merge"))
                .is_some_and(|n| parse_positive_decimal(n).is_some())
            && options.body.and_then(Value::as_object).is_some_and(|obj| {
                obj.len() == 2
                    && obj.get("sha").and_then(Value::as_str).is_some_and(is_sha40)
                    && obj.get("merge_method").and_then(Value::as_str) == Some("merge")
            });
        let valid_dispatch = options.method == HttpMethod::Post
            && MAIN_VERIFICATION_WORKFLOWS
                .iter()
                .any(|wf| path == format!("{REPO_PREFIX}/actions/workflows/{wf}/dispatches"));
        req(valid_merge || valid_dispatch)?;
        let writer = self.write.as_ref().ok_or_else(invalid_resp)?;
        writer.request(path, options).await
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutoMergeMode {
    ProbeSource(String),
    HasWork,
    Inspect { apply: bool },
}

pub fn parse_cli_args(args: &[String]) -> Result<AutoMergeMode, CiError> {
    if args.contains(&"--probe-source".to_owned()) {
        req(args.len() == 2 && args[0] == "--probe-source")?;
        return Ok(AutoMergeMode::ProbeSource(args[1].clone()));
    }
    if args.contains(&"--has-work".to_owned()) {
        req(args.len() == 1)?;
        return Ok(AutoMergeMode::HasWork);
    }
    if args.is_empty() {
        return Ok(AutoMergeMode::Inspect { apply: false });
    }
    req(args.len() == 1 && args[0] == "--apply")?;
    Ok(AutoMergeMode::Inspect { apply: true })
}

pub async fn run_cli_with<R: GitHubTransport, W: GitHubTransport>(
    mode: AutoMergeMode,
    github_repository: Option<&str>,
    routed: RoutedClient<R, W>,
    catalogue: Option<&Value>,
) -> Result<(Vec<String>, Vec<String>, bool), CiError> {
    req(github_repository == Some(REPOSITORY))?;
    match mode {
        AutoMergeMode::ProbeSource(run_id) => {
            let proof = probe_source(&routed, &run_id).await?;
            Ok((vec![proof.to_string()], Vec::new(), true))
        }
        AutoMergeMode::HasWork => {
            let work = has_merge_controller_work(&routed).await?;
            Ok((vec![work.to_string()], Vec::new(), true))
        }
        AutoMergeMode::Inspect { apply } => {
            if apply {
                ensure_main_verification(&routed).await?;
            }
            let catalogue = catalogue.ok_or_else(invalid_resp)?;
            let pulls = pages(
                &routed,
                &format!("{REPO_PREFIX}/pulls?state=open&base=main&sort=created&direction=asc"),
                None,
            )
            .await?;
            let mut stdout_lines = Vec::new();
            let mut stderr_lines = Vec::new();
            let mut ok = true;
            for pr in pulls {
                let Some(num) = pr.get("number").and_then(safe_positive_int) else {
                    stderr_lines.push("PR #0: Invalid or incomplete GitHub response.".to_owned());
                    ok = false;
                    continue;
                };
                match process_pull_request(&routed, num, catalogue, apply).await {
                    Ok(decision) => {
                        let mut line = decision.to_json();
                        if let Some(obj) = line.as_object_mut() {
                            obj.insert("number".to_owned(), json!(num));
                        }
                        stdout_lines.push(line.to_string());
                        if decision.is_native_merged() {
                            break;
                        }
                    }
                    Err(err) => {
                        stderr_lines.push(format!("PR #{num}: {err}"));
                        ok = false;
                    }
                }
            }
            Ok((stdout_lines, stderr_lines, ok))
        }
    }
}

/// CLI entrypoint for `luminovia-ci pr-auto-merge`.
pub async fn cli(args: &[String]) -> ExitCode {
    let mode = match parse_cli_args(args) {
        Ok(m) => m,
        Err(_) => {
            eprintln!(
                "Automatic merge inspection failed; inspect the trusted workflow configuration."
            );
            return ExitCode::FAILURE;
        }
    };
    let repo = std::env::var("GITHUB_REPOSITORY").ok();
    if repo.as_deref() != Some(REPOSITORY) {
        eprintln!("Automatic merge inspection failed; inspect the trusted workflow configuration.");
        return ExitCode::FAILURE;
    }
    let gh_token = std::env::var("GH_TOKEN").unwrap_or_default();
    let reader = match ReqwestGitHubClient::new(
        gh_token,
        Duration::from_secs(15),
        true,
        "GitHub refused request",
    ) {
        Ok(c) => c,
        Err(_) => {
            eprintln!(
                "Automatic merge inspection failed; inspect the trusted workflow configuration."
            );
            return ExitCode::FAILURE;
        }
    };
    let writer = match &mode {
        AutoMergeMode::Inspect { apply: true } => {
            let promo = std::env::var("PROMOTION_TOKEN").unwrap_or_default();
            match ReqwestGitHubClient::new(
                promo,
                Duration::from_secs(15),
                false,
                "GitHub refused request",
            ) {
                Ok(c) => Some(c),
                Err(_) => {
                    eprintln!(
                        "Automatic merge inspection failed; inspect the trusted workflow configuration."
                    );
                    return ExitCode::FAILURE;
                }
            }
        }
        _ => None,
    };
    let catalogue = if matches!(mode, AutoMergeMode::Inspect { .. }) {
        let Ok(path) = resolve_labels_path() else {
            eprintln!(
                "Automatic merge inspection failed; inspect the trusted workflow configuration."
            );
            return ExitCode::FAILURE;
        };
        let Ok(raw) = tokio::fs::read_to_string(path).await else {
            eprintln!(
                "Automatic merge inspection failed; inspect the trusted workflow configuration."
            );
            return ExitCode::FAILURE;
        };
        match serde_json::from_str::<Value>(&raw) {
            Ok(v) => Some(v),
            Err(_) => {
                eprintln!(
                    "Automatic merge inspection failed; inspect the trusted workflow configuration."
                );
                return ExitCode::FAILURE;
            }
        }
    } else {
        None
    };

    match run_cli_with(
        mode,
        repo.as_deref(),
        RoutedClient::new(reader, writer),
        catalogue.as_ref(),
    )
    .await
    {
        Ok((stdout_lines, stderr_lines, ok)) => {
            for line in stdout_lines {
                println!("{line}");
            }
            for line in stderr_lines {
                eprintln!("{line}");
            }
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(_) => {
            eprintln!(
                "Automatic merge inspection failed; inspect the trusted workflow configuration."
            );
            ExitCode::FAILURE
        }
    }
}
