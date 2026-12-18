//! Sealed GraphQL push-attribution reader and CI metadata probe for `luminovia-ci pr-auto-merge`.

use super::github::{
    GitHubTransport, HttpMethod, PUSH_QUERY, REPO_PREFIX, REPOSITORY, RequestOptions,
    encode_uri_component,
};
use super::pr_auto_merge_policy::{
    Identity, current_identity_matches, invalid_resp, is_valid_login, req,
};
use super::{CiError, is_sha40, parse_positive_decimal, safe_positive_int};
use serde_json::{Value, json};

fn is_valid_node_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'=' | b'-'))
}

/// Bind the actual GraphQL push event (when present) to the validated CI suite.
pub async fn read_source_pusher<T: GitHubTransport>(
    transport: &T,
    run: &Value,
    head: &str,
) -> Result<Option<Identity>, CiError> {
    let suite_id = run.get("check_suite_id").and_then(safe_positive_int);
    let suite_node_id = run.get("check_suite_node_id").and_then(Value::as_str);
    let run_event = run.get("event").and_then(Value::as_str);
    req(is_sha40(head)
        && run.get("head_sha").and_then(Value::as_str) == Some(head)
        && run
            .get("repository")
            .and_then(|r| r.get("full_name"))
            .and_then(Value::as_str)
            == Some(REPOSITORY)
        && run.get("path").and_then(Value::as_str) == Some(".github/workflows/ci.yml")
        && matches!(
            run_event,
            Some("pull_request" | "push" | "workflow_dispatch")
        )
        && suite_id.is_some()
        && suite_node_id.is_some_and(is_valid_node_id))?;
    let (Some(suite_id), Some(suite_node_id)) = (suite_id, suite_node_id) else {
        return Err(invalid_resp());
    };
    let gql_body = json!({
        "query": PUSH_QUERY,
        "variables": { "id": suite_node_id }
    });
    let resp = transport
        .request(
            "/graphql",
            RequestOptions {
                method: HttpMethod::Post,
                body: Some(&gql_body),
                allow_missing: false,
            },
        )
        .await?
        .ok_or_else(invalid_resp)?;
    if let Some(errors) = resp.get("errors") {
        req(errors.as_array().is_some_and(Vec::is_empty))?;
    }
    let suite = resp
        .get("data")
        .and_then(|d| d.get("node"))
        .ok_or_else(invalid_resp)?;
    req(
        suite.get("__typename").and_then(Value::as_str) == Some("CheckSuite")
            && suite.get("id").and_then(Value::as_str) == Some(suite_node_id)
            && suite.get("databaseId").and_then(safe_positive_int) == Some(suite_id)
            && suite
                .get("commit")
                .and_then(|c| c.get("oid"))
                .and_then(Value::as_str)
                == Some(head)
            && suite
                .get("commit")
                .and_then(|c| c.get("repository"))
                .and_then(|r| r.get("nameWithOwner"))
                .and_then(Value::as_str)
                == Some(REPOSITORY),
    )?;
    let Some(push) = suite.get("push") else {
        return Err(invalid_resp());
    };
    if push.is_null() {
        return Ok(None);
    }
    let prev_sha = push.get("previousSha").ok_or_else(invalid_resp)?;
    req(push.get("nextSha").and_then(Value::as_str) == Some(head)
        && push
            .get("repository")
            .and_then(|r| r.get("nameWithOwner"))
            .and_then(Value::as_str)
            == Some(REPOSITORY)
        && (prev_sha.is_null() || prev_sha.as_str().is_some_and(is_sha40)))?;
    let actor = push.get("pusher").ok_or_else(invalid_resp)?;
    let typename = actor
        .get("__typename")
        .and_then(Value::as_str)
        .ok_or_else(invalid_resp)?;
    let login = actor
        .get("login")
        .and_then(Value::as_str)
        .ok_or_else(invalid_resp)?;
    let db_id = actor
        .get("databaseId")
        .and_then(safe_positive_int)
        .ok_or_else(invalid_resp)?;
    req(matches!(typename, "User" | "Bot") && is_valid_login(login, true))?;
    if typename == "User" {
        req(!(login.len() >= 5 && login[login.len() - 5..].eq_ignore_ascii_case("[bot]")))?;
        return Ok(Some(Identity {
            id: db_id,
            login: login.to_owned(),
            account_type: "User".to_owned(),
        }));
    }
    let bare = if login.len() >= 5 && login[login.len() - 5..].eq_ignore_ascii_case("[bot]") {
        &login[..login.len() - 5]
    } else {
        login
    };
    Ok(Some(Identity {
        id: db_id,
        login: format!("{bare}[bot]"),
        account_type: "Bot".to_owned(),
    }))
}

/// CI metadata-access probe only: validate one canonical `ci.yml` run and its REST pusher identity.
pub async fn probe_source<T: GitHubTransport>(
    transport: &T,
    run_id: &str,
) -> Result<Value, CiError> {
    let parsed_id = parse_positive_decimal(run_id)
        .filter(|_| run_id.len() <= 16)
        .ok_or_else(invalid_resp)?;
    let run = transport
        .request(
            &format!("{REPO_PREFIX}/actions/runs/{run_id}"),
            RequestOptions::default(),
        )
        .await?
        .ok_or_else(invalid_resp)?;
    let head = run
        .get("head_sha")
        .and_then(Value::as_str)
        .filter(|s| is_sha40(s))
        .ok_or_else(invalid_resp)?;
    req(run.get("id").and_then(safe_positive_int) == Some(parsed_id))?;
    let suite_id = run
        .get("check_suite_id")
        .and_then(safe_positive_int)
        .ok_or_else(invalid_resp)?;
    let pusher = read_source_pusher(transport, &run, head).await?;
    if let Some(ref p) = pusher {
        let perm = transport
            .request(
                &format!(
                    "{REPO_PREFIX}/collaborators/{}/permission",
                    encode_uri_component(&p.login)
                ),
                RequestOptions::default(),
            )
            .await?
            .ok_or_else(invalid_resp)?;
        let current = perm.get("user").ok_or_else(invalid_resp)?;
        req(current_identity_matches(current, p))?;
    }
    let mut obj = serde_json::Map::new();
    obj.insert("sourceProof".to_owned(), json!(true));
    obj.insert("runId".to_owned(), json!(parsed_id));
    obj.insert("suiteId".to_owned(), json!(suite_id));
    obj.insert("head".to_owned(), json!(head));
    obj.insert("pusherKnown".to_owned(), json!(pusher.is_some()));
    if let Some(p) = pusher {
        obj.insert("pusherId".to_owned(), json!(p.id));
    }
    Ok(Value::Object(obj))
}
