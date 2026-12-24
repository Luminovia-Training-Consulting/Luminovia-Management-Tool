//! Shared GitHub deployment pagination, ownership verification, and cleanup helpers.

use super::github::{
    GitHubTransport, HttpMethod, REPO_PREFIX, REPOSITORY, RequestOptions, encode_uri_component,
};
use super::{CiError, is_sha40, parse_github_timestamp_ms, safe_positive_int};
use serde_json::{Value, json};

pub const TASK: &str = "deploy:local-preview";
pub const KIND: &str = "luminovia-pr-local-preview";

pub fn web_base() -> String {
    format!("https://github.com/{REPOSITORY}")
}

pub fn environment_name(number: u64) -> String {
    format!("pr-{number}-local-preview")
}

pub fn req_val(cond: bool, message: &str) -> Result<(), CiError> {
    if cond {
        Ok(())
    } else {
        Err(CiError::Policy(message.to_owned()))
    }
}

pub async fn list_pages<T: GitHubTransport>(
    transport: &T,
    path: &str,
    key: Option<&str>,
) -> Result<Vec<Value>, CiError> {
    let mut values = Vec::new();
    let sep = if path.contains('?') { "&" } else { "?" };
    for page in 1..=20 {
        let resp = transport
            .request(
                &format!("{path}{sep}per_page=100&page={page}"),
                RequestOptions::default(),
            )
            .await?
            .ok_or_else(|| CiError::GitHub("GitHub returned an invalid collection.".to_owned()))?;
        let items = match key {
            Some(k) => resp.get(k).and_then(Value::as_array),
            None => resp.as_array(),
        }
        .ok_or_else(|| CiError::GitHub("GitHub returned an invalid collection.".to_owned()))?;
        values.extend(items.iter().cloned());
        if items.len() < 100 {
            return Ok(values);
        }
    }
    Err(CiError::GitHub(
        "GitHub preview collection exceeded the reviewed pagination limit.".to_owned(),
    ))
}

pub fn owned_deployment(deployment: &Value) -> bool {
    let Some(_) = deployment.get("id").and_then(safe_positive_int) else {
        return false;
    };
    let payload = deployment.get("payload");
    let Some(pr_num) = payload
        .and_then(|p| p.get("pull_request"))
        .and_then(safe_positive_int)
    else {
        return false;
    };
    deployment.get("task").and_then(Value::as_str) == Some(TASK)
        && payload.and_then(|p| p.get("kind")).and_then(Value::as_str) == Some(KIND)
        && payload
            .and_then(|p| p.get("run_id"))
            .and_then(safe_positive_int)
            .is_some()
        && payload
            .and_then(|p| p.get("run_attempt"))
            .and_then(safe_positive_int)
            .is_some()
        && deployment
            .get("sha")
            .and_then(Value::as_str)
            .is_some_and(is_sha40)
        && deployment.get("environment").and_then(Value::as_str) == Some(&environment_name(pr_num))
        && deployment
            .get("transient_environment")
            .and_then(Value::as_bool)
            == Some(true)
        && deployment
            .get("production_environment")
            .and_then(Value::as_bool)
            == Some(false)
}

pub async fn update_status<T: GitHubTransport>(
    transport: &T,
    deployment: &Value,
    state: &str,
    description: &str,
    log_url: Option<&str>,
    artifact_url: Option<&str>,
) -> Result<(), CiError> {
    let id = deployment
        .get("id")
        .and_then(safe_positive_int)
        .ok_or_else(|| CiError::GitHub("Invalid deployment identifier.".to_owned()))?;
    let previous = transport
        .request(
            &format!("{REPO_PREFIX}/deployments/{id}/statuses?per_page=1"),
            RequestOptions::default(),
        )
        .await?
        .ok_or_else(|| {
            CiError::GitHub("GitHub returned invalid deployment statuses.".to_owned())
        })?;
    let prev_arr = previous.as_array().ok_or_else(|| {
        CiError::GitHub("GitHub returned invalid deployment statuses.".to_owned())
    })?;
    if let Some(first) = prev_arr.first()
        && first.get("state").and_then(Value::as_str) == Some(state)
        && first
            .get("environment_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            == artifact_url.unwrap_or("")
    {
        return Ok(());
    }
    let mut body = serde_json::Map::new();
    body.insert("state".to_owned(), json!(state));
    body.insert("description".to_owned(), json!(description));
    body.insert("auto_inactive".to_owned(), json!(false));
    if let Some(url) = log_url {
        body.insert("log_url".to_owned(), json!(url));
    }
    if let Some(url) = artifact_url {
        body.insert("environment_url".to_owned(), json!(url));
    }
    let payload = Value::Object(body);
    transport
        .request(
            &format!("{REPO_PREFIX}/deployments/{id}/statuses"),
            RequestOptions {
                method: HttpMethod::Post,
                body: Some(&payload),
                allow_missing: false,
            },
        )
        .await?;
    Ok(())
}

fn parse_artifact_id(link: &str, run_id: u64) -> Option<u64> {
    let prefix = format!("{}/actions/runs/{run_id}/artifacts/", web_base());
    let rest = link.strip_prefix(&prefix)?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse::<u64>().ok()
}

pub async fn cleanup_previews<T: GitHubTransport>(
    transport: &T,
    now_ms: i64,
) -> Result<Vec<String>, CiError> {
    let mut results = Vec::new();
    let records = list_pages(
        transport,
        &format!(
            "{REPO_PREFIX}/deployments?task={}",
            encode_uri_component(TASK)
        ),
        None,
    )
    .await?;
    for deployment in records.into_iter().filter(owned_deployment) {
        let dep_id = deployment
            .get("id")
            .and_then(safe_positive_int)
            .unwrap_or(0);
        let statuses = transport
            .request(
                &format!("{REPO_PREFIX}/deployments/{dep_id}/statuses?per_page=1"),
                RequestOptions::default(),
            )
            .await?;
        let first_status = statuses
            .as_ref()
            .and_then(Value::as_array)
            .and_then(|arr| arr.first());
        if !matches!(
            first_status
                .and_then(|s| s.get("state"))
                .and_then(Value::as_str),
            Some("success" | "in_progress" | "pending" | "queued")
        ) {
            continue;
        }
        let pr_num = deployment["payload"]["pull_request"].as_u64().unwrap_or(0);
        let dep_run_id = deployment["payload"]["run_id"].as_u64().unwrap_or(0);
        let dep_run_attempt = deployment["payload"]["run_attempt"].as_u64().unwrap_or(0);
        let pr = transport
            .request(
                &format!("{REPO_PREFIX}/pulls/{pr_num}"),
                RequestOptions::default(),
            )
            .await?
            .ok_or_else(|| CiError::GitHub("Missing pull request metadata.".to_owned()))?;
        let link = first_status
            .and_then(|s| s.get("environment_url"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let mut expired = deployment
            .get("created_at")
            .and_then(Value::as_str)
            .and_then(parse_github_timestamp_ms)
            .is_some_and(|created| now_ms - created > 24 * 60 * 60 * 1000);
        if let Some(artifact_id) = parse_artifact_id(link, dep_run_id) {
            let artifact = transport
                .request(
                    &format!("{REPO_PREFIX}/actions/artifacts/{artifact_id}"),
                    RequestOptions {
                        method: HttpMethod::Get,
                        body: None,
                        allow_missing: true,
                    },
                )
                .await?;
            expired = match artifact {
                None => true,
                Some(art) => {
                    art.get("id").and_then(safe_positive_int) != Some(artifact_id)
                        || art.get("name").and_then(Value::as_str)
                            != Some(&format!("portal-pr-preview-{dep_run_id}-{dep_run_attempt}"))
                        || art.get("expired").and_then(Value::as_bool) != Some(false)
                        || !art
                            .get("expires_at")
                            .and_then(Value::as_str)
                            .and_then(parse_github_timestamp_ms)
                            .is_some_and(|exp| exp > now_ms)
                }
            };
        }
        let dep_sha = deployment.get("sha").and_then(Value::as_str).unwrap_or("");
        if pr.get("state").and_then(Value::as_str) == Some("closed")
            || pr
                .get("head")
                .and_then(|h| h.get("sha"))
                .and_then(Value::as_str)
                != Some(dep_sha)
            || expired
        {
            update_status(
                transport,
                &deployment,
                "inactive",
                "Local preview closed, superseded or expired; no hosted site.",
                None,
                None,
            )
            .await?;
            results.push(format!("PR #{pr_num}: old preview deactivated."));
        }
    }
    Ok(results)
}
