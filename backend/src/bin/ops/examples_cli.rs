//! Example CLI subcommands replacing retired Node/TS integration examples
//! (previously `scripts/examples/academy-workflows.ts`,
//! `scripts/examples/course-index.ts`, and `portal-plan.mjs`).

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::process::ExitCode;
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use luminovia_backend::hex::is_lower_hex;
use luminovia_backend::identifiers::{is_uuid_any_case, is_uuid_lower, random_uuid_v4};
use serde_json::{Value, json};

const PORTAL_PLAN_USAGE: &str = "\
Usage: luminovia-ops --example-portal-plan --file <plan.json> [--url <API server>] [--request-id <UUID>] [--apply]
       luminovia-ops --example-portal-plan --list <kind> [--url <API server>] [--query <text>] [--after-id <UUID>] [--limit <1–50>]

Listing searches the current account's visible records and returns their IDs.
The default for a plan runs a rehearsal. Set --apply to write with current permissions.
Set LUMINOVIA_API_BASE_URL or use --url with the server shown in Internal Portal OpenAPI.
Set LUMINOVIA_PUBLISHABLE_KEY and LUMINOVIA_ACCESS_TOKEN in the environment.
For an unchanged retry of an apply, use the same --request-id.";

struct WorkflowOp {
    name: &'static str,
    path: &'static str,
    statuses: &'static [u16],
}

const WORKFLOW_OPS: &[WorkflowOp] = &[
    WorkflowOp {
        name: "invite-account",
        path: "functions/v1/accounts/v1/academy/users",
        statuses: &[200, 201, 202],
    },
    WorkflowOp {
        name: "invite-learner",
        path: "functions/v1/accounts/v1/academy/company-invitations",
        statuses: &[202],
    },
    WorkflowOp {
        name: "draft-options",
        path: "rest/v1/rpc/academy_course_draft_options",
        statuses: &[200],
    },
    WorkflowOp {
        name: "create-draft",
        path: "rest/v1/rpc/academy_create_course_draft",
        statuses: &[200],
    },
    WorkflowOp {
        name: "draft-schedule",
        path: "rest/v1/rpc/academy_draft_schedule",
        statuses: &[200],
    },
    WorkflowOp {
        name: "save-draft-schedule",
        path: "rest/v1/rpc/academy_save_draft_schedule",
        statuses: &[200],
    },
    WorkflowOp {
        name: "instructor-candidates",
        path: "rest/v1/rpc/academy_course_instructor_candidates",
        statuses: &[200],
    },
    WorkflowOp {
        name: "assign-instructor",
        path: "rest/v1/rpc/academy_assign_course_instructor",
        statuses: &[200],
    },
    WorkflowOp {
        name: "publish-course",
        path: "rest/v1/rpc/academy_publish_course",
        statuses: &[200],
    },
    WorkflowOp {
        name: "invite-portal-account",
        path: "functions/v1/accounts/v1/invitations",
        statuses: &[200],
    },
    WorkflowOp {
        name: "invite-portal-participant",
        path: "functions/v1/accounts/v1/company-participant-invitations",
        statuses: &[202],
    },
    WorkflowOp {
        name: "create-portal-template",
        path: "rest/v1/rpc/save_course_template",
        statuses: &[200],
    },
    WorkflowOp {
        name: "create-portal-run",
        path: "rest/v1/rpc/save_course_run",
        statuses: &[200],
    },
    WorkflowOp {
        name: "portal-permissions",
        path: "rest/v1/rpc/get_my_permissions",
        statuses: &[200],
    },
    WorkflowOp {
        name: "portal-chat-members",
        path: "rest/v1/rpc/chat_room_members",
        statuses: &[200],
    },
    WorkflowOp {
        name: "acknowledge-portal-announcement",
        path: "rest/v1/rpc/acknowledge_announcement",
        statuses: &[200],
    },
    WorkflowOp {
        name: "cancel-portal-course-request",
        path: "rest/v1/rpc/cancel_client_request",
        statuses: &[204],
    },
];

fn jwt_role(token: &str) -> Option<String> {
    let mut parts = token.split('.');
    let (Some(h), Some(p), Some(s), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let is_b64url = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    if !is_b64url(h) || !is_b64url(p) || !is_b64url(s) {
        return None;
    }
    let decoded = URL_SAFE_NO_PAD.decode(p).ok()?;
    let val: Value = serde_json::from_slice(&decoded).ok()?;
    val.get("role").and_then(Value::as_str).map(str::to_owned)
}

fn valid_publishable_key(key: &str) -> bool {
    if let Some(rest) = key.strip_prefix("sb_publishable_") {
        return !rest.is_empty()
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    }
    jwt_role(key).as_deref() == Some("anon")
}

fn parse_api_base(raw: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(raw).ok()?;
    let is_127 = url.host_str() == Some("127.0.0.1");
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let scheme_ok = url.scheme() == "https" || (loopback && url.scheme() == "http");
    let _ = is_127;
    if !scheme_ok
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    if !matches!(url.path(), "/" | "/backend" | "/backend/") {
        return None;
    }
    Some(url)
}

fn parse_strict_https_or_127(raw: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(raw).ok()?;
    let scheme_ok =
        url.scheme() == "https" || (url.scheme() == "http" && url.host_str() == Some("127.0.0.1"));
    if !scheme_ok
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "/" | "/backend" | "/backend/")
    {
        return None;
    }
    Some(url)
}

fn build_client(secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(secs))
        .build()
        .map_err(|e| e.to_string())
}

fn is_safe_code(code: &str, max_len: usize, allow_lower: bool) -> bool {
    !code.is_empty()
        && code.len() <= max_len
        && code.bytes().all(|b| {
            b.is_ascii_uppercase()
                || b.is_ascii_digit()
                || b == b'_'
                || (allow_lower && b.is_ascii_lowercase())
        })
}

pub async fn run_example_academy_workflow(args: &[String]) -> ExitCode {
    let mut stdin_buf = String::new();
    if std::io::stdin().read_to_string(&mut stdin_buf).is_err() {
        eprintln!("Pass a JSON request object on stdin.");
        return ExitCode::from(2);
    }
    let env: BTreeMap<String, String> = std::env::vars().collect();
    match academy_workflow_impl(args, &stdin_buf, &env).await {
        Ok((code, out)) => {
            if let Some(body) = out {
                println!("{body}");
            }
            ExitCode::from(code)
        }
        Err((code, msg)) => {
            eprintln!("{msg}");
            ExitCode::from(code)
        }
    }
}

pub async fn academy_workflow_impl(
    args: &[String],
    stdin_json: &str,
    env: &BTreeMap<String, String>,
) -> Result<(u8, Option<String>), (u8, String)> {
    let names: Vec<&str> = WORKFLOW_OPS.iter().map(|o| o.name).collect();
    let Some(cmd) = args.first().filter(|_| args.len() == 1) else {
        return Err((2, format!("Choose one operation: {}.", names.join(", "))));
    };
    let Some(op) = WORKFLOW_OPS.iter().find(|o| o.name == cmd.as_str()) else {
        return Err((2, format!("Choose one operation: {}.", names.join(", "))));
    };

    let base_raw = env
        .get("LUMINOVIA_API_BASE_URL")
        .map(String::as_str)
        .unwrap_or("");
    let api_key = env
        .get("LUMINOVIA_PUBLISHABLE_KEY")
        .map(String::as_str)
        .unwrap_or("");
    let access_token = env
        .get("LUMINOVIA_ACCESS_TOKEN")
        .map(String::as_str)
        .unwrap_or("");

    let Some(base_url) = parse_strict_https_or_127(base_raw) else {
        return Err((
            2,
            "Set LUMINOVIA_API_BASE_URL to the server shown in your edition's OpenAPI.".to_owned(),
        ));
    };
    if !valid_publishable_key(api_key) {
        return Err((
            2,
            "Set LUMINOVIA_PUBLISHABLE_KEY to the public API key.".to_owned(),
        ));
    }
    if jwt_role(access_token).as_deref() != Some("authenticated") {
        return Err((
            2,
            "Set LUMINOVIA_ACCESS_TOKEN to the actor's short-lived access token.".to_owned(),
        ));
    }

    let payload: Value = serde_json::from_str(stdin_json)
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| (2, "Pass a JSON request object on stdin.".to_owned()))?;

    if op.name == "invite-account"
        && (payload.get("mode").and_then(Value::as_str) != Some("invite")
            || payload.get("password").is_some())
    {
        return Err((
            2,
            "This example supports account invitations without a password field.".to_owned(),
        ));
    }

    let prefix = base_url.as_str().trim_end_matches('/');
    let endpoint = format!("{prefix}/{}", op.path);
    let client =
        build_client(15).map_err(|_| (1, "The request or JSON response failed.".to_owned()))?;
    let resp = client
        .post(&endpoint)
        .header("Authorization", format!("Bearer {access_token}"))
        .header("apikey", api_key)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(payload.to_string())
        .send()
        .await
        .map_err(|_| (1, "The request or JSON response failed.".to_owned()))?;

    let status = resp.status().as_u16();
    if !op.statuses.contains(&status) {
        let body: Option<Value> = resp.json().await.ok();
        let code = body
            .as_ref()
            .and_then(|v| v.get("error").or_else(|| v.get("code")))
            .and_then(Value::as_str)
            .filter(|c| is_safe_code(c, 64, true));
        return Err((
            1,
            match code {
                Some(c) => format!("HTTP {status} ({c})"),
                None => format!("HTTP {status}"),
            },
        ));
    }
    if status == 204 {
        return Ok((0, None));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|_| (1, "The request or JSON response failed.".to_owned()))?;
    Ok((0, Some(val.to_string())))
}

pub async fn run_example_course_index(args: &[String]) -> ExitCode {
    let env: BTreeMap<String, String> = std::env::vars().collect();
    match course_index_impl(args, &env).await {
        Ok((body, code)) => {
            println!("{body}");
            ExitCode::from(code)
        }
        Err((code, msg)) => {
            eprintln!("{msg}");
            ExitCode::from(code)
        }
    }
}

pub async fn course_index_impl(
    args: &[String],
    env: &BTreeMap<String, String>,
) -> Result<(String, u8), (u8, String)> {
    let api_base = env
        .get("LUMINOVIA_API_BASE_URL")
        .map(String::as_str)
        .unwrap_or("");
    let key = env
        .get("LUMINOVIA_INTEGRATION_KEY")
        .map(String::as_str)
        .unwrap_or("");
    if args.len() > 1 {
        return Err((
            2,
            "Pass the previous next_cursor as the only optional argument.".to_owned(),
        ));
    }
    let cursor = args.first().map(String::as_str).unwrap_or("");
    let Some(base_url) = parse_strict_https_or_127(api_base) else {
        return Err((
            2,
            "Set LUMINOVIA_API_BASE_URL to the API base shown in OpenAPI.".to_owned(),
        ));
    };
    let key_ok = key
        .strip_prefix("lvi_")
        .and_then(|rest| rest.split_once('_'))
        .is_some_and(|(id, secret)| is_uuid_lower(id) && is_lower_hex(secret, 64));
    if !key_ok {
        return Err((
            2,
            "Set LUMINOVIA_INTEGRATION_KEY to a course-index key.".to_owned(),
        ));
    }
    if !cursor.is_empty() && !is_uuid_lower(cursor) {
        return Err((
            2,
            "Pass the previous next_cursor as the only optional argument.".to_owned(),
        ));
    }

    let prefix = base_url.as_str().trim_end_matches('/');
    let mut url = reqwest::Url::parse(&format!("{prefix}/functions/v1/company-integration"))
        .map_err(|_| (1, "The course index request failed.".to_owned()))?;
    url.query_pairs_mut().append_pair("limit", "25");
    if !cursor.is_empty() {
        url.query_pairs_mut().append_pair("after", cursor);
    }

    let client =
        build_client(15).map_err(|_| (1, "The course index request failed.".to_owned()))?;
    let resp = client
        .get(url)
        .header("Authorization", format!("Bearer {key}"))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|_| (1, "The course index request failed.".to_owned()))?;
    let status = resp.status().as_u16();
    let text = resp
        .text()
        .await
        .map_err(|_| (1, "The course index request failed.".to_owned()))?;
    if status != 200 {
        eprintln!("HTTP {status}");
        return Ok((text, 1));
    }
    Ok((text, 0))
}

fn valid_op_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key.bytes().next().is_some_and(|b| b.is_ascii_alphabetic())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn valid_plan(doc: &Value, apply: bool) -> bool {
    if doc.get("format").and_then(Value::as_str) != Some("luminovia.platform.plan")
        || doc.get("version").and_then(Value::as_u64) != Some(1)
    {
        return false;
    }
    let Some(ops) = doc.get("operations").and_then(Value::as_array) else {
        return false;
    };
    if ops.is_empty() || ops.len() > 25 {
        return false;
    }
    let all_valid = ops.iter().all(|op| {
        op.get("key")
            .and_then(Value::as_str)
            .is_some_and(valid_op_key)
            && op.get("kind").and_then(Value::as_str).is_some()
            && op
                .get("action")
                .and_then(Value::as_str)
                .is_some_and(|a| matches!(a, "read" | "create" | "update" | "archive" | "delete"))
    });
    if !all_valid {
        return false;
    }
    let deletion = ops
        .iter()
        .find(|op| op.get("action").and_then(Value::as_str) == Some("delete"));
    let Some(del) = deletion else {
        return true;
    };
    if ops.len() != 1 {
        return false;
    }
    if !apply {
        return true;
    }
    del.get("revision")
        .and_then(Value::as_str)
        .is_some_and(|r| is_lower_hex(r, 64))
        && del
            .get("values")
            .and_then(|v| v.get("confirmation"))
            .and_then(Value::as_str)
            == Some("DELETE")
}

fn valid_target_page(result: &Value) -> bool {
    let Some(items) = result.get("items").and_then(Value::as_array) else {
        return false;
    };
    if items.len() > 50 {
        return false;
    }
    let items_ok = items.iter().all(|item| {
        item.get("id")
            .and_then(Value::as_str)
            .is_some_and(is_uuid_any_case)
            && item.get("label").and_then(Value::as_str).is_some()
    });
    let cursor_ok = match result.get("next_cursor") {
        Some(Value::Null) => true,
        Some(Value::String(s)) => is_uuid_any_case(s),
        _ => false,
    };
    items_ok && cursor_ok
}

fn valid_plan_result(result: &Value) -> bool {
    result.get("format").and_then(Value::as_str) == Some("luminovia.platform.result")
        && result.get("version").and_then(Value::as_u64) == Some(1)
        && result.get("applied").is_some_and(Value::is_boolean)
        && result.get("results").is_some_and(Value::is_array)
}

#[derive(Default)]
struct PlanCliOpts {
    url: Option<String>,
    file: Option<String>,
    list: Option<String>,
    query: Option<String>,
    after_id: Option<String>,
    limit: Option<String>,
    request_id: Option<String>,
    apply: bool,
    help: bool,
}

fn parse_plan_args(args: &[String]) -> Result<PlanCliOpts, ()> {
    let mut opts = PlanCliOpts::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--apply" => opts.apply = true,
            "--help" | "-h" => opts.help = true,
            flag @ ("--url" | "--file" | "--list" | "--query" | "--after-id" | "--limit"
            | "--request-id") => {
                let val = args.get(i + 1).ok_or(())?.clone();
                i += 1;
                match flag {
                    "--url" => opts.url = Some(val),
                    "--file" => opts.file = Some(val),
                    "--list" => opts.list = Some(val),
                    "--query" => opts.query = Some(val),
                    "--after-id" => opts.after_id = Some(val),
                    "--limit" => opts.limit = Some(val),
                    "--request-id" => opts.request_id = Some(val),
                    _ => return Err(()),
                }
            }
            _ => return Err(()),
        }
        i += 1;
    }
    Ok(opts)
}

pub async fn run_example_portal_plan(args: &[String]) -> ExitCode {
    let env: BTreeMap<String, String> = std::env::vars().collect();
    match portal_plan_impl(args, &env).await {
        Ok(Some(out)) => {
            println!("{out}");
            ExitCode::SUCCESS
        }
        Ok(None) => ExitCode::SUCCESS,
        Err((code, msg)) => {
            eprintln!("{msg}");
            ExitCode::from(code)
        }
    }
}

pub async fn portal_plan_impl(
    args: &[String],
    env: &BTreeMap<String, String>,
) -> Result<Option<String>, (u8, String)> {
    let opts = parse_plan_args(args).map_err(|_| (2, PORTAL_PLAN_USAGE.to_owned()))?;
    if opts.help {
        println!("{PORTAL_PLAN_USAGE}");
        return Ok(None);
    }
    let listing = opts.list.is_some();
    let has_search = opts.query.is_some() || opts.after_id.is_some() || opts.limit.is_some();
    if (listing && (opts.file.is_some() || opts.apply || opts.request_id.is_some()))
        || (!listing && (opts.file.is_none() || has_search))
    {
        return Err((2, PORTAL_PLAN_USAGE.to_owned()));
    }

    let base_raw = opts
        .url
        .as_deref()
        .or_else(|| env.get("LUMINOVIA_API_BASE_URL").map(String::as_str))
        .unwrap_or("");
    let Some(base_url) = parse_api_base(base_raw) else {
        return Err((
            2,
            "Use the Internal Portal API server URL from OpenAPI.".to_owned(),
        ));
    };
    let api_key = env
        .get("LUMINOVIA_PUBLISHABLE_KEY")
        .map(String::as_str)
        .unwrap_or("");
    let access_token = env
        .get("LUMINOVIA_ACCESS_TOKEN")
        .map(String::as_str)
        .unwrap_or("");
    if !valid_publishable_key(api_key) {
        return Err((
            2,
            "Set LUMINOVIA_PUBLISHABLE_KEY to the public API key.".to_owned(),
        ));
    }
    if jwt_role(access_token).as_deref() != Some("authenticated") {
        return Err((
            2,
            "Set LUMINOVIA_ACCESS_TOKEN to a current human account access token.".to_owned(),
        ));
    }

    let rpc_name = if listing {
        "platform_json_targets"
    } else {
        "platform_json_plan"
    };
    let endpoint = format!(
        "{}/rest/v1/rpc/{rpc_name}",
        base_url.as_str().trim_end_matches('/')
    );

    let payload = if let Some(kind) = opts.list.as_deref() {
        let kind_ok = !kind.is_empty()
            && kind.len() <= 80
            && kind.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
            && kind
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        let query_ok = opts
            .query
            .as_deref()
            .is_none_or(|q| q.chars().count() <= 120);
        let after_ok = opts.after_id.as_deref().is_none_or(is_uuid_any_case);
        let limit_num: Option<u64> = match opts.limit.as_deref() {
            None => None,
            Some(s) => match s.parse::<u64>() {
                Ok(n) if (1..=50).contains(&n) => Some(n),
                _ => return Err((2, "Choose a resource kind, a query up to 120 characters, a UUID cursor and a limit from 1 to 50.".to_owned())),
            },
        };
        if !kind_ok || !query_ok || !after_ok {
            return Err((2, "Choose a resource kind, a query up to 120 characters, a UUID cursor and a limit from 1 to 50.".to_owned()));
        }
        json!({
            "p_kind": kind,
            "p_query": opts.query,
            "p_after_id": opts.after_id,
            "p_limit": limit_num,
        })
    } else {
        let request_id = match opts.request_id {
            Some(id) => id,
            None => random_uuid_v4().map_err(|e| (1, e.to_string()))?,
        };
        if !is_uuid_any_case(&request_id) {
            return Err((2, "Use a UUID for --request-id.".to_owned()));
        }
        let file = opts.file.as_deref().unwrap_or("");
        let doc: Value = fs::read_to_string(file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .ok_or_else(|| (2, "Use --file with a readable JSON plan.".to_owned()))?;
        if !valid_plan(&doc, opts.apply) {
            return Err((
                2,
                "Use a version 1 platform plan with one to 25 operations. A deletion must be the only operation. Applying it requires its reviewed fingerprint as revision and a typed DELETE confirmation.".to_owned(),
            ));
        }
        eprintln!("Request ID: {request_id}");
        json!({
            "p_document": doc,
            "p_request_id": request_id,
            "p_apply": opts.apply,
        })
    };

    let fail_msg = if opts.apply {
        "No valid server result was received. For an unchanged apply retry, reuse the request ID above."
    } else {
        "No valid server result was received."
    };
    let client = build_client(30).map_err(|_| (1, fail_msg.to_owned()))?;
    let resp = client
        .post(&endpoint)
        .header("Authorization", format!("Bearer {access_token}"))
        .header("apikey", api_key)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(payload.to_string())
        .send()
        .await
        .map_err(|_| (1, fail_msg.to_owned()))?;

    let status = resp.status();
    if !status.is_success() {
        let body: Option<Value> = resp.json().await.ok();
        let code = body
            .as_ref()
            .and_then(|v| v.get("code"))
            .and_then(Value::as_str)
            .filter(|c| is_safe_code(c, 16, false));
        return Err((
            1,
            match code {
                Some(c) => format!("HTTP {} ({c})", status.as_u16()),
                None => format!("HTTP {}", status.as_u16()),
            },
        ));
    }

    let result: Value = resp.json().await.map_err(|_| (1, fail_msg.to_owned()))?;
    let valid = if listing {
        valid_target_page(&result)
    } else {
        valid_plan_result(&result)
    };
    if !valid {
        return Err((
            1,
            if listing {
                "The server did not return a valid target page."
            } else {
                "The server did not return a version 1 platform result."
            }
            .to_owned(),
        ));
    }
    let output = result.to_string();
    if output.contains(access_token) || output.contains(api_key) {
        return Err((
            1,
            "The server returned a credential in its response.".to_owned(),
        ));
    }
    if !listing && result.get("applied").and_then(Value::as_bool) != Some(opts.apply) {
        return Err((
            1,
            "The result did not confirm the requested execution mode.".to_owned(),
        ));
    }
    Ok(Some(output))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, extract::State, http::StatusCode, response::IntoResponse, routing::post};
    use std::sync::{Arc, Mutex};
    use tempfile::TempDir;
    use tokio::net::TcpListener;

    fn jwt(role: &str) -> String {
        let payload = URL_SAFE_NO_PAD.encode(json!({ "role": role }).to_string().as_bytes());
        format!("eyJhbGciOiJIUzI1NiJ9.{payload}.fictional")
    }

    type RpcCalls = Arc<Mutex<Vec<(String, Value)>>>;
    type RpcHandler = Arc<dyn Fn(String, Value) -> (StatusCode, Value) + Send + Sync>;

    async fn start_rpc_server(
        handler: impl Fn(String, Value) -> (StatusCode, Value) + Send + Sync + 'static,
    ) -> (String, RpcCalls) {
        let calls: RpcCalls = Arc::new(Mutex::new(Vec::new()));
        let calls_c = Arc::clone(&calls);
        let handler: RpcHandler = Arc::new(handler);
        let app = Router::new()
            .route(
                "/{*rest}",
                post(
                    |State((calls, h)): State<(RpcCalls, RpcHandler)>,
                     uri: axum::http::Uri,
                     axum::Json(body): axum::Json<Value>| async move {
                        let path = uri.path().to_owned();
                        calls.lock().unwrap().push((path.clone(), body.clone()));
                        let (status, resp) = h(path, body);
                        (status, axum::Json(resp)).into_response()
                    },
                ),
            )
            .with_state((calls_c, handler));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (format!("http://{addr}"), calls)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn portal_plan_rehearses_applies_and_rejects_bad_credentials() {
        let (origin, calls) = start_rpc_server(|_path, body| {
            let applied = body
                .get("p_apply")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            (
                StatusCode::OK,
                json!({
                    "format": "luminovia.platform.result",
                    "version": 1,
                    "applied": applied,
                    "results": []
                }),
            )
        })
        .await;
        let dir = TempDir::new().unwrap();
        let plan = dir.path().join("plan.json");
        fs::write(
            &plan,
            json!({
                "format": "luminovia.platform.plan",
                "version": 1,
                "operations": [{"key": "read_co", "kind": "company", "action": "read"}]
            })
            .to_string(),
        )
        .unwrap();

        let mut env = BTreeMap::new();
        env.insert(
            "LUMINOVIA_API_BASE_URL".to_owned(),
            format!("{origin}/backend"),
        );
        env.insert(
            "LUMINOVIA_PUBLISHABLE_KEY".to_owned(),
            "sb_publishable_fictional".to_owned(),
        );
        env.insert("LUMINOVIA_ACCESS_TOKEN".to_owned(), jwt("authenticated"));

        let out = portal_plan_impl(
            &["--file".to_owned(), plan.to_string_lossy().into_owned()],
            &env,
        )
        .await
        .unwrap()
        .unwrap();
        let parsed: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(parsed["applied"], false);
        assert_eq!(calls.lock().unwrap().len(), 1);

        let mut bad_env = env.clone();
        bad_env.insert("LUMINOVIA_ACCESS_TOKEN".to_owned(), jwt("service_role"));
        let (code, _) = portal_plan_impl(
            &["--file".to_owned(), plan.to_string_lossy().into_owned()],
            &bad_env,
        )
        .await
        .unwrap_err();
        assert_eq!(code, 2);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn academy_workflow_validates_inputs_and_handles_204() {
        let (origin, _) = start_rpc_server(|path, _| {
            if path.ends_with("cancel_client_request") {
                (StatusCode::NO_CONTENT, Value::Null)
            } else {
                (StatusCode::OK, json!(["jobs.manage"]))
            }
        })
        .await;
        let mut env = BTreeMap::new();
        env.insert("LUMINOVIA_API_BASE_URL".to_owned(), origin);
        env.insert("LUMINOVIA_PUBLISHABLE_KEY".to_owned(), jwt("anon"));
        env.insert("LUMINOVIA_ACCESS_TOKEN".to_owned(), jwt("authenticated"));

        let (code, body) = academy_workflow_impl(&["portal-permissions".to_owned()], "{}", &env)
            .await
            .unwrap();
        assert_eq!(code, 0);
        assert_eq!(body.unwrap(), r#"["jobs.manage"]"#);

        let (code2, body2) = academy_workflow_impl(
            &["cancel-portal-course-request".to_owned()],
            r#"{"p_request_id":"e3333333-3333-4333-8333-333333333333"}"#,
            &env,
        )
        .await
        .unwrap();
        assert_eq!(code2, 0);
        assert!(body2.is_none());

        let (err_code, _) = academy_workflow_impl(
            &["invite-account".to_owned()],
            r#"{"mode":"invite","password":"secret"}"#,
            &env,
        )
        .await
        .unwrap_err();
        assert_eq!(err_code, 2);
    }
}
