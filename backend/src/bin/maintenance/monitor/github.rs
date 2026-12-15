use super::{PREFIX, Result, commit};
use serde_json::Value;
use std::time::Duration;

pub(super) const REPOSITORY: &str = "Luminovia-Training-Consulting/Luminovia-Management-Tool";
const MAX_BYTES: usize = 2 * 1024 * 1024;

pub(super) fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| "github_request_failed")
}

pub(super) async fn api(
    client: &reqwest::Client,
    path: &str,
    missing_ok: bool,
) -> Result<Option<Value>> {
    let route = if missing_ok {
        "/releases/tags/"
    } else {
        "/git/ref/tags/"
    };
    let tag = path
        .strip_prefix(route)
        .and_then(|tag| tag.strip_prefix(PREFIX));
    if commit(tag).is_none() && (missing_ok || path != "/branches/main") {
        return Err("github_request_failed");
    }
    let url = format!("https://api.github.com/repos/{REPOSITORY}{path}");
    let mut response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header(
            reqwest::header::USER_AGENT,
            "Luminovia-Development-Updater/1",
        )
        .header("X-GitHub-Api-Version", "2026-03-10")
        .send()
        .await
        .map_err(|_| "github_request_failed")?;
    if missing_ok && response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if response.status() != reqwest::StatusCode::OK {
        return Err("github_request_failed");
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "github_request_failed")?
    {
        if body
            .len()
            .checked_add(chunk.len())
            .is_none_or(|size| size > MAX_BYTES)
        {
            return Err("github_response_too_large");
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|_| "github_request_failed")
}
