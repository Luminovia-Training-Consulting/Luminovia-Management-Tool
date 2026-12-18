//! Shared local disposable Supabase stack helpers for Academy rehearsals.

use super::{CliError, repo_root, run_clean_cmd};
use jiff::{SignedDuration, Timestamp};
use luminovia_backend::hex::is_lower_hex;
use luminovia_backend::identifiers::random_uuid_v4;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, ORIGIN};
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct LocalStackInfo {
    pub project: String,
    pub port: u16,
    pub origin: String,
    pub base_url: String,
    pub anon_key: String,
    pub service_role_key: String,
}

#[derive(Debug, Clone)]
pub struct Actor {
    pub id: String,
    pub token: String,
}

pub fn read_local_stack_config(cwd: &Path) -> Result<(String, u16, String), CliError> {
    let config = fs::read_to_string(cwd.join("supabase/config.toml"))
        .map_err(|_| CliError::new("Failed to read supabase/config.toml"))?;
    let mut section = String::new();
    let mut project: Option<String> = None;
    let mut port: Option<u16> = None;
    let mut site_url: Option<String> = None;
    for raw in config.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_owned();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim().trim_matches('"');
        if section.is_empty() && key == "project_id" {
            project = Some(val.to_owned());
        } else if section == "api" && key == "port" {
            port = val.parse::<u16>().ok();
        } else if section == "auth" && key == "site_url" {
            site_url = Some(val.to_owned());
        }
    }
    let project = project
        .filter(|p| {
            p.strip_prefix("luminovia-portal-test-")
                .is_some_and(|hex| is_lower_hex(hex, 8))
        })
        .ok_or_else(|| CliError::new("Only a random local test project may be rehearsed."))?;
    let port = port.ok_or_else(|| CliError::new("Missing isolated API port."))?;
    let origin = site_url
        .filter(|s| {
            s.strip_prefix("http://127.0.0.1:")
                .is_some_and(|p| p.parse::<u16>().is_ok())
        })
        .ok_or_else(|| CliError::new("Missing isolated loopback application origin."))?;
    Ok((project, port, origin))
}

pub async fn load_local_stack(cwd: &Path) -> Result<LocalStackInfo, CliError> {
    if std::env::var("PORTAL_TEST_MODE").ok().as_deref() != Some("1") {
        return Err(CliError::new(
            "Disposable rehearsal only (PORTAL_TEST_MODE=1 required).",
        ));
    }
    let (project, port, origin) = read_local_stack_config(cwd)?;
    let cli = {
        #[cfg(windows)]
        let p = cwd.join("node_modules/.bin/supabase.exe");
        #[cfg(not(windows))]
        let p = cwd.join("node_modules/.bin/supabase");
        if p.exists() {
            p
        } else {
            repo_root()?.join(if cfg!(windows) {
                "node_modules/.bin/supabase.exe"
            } else {
                "node_modules/.bin/supabase"
            })
        }
    };
    let path_env = std::env::var("PATH").unwrap_or_default();
    let docker_host = std::env::var("DOCKER_HOST").ok();
    let mut env_pairs: Vec<(&str, &str)> = vec![("PATH", &path_env)];
    if let Some(ref dh) = docker_host {
        env_pairs.push(("DOCKER_HOST", dh.as_str()));
    }
    let (status, stdout, _) = run_clean_cmd(
        &cli,
        &["status", "--output", "json"],
        Some(cwd),
        &env_pairs,
        None,
        30_000,
    )
    .await?;
    if status != 0 {
        return Err(CliError::new("supabase status failed"));
    }
    let info: Value = serde_json::from_slice(&stdout)
        .map_err(|_| CliError::new("Invalid supabase status JSON"))?;
    let base_url = format!("http://127.0.0.1:{port}");
    if info.get("API_URL").and_then(Value::as_str) != Some(base_url.as_str()) {
        return Err(CliError::new("API_URL does not match isolated config.toml"));
    }
    let anon_key = info["ANON_KEY"]
        .as_str()
        .ok_or_else(|| CliError::new("Missing ANON_KEY"))?
        .to_owned();
    let service_role_key = info["SERVICE_ROLE_KEY"]
        .as_str()
        .ok_or_else(|| CliError::new("Missing SERVICE_ROLE_KEY"))?
        .to_owned();
    Ok(LocalStackInfo {
        project,
        port,
        origin,
        base_url,
        anon_key,
        service_role_key,
    })
}

pub async fn run_psql(project: &str, sql: &str) -> Result<String, CliError> {
    let container = format!("supabase_db_{project}");
    let path_env = std::env::var("PATH").unwrap_or_default();
    let docker_host = std::env::var("DOCKER_HOST").ok();
    let mut env_pairs: Vec<(&str, &str)> = vec![("PATH", &path_env)];
    if let Some(ref dh) = docker_host {
        env_pairs.push(("DOCKER_HOST", dh.as_str()));
    }
    let (status, stdout, stderr) = run_clean_cmd(
        Path::new("docker"),
        &[
            "exec",
            "-i",
            &container,
            "psql",
            "-U",
            "postgres",
            "-d",
            "postgres",
            "-XqAt",
            "-v",
            "ON_ERROR_STOP=1",
        ],
        None,
        &env_pairs,
        Some(sql.as_bytes()),
        30_000,
    )
    .await?;
    if status != 0 {
        let msg = String::from_utf8_lossy(&stderr);
        return Err(CliError::new(format!("psql failed: {}", msg.trim())));
    }
    Ok(String::from_utf8_lossy(&stdout).trim().to_owned())
}

pub fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, CliError> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| CliError::new(format!("HTTP client build failed: {e}")))
}

pub fn day_iso(now: Timestamp, days_tenths: i64) -> Result<String, CliError> {
    let secs = days_tenths * 8_640;
    let ts = now
        .checked_add(SignedDuration::from_secs(secs))
        .map_err(|_| CliError::new("timestamp overflow"))?;
    let dt = jiff::tz::TimeZone::UTC.to_datetime(ts);
    let ms = dt.subsec_nanosecond() / 1_000_000;
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
        ms
    ))
}

pub fn rand_uuid() -> Result<String, CliError> {
    random_uuid_v4().map_err(|_| CliError::new("uuid_generation_failed"))
}

pub async fn create_actor(
    client: &reqwest::Client,
    stack: &LocalStackInfo,
    label: &str,
    role: &str,
) -> Result<Actor, CliError> {
    let email = format!("fictional-{label}-{}@example.invalid", rand_uuid()?);
    let password = format!("A!9a-{}", rand_uuid()?);
    let created = client
        .post(format!("{}/auth/v1/admin/users", stack.base_url))
        .header("apikey", &stack.service_role_key)
        .header(AUTHORIZATION, format!("Bearer {}", stack.service_role_key))
        .json(&json!({
            "email": email,
            "password": password,
            "email_confirm": true,
        }))
        .send()
        .await
        .map_err(|e| CliError::new(format!("createUser failed: {e}")))?;
    if !created.status().is_success() {
        return Err(CliError::new("Create a local fictional account failed"));
    }
    let body: Value = created
        .json()
        .await
        .map_err(|_| CliError::new("createUser JSON failed"))?;
    let id = body["id"]
        .as_str()
        .ok_or_else(|| CliError::new("createUser missing id"))?
        .to_owned();

    let role_sql = Query::insert()
        .into_table(("public", "user_roles"))
        .columns(["user_id", "role"])
        .values([Expr::val(id.as_str()).cast_as("uuid"), role.into()])
        .map_err(|_| CliError::new("sql build failed"))?
        .to_string(PostgresQueryBuilder);
    run_psql(&stack.project, &role_sql).await?;

    let signed = client
        .post(format!(
            "{}/auth/v1/token?grant_type=password",
            stack.base_url
        ))
        .header("apikey", &stack.anon_key)
        .json(&json!({
            "email": email,
            "password": password,
        }))
        .send()
        .await
        .map_err(|e| CliError::new(format!("signInWithPassword failed: {e}")))?;
    if !signed.status().is_success() {
        return Err(CliError::new("Sign in through real local Auth failed"));
    }
    let session: Value = signed
        .json()
        .await
        .map_err(|_| CliError::new("signIn JSON failed"))?;
    let token = session["access_token"]
        .as_str()
        .ok_or_else(|| CliError::new("Missing access_token"))?
        .to_owned();
    Ok(Actor { id, token })
}

pub async fn api_request(
    client: &reqwest::Client,
    stack: &LocalStackInfo,
    method: reqwest::Method,
    path: &str,
    who: Option<&Actor>,
    body: Option<&Value>,
) -> Result<reqwest::Response, CliError> {
    let mut req = client
        .request(method, format!("{}{path}", stack.base_url))
        .header(ORIGIN, &stack.origin)
        .header("apikey", &stack.anon_key);
    if let Some(actor) = who {
        req = req.header(AUTHORIZATION, format!("Bearer {}", actor.token));
    }
    if let Some(payload) = body {
        req = req.header(CONTENT_TYPE, "application/json").json(payload);
    }
    req.send()
        .await
        .map_err(|e| CliError::new(format!("HTTP request failed ({path}): {e}")))
}

pub async fn expect_json(
    resp: reqwest::Response,
    expected_status: u16,
    expected_error: Option<&str>,
) -> Result<Value, CliError> {
    let status = resp.status().as_u16();
    let ctype = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    if !ctype.contains("application/json") {
        return Err(CliError::new(format!(
            "Expected application/json, got {ctype:?}"
        )));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|_| CliError::new("Invalid JSON response"))?;
    if status != expected_status {
        let code = val
            .get("error")
            .or_else(|| val.get("code"))
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        return Err(CliError::new(format!(
            "Unexpected Academy HTTP status {status} (expected {expected_status}, code={code})"
        )));
    }
    if let Some(err) = expected_error
        && val.get("error").and_then(Value::as_str) != Some(err)
    {
        return Err(CliError::new(format!(
            "Expected error {err}, got {:?}",
            val.get("error")
        )));
    }
    Ok(val)
}
