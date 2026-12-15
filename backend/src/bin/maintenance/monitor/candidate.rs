use super::{Result, commit, github};
use serde_json::{Value, json};

pub(super) async fn candidate(journal: &Value) -> Result<Value> {
    let client = github::client()?;
    let branch = github::api(&client, "/branches/main", false)
        .await?
        .ok_or("invalid_github_main_response")?;
    let sha = branch
        .pointer("/commit/sha")
        .and_then(Value::as_str)
        .ok_or("invalid_github_main_response")?;
    let sha = commit(Some(sha)).ok_or("invalid_github_main_response")?;
    let current = journal.get("currentCommit").and_then(Value::as_str);
    if current == Some(sha) {
        return Ok(json!({"status":"current","commit":sha}));
    }
    if journal.get("failedCommit").and_then(Value::as_str) == Some(sha) {
        return Ok(json!({"status":"failed_release_suppressed","commit":sha}));
    }
    release(&client, sha).await?.map_or_else(
        || Ok(json!({"status":"waiting_for_main_release","commit":sha})),
        Ok,
    )
}

async fn release(client: &reqwest::Client, sha: &str) -> Result<Option<Value>> {
    let tag = format!("{}{sha}", super::PREFIX);
    let path = format!("/releases/tags/{tag}");
    let Some(release) = github::api(client, &path, true).await? else {
        return Ok(None);
    };
    match release.get("draft").and_then(Value::as_bool) {
        Some(true) => return Ok(None),
        Some(false) => {}
        None => return Err("release_tag_identity_mismatch"),
    }
    if release.get("tag_name").and_then(Value::as_str) != Some(&tag) {
        return Err("release_tag_identity_mismatch");
    }
    if release.get("immutable").and_then(Value::as_bool) != Some(true) {
        return Err("automatic_release_must_be_immutable");
    }
    let tagref = format!("/git/ref/tags/{tag}");
    let object = github::api(client, &tagref, false)
        .await?
        .ok_or("release_tag_commit_mismatch")?;
    if object.pointer("/object/type").and_then(Value::as_str) != Some("commit")
        || object.pointer("/object/sha").and_then(Value::as_str) != Some(sha)
    {
        return Err("release_tag_commit_mismatch");
    }
    let prefix = format!(
        "https://github.com/{}/releases/download/{tag}/",
        github::REPOSITORY
    );
    let assets = release
        .get("assets")
        .and_then(Value::as_array)
        .ok_or("missing_or_unsafe_release_asset")?;
    let mut urls = serde_json::Map::new();
    for name in ["cms-release.tar.gz", "cms-release.json"] {
        let mut found = assets.iter().filter(|a| {
            a.get("name").and_then(Value::as_str) == Some(name)
                && a.get("state").and_then(Value::as_str) == Some("uploaded")
        });
        let expected = format!("{prefix}{name}");
        if found
            .next()
            .and_then(|v| v.get("browser_download_url"))
            .and_then(Value::as_str)
            != Some(expected.as_str())
            || found.next().is_some()
        {
            return Err("missing_or_unsafe_release_asset");
        }
        urls.insert(name.to_owned(), json!(expected));
    }
    Ok(Some(
        json!({"status":"candidate","commit":sha,"assets":urls}),
    ))
}
