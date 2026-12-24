//! Validates automatic PR events or manual main-branch rechecks against `.github/labels.json`.

use super::github::{
    GitHubTransport, REPO_PREFIX, REPOSITORY, RequestOptions, ReqwestGitHubClient,
};
use super::{CiError, is_sha40, parse_positive_decimal, resolve_labels_path, safe_positive_int};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;
use std::time::Duration;

const CATEGORIES: &[&str] = &["type", "risk", "area"];

/// Execution context for PR metadata validation.
#[derive(Clone, Debug, Default)]
pub struct MetadataContext<'a> {
    pub event_name: Option<&'a str>,
    pub repository: Option<&'a str>,
    pub git_ref: Option<&'a str>,
    pub live_pull_request: Option<&'a Value>,
}

/// Validated metadata extracted from a pull request and label catalogue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrMetadataResult {
    pub number: u64,
    pub head_sha: String,
    pub pr_type: String,
    pub risk: String,
    pub areas: Vec<String>,
}

fn require(condition: bool, message: &str) -> Result<(), CiError> {
    if condition {
        Ok(())
    } else {
        Err(CiError::Policy(message.to_owned()))
    }
}

fn allowed_labels(catalogue: &Value) -> Result<BTreeSet<String>, CiError> {
    let entries = catalogue
        .as_array()
        .ok_or_else(|| CiError::Policy("The label catalogue must be a list.".to_owned()))?;
    let mut names = BTreeSet::new();
    for label in entries {
        let name = label
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let Some(name) = name else {
            return Err(CiError::Policy(
                "The label catalogue contains an invalid or duplicate name.".to_owned(),
            ));
        };
        if !names.insert(name.to_owned()) {
            return Err(CiError::Policy(
                "The label catalogue contains an invalid or duplicate name.".to_owned(),
            ));
        }
    }
    for category in CATEGORIES {
        let prefix = format!("{category}:");
        require(
            names.iter().any(|name| name.starts_with(&prefix)),
            "The label catalogue is missing a required category.",
        )?;
    }
    Ok(names)
}

fn check_identity(pull_request: &Value, number: u64) -> Result<String, CiError> {
    let pr_num = pull_request.get("number").and_then(safe_positive_int);
    let base_repo = pull_request
        .get("base")
        .and_then(|b| b.get("repo"))
        .and_then(|r| r.get("full_name"))
        .and_then(Value::as_str);
    let head_sha = pull_request
        .get("head")
        .and_then(|h| h.get("sha"))
        .and_then(Value::as_str);
    require(
        pr_num == Some(number) && base_repo == Some(REPOSITORY) && head_sha.is_some_and(is_sha40),
        "The pull request identity is invalid.",
    )?;
    Ok(head_sha.unwrap_or("").to_owned())
}

/// Validate repository and event identity and extract the canonical PR number before any API call.
pub fn check_event_identity(event: &Value, context: &MetadataContext<'_>) -> Result<u64, CiError> {
    let event_repo = event
        .get("repository")
        .and_then(|r| r.get("full_name"))
        .and_then(Value::as_str);
    require(
        context.repository == Some(REPOSITORY) && event_repo == Some(REPOSITORY),
        "This check requires an event from this repository.",
    )?;
    if context.event_name == Some("workflow_dispatch") {
        let input = event
            .get("inputs")
            .and_then(|i| i.get("pull_request_number"))
            .and_then(Value::as_str);
        let parsed = input.and_then(parse_positive_decimal);
        require(
            context.git_ref == Some("refs/heads/main") && parsed.is_some(),
            "Manual checks require main and a positive pull request number.",
        )?;
        return Ok(parsed.unwrap_or(0));
    }
    let number = event.get("number").and_then(safe_positive_int);
    let base_ref = event
        .get("pull_request")
        .and_then(|p| p.get("base"))
        .and_then(|b| b.get("ref"))
        .and_then(Value::as_str);
    require(
        context.event_name == Some("pull_request") && number.is_some() && base_ref == Some("main"),
        "Automatic checks require a pull_request event against main.",
    )?;
    let number = number.unwrap_or(0);
    if let Some(pr) = event.get("pull_request") {
        check_identity(pr, number)?;
    } else {
        return Err(CiError::Policy(
            "The pull request identity is invalid.".to_owned(),
        ));
    }
    Ok(number)
}

/// Validate label data without executing PR titles, bodies, or label names.
pub fn validate_pull_request_metadata(
    event: &Value,
    catalogue: &Value,
    context: &MetadataContext<'_>,
) -> Result<PrMetadataResult, CiError> {
    let number = check_event_identity(event, context)?;
    let pull_request = if let Some(live) = context.live_pull_request {
        live
    } else if let Some(snapshot) = event.get("pull_request") {
        snapshot
    } else {
        return Err(CiError::Policy(
            "Manual checks require current pull request metadata from GitHub.".to_owned(),
        ));
    };
    let head_sha = check_identity(pull_request, number)?;
    if context.event_name == Some("pull_request") {
        let snapshot_head = event
            .get("pull_request")
            .and_then(|p| p.get("head"))
            .and_then(|h| h.get("sha"))
            .and_then(Value::as_str);
        require(
            snapshot_head == Some(head_sha.as_str()),
            "The pull request has changed; use the newer check run.",
        )?;
    } else {
        require(
            context.live_pull_request.is_some(),
            "Manual checks require current pull request metadata from GitHub.",
        )?;
    }
    let labels = pull_request
        .get("labels")
        .and_then(Value::as_array)
        .ok_or_else(|| CiError::Policy("Pull request labels are missing or invalid.".to_owned()))?;
    let allowed = allowed_labels(catalogue)?;
    let mut selected: BTreeMap<&str, Vec<String>> =
        CATEGORIES.iter().map(|&c| (c, Vec::new())).collect();
    let mut seen = BTreeSet::new();
    for label in labels {
        let name = label.get("name").and_then(Value::as_str);
        let Some(name) = name else {
            return Err(CiError::Policy(
                "The pull request contains invalid or duplicate labels.".to_owned(),
            ));
        };
        if !seen.insert(name.to_owned()) {
            return Err(CiError::Policy(
                "The pull request contains invalid or duplicate labels.".to_owned(),
            ));
        }
        for &category in CATEGORIES {
            let prefix = format!("{category}:");
            if name.starts_with(&prefix) {
                require(
                    allowed.contains(name),
                    &format!("A label in category {category} is not in the shared catalogue."),
                )?;
                if let Some(bucket) = selected.get_mut(category) {
                    bucket.push(name.to_owned());
                }
            }
        }
    }
    require(
        !seen.contains("merge:hold"),
        "Merging is paused by merge:hold; remove it only after the concern is resolved.",
    )?;
    let types = selected.remove("type").unwrap_or_default();
    let risks = selected.remove("risk").unwrap_or_default();
    let mut areas = selected.remove("area").unwrap_or_default();
    require(types.len() == 1, "Exactly one type: label is required.")?;
    require(risks.len() == 1, "Exactly one risk: label is required.")?;
    require(!areas.is_empty(), "At least one area: label is required.")?;
    areas.sort();
    Ok(PrMetadataResult {
        number,
        head_sha,
        pr_type: types.into_iter().next().unwrap_or_default(),
        risk: risks.into_iter().next().unwrap_or_default(),
        areas,
    })
}

/// Environment inputs for `luminovia-ci pr-metadata`.
#[derive(Clone, Debug, Default)]
pub struct MetadataEnv {
    pub event_path: Option<String>,
    pub event_name: Option<String>,
    pub repository: Option<String>,
    pub git_ref: Option<String>,
    pub github_actions: Option<String>,
    pub gh_token: Option<String>,
}

impl MetadataEnv {
    pub fn from_env() -> Self {
        Self {
            event_path: std::env::var("GITHUB_EVENT_PATH").ok(),
            event_name: std::env::var("GITHUB_EVENT_NAME").ok(),
            repository: std::env::var("GITHUB_REPOSITORY").ok(),
            git_ref: std::env::var("GITHUB_REF").ok(),
            github_actions: std::env::var("GITHUB_ACTIONS").ok(),
            gh_token: std::env::var("GH_TOKEN").ok(),
        }
    }
}

/// Execute metadata validation against the given event/catalogue and optional GitHub transport.
pub async fn run_with<T: GitHubTransport>(
    env: &MetadataEnv,
    catalogue: &Value,
    transport: Option<&T>,
) -> Result<PrMetadataResult, CiError> {
    let event_path = env
        .event_path
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CiError::Policy("GITHUB_EVENT_PATH is missing.".to_owned()))?;
    let raw_event = tokio::fs::read_to_string(event_path)
        .await
        .map_err(|_| CiError::Policy("Unable to read pull request event file.".to_owned()))?;
    let event: Value = serde_json::from_str(&raw_event)
        .map_err(|_| CiError::Policy("Invalid pull request event JSON.".to_owned()))?;

    let pre_context = MetadataContext {
        event_name: env.event_name.as_deref(),
        repository: env.repository.as_deref(),
        git_ref: env.git_ref.as_deref(),
        live_pull_request: None,
    };
    let number = check_event_identity(&event, &pre_context)?;
    let has_token = env.gh_token.as_deref().is_some_and(|t| !t.is_empty());
    require(
        env.github_actions.as_deref() != Some("true") || has_token,
        "The GitHub check requires its restricted read-only token.",
    )?;

    let live = if let Some(client) = transport {
        let path = format!("{REPO_PREFIX}/pulls/{number}");
        let value = client
            .request(&path, RequestOptions::default())
            .await
            .map_err(|_| CiError::Policy("GitHub rejected the metadata request.".to_owned()))?;
        Some(value.ok_or_else(|| {
            CiError::Policy("GitHub did not return valid pull request metadata.".to_owned())
        })?)
    } else {
        None
    };

    let full_context = MetadataContext {
        event_name: env.event_name.as_deref(),
        repository: env.repository.as_deref(),
        git_ref: env.git_ref.as_deref(),
        live_pull_request: live.as_ref(),
    };
    validate_pull_request_metadata(&event, catalogue, &full_context)
}

/// CLI entrypoint for `luminovia-ci pr-metadata`.
pub async fn cli(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("Invalid PR metadata: unexpected arguments.");
        return ExitCode::FAILURE;
    }
    let env = MetadataEnv::from_env();
    let labels_path = match resolve_labels_path() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Invalid PR metadata: {err}");
            return ExitCode::FAILURE;
        }
    };
    let catalogue_raw = match tokio::fs::read_to_string(&labels_path).await {
        Ok(raw) => raw,
        Err(_) => {
            eprintln!("Invalid PR metadata: unable to read shared label catalogue.");
            return ExitCode::FAILURE;
        }
    };
    let catalogue: Value = match serde_json::from_str(&catalogue_raw) {
        Ok(val) => val,
        Err(_) => {
            eprintln!("Invalid PR metadata: label catalogue is not valid JSON.");
            return ExitCode::FAILURE;
        }
    };
    let client = match env.gh_token.as_deref().filter(|t| !t.is_empty()) {
        Some(token) => match ReqwestGitHubClient::new(
            token,
            Duration::from_secs(10),
            false,
            "Unable to read the current pull request metadata",
        ) {
            Ok(c) => Some(c),
            Err(err) => {
                eprintln!("Invalid PR metadata: {err}");
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };

    match run_with(&env, &catalogue, client.as_ref()).await {
        Ok(result) => {
            println!(
                "PR #{}: {}, {}, {}. Head {}.",
                result.number,
                result.pr_type,
                result.risk,
                result.areas.join(", "),
                result.head_sha
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Invalid PR metadata: {err}");
            ExitCode::FAILURE
        }
    }
}
