//! Academy CLI B operational commands and shared helpers.
//!
//! Ported from:
//! - `scripts/academy-operator-bin.mjs`
//! - `scripts/native-maintenance.mjs`
//! - `scripts/extract-git-archive.mjs`
//! - `scripts/academy-registry-operator.mjs`
//! - `scripts/academy-mail-profile.mjs`
//! - `scripts/academy-target.mjs`
//! - `scripts/academy-licence.mjs`
//! - `scripts/academy-runtime-handoff.mjs`
//! - `scripts/academy-runtime-config.mjs`
//! - `scripts/academy-staging-plan.mjs`
//! - `scripts/academy-course-material-http-check.mjs`
//! - `scripts/academy-course-material-rehearsal.mjs`
//! - `scripts/academy-swagger-http-check.mjs`

pub mod licence;
pub mod mail_target;
pub mod rehearsal;
pub mod rehearsal_env;
pub mod rehearsal_handover;
pub mod rehearsal_http;
pub mod rehearsal_stack {
    //! Shared local disposable Supabase stack helpers for Academy rehearsals.

    use super::{CliError, repo_root, run_clean_cmd};
    use jiff::{SignedDuration, Timestamp};
    use luminovia_backend::hex::is_lower_hex;
    use luminovia_backend::identifiers::random_uuid_v4;
    use luminovia_backend::problem::PROBLEM_JSON;
    use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, ORIGIN};
    use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
    use serde_json::{Value, json};
    use std::fs;
    use std::path::Path;
    use std::time::Duration;

    #[derive(Debug, Clone)]
    pub struct LocalStackInfo {
        pub project: String,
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
        if !ctype.contains("application/json") && !ctype.contains(PROBLEM_JSON) {
            return Err(CliError::new(format!(
                "Expected application/json or {PROBLEM_JSON}, got {ctype:?}"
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
}
pub mod rehearsal_swagger;
pub mod rehearsal_swagger_js {
    //! Embedded Playwright/Vite-preview matrix runner and HTTP helpers for
    //! `--academy-swagger-http-check`.

    use super::CliError;
    use super::rehearsal_stack::{LocalStackInfo, run_psql};
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use luminovia_backend::identifiers::random_uuid_v4;
    use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, ORIGIN};
    use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
    use serde_json::{Value, json};

    pub async fn req(
        client: &reqwest::Client,
        stack: &LocalStackInfo,
        method: reqwest::Method,
        path: &str,
        token: Option<&str>,
        body: Option<&Value>,
    ) -> Result<reqwest::Response, CliError> {
        let mut r = client
            .request(method, format!("{}{path}", stack.base_url))
            .header("apikey", &stack.anon_key)
            .header(ORIGIN, &stack.origin);
        if let Some(tok) = token {
            r = r.header(AUTHORIZATION, format!("Bearer {tok}"));
        }
        if let Some(b) = body {
            r = r.header(CONTENT_TYPE, "application/json").json(b);
        }
        r.send()
            .await
            .map_err(|e| CliError::new(format!("HTTP error ({path}): {e}")))
    }

    pub async fn checked_json(
        resp: reqwest::Response,
        status: u16,
        label: &str,
    ) -> Result<Value, CliError> {
        if resp.status().as_u16() != status {
            return Err(CliError::new(format!(
                "{label}: expected HTTP {status}, got {}",
                resp.status().as_u16()
            )));
        }
        resp.json()
            .await
            .map_err(|_| CliError::new(format!("{label}: invalid JSON")))
    }

    pub async fn create_participant(
        client: &reqwest::Client,
        backend: &str,
        service_key: &str,
        project: &str,
        label: &str,
    ) -> Result<(String, String, String), CliError> {
        let u1 = random_uuid_v4().map_err(|_| CliError::new("uuid_failed"))?;
        let u2 = random_uuid_v4().map_err(|_| CliError::new("uuid_failed"))?;
        let email = format!("fictional-swagger-{label}-{u1}@example.invalid");
        let password = format!("F!9a-{u2}");
        let resp = client
            .post(format!("{backend}/auth/v1/admin/users"))
            .header("apikey", service_key)
            .header(AUTHORIZATION, format!("Bearer {service_key}"))
            .json(&json!({ "email": email, "password": password, "email_confirm": true }))
            .send()
            .await
            .map_err(|_| CliError::new("Create disposable account failed"))?;
        let created = checked_json(resp, 200, "Create disposable account").await?;
        let id = created["id"]
            .as_str()
            .ok_or_else(|| CliError::new("Missing user id"))?
            .to_owned();
        let sql = Query::insert()
            .into_table(("public", "user_roles"))
            .columns(["user_id", "role"])
            .values([Expr::val(id.as_str()).cast_as("uuid"), "participant".into()])
            .map_err(|_| CliError::new("sql_build_failed"))?
            .to_string(PostgresQueryBuilder);
        run_psql(project, &sql).await?;
        Ok((email, password, id))
    }

    pub fn jwt_exp(token: &str) -> Result<i64, CliError> {
        let seg = token
            .split('.')
            .nth(1)
            .ok_or_else(|| CliError::new("Invalid JWT"))?;
        let decoded = URL_SAFE_NO_PAD
            .decode(seg.as_bytes())
            .map_err(|_| CliError::new("Invalid JWT payload"))?;
        let val: Value =
            serde_json::from_slice(&decoded).map_err(|_| CliError::new("Invalid JWT JSON"))?;
        val["exp"]
            .as_i64()
            .ok_or_else(|| CliError::new("Missing JWT exp"))
    }

    pub const SWAGGER_BROWSER_MATRIX_SCRIPT: &str = r##"
import assert from "node:assert/strict";
import { once } from "node:events";
import { readFileSync } from "node:fs";
import { expect } from "@playwright/test";
import { chromium, devices } from "playwright";
import { preview } from "vite";
import { z } from "zod";
const input = JSON.parse(readFileSync(0, "utf8"));
const { site, backend, outDir, name, openApiSchema, browserUsers, own, audit } = input;
const schema = z.fromJSONSchema(openApiSchema);
const server = await preview({
  configFile: false,
  build: { outDir },
  preview: { host: "127.0.0.1", port: Number(new URL(site).port), strictPort: true },
});
let browser;
try {
  browser = await chromium.launch({ headless: true });
  for (const profile of [
    { name: "desktop", use: { viewport: { width: 1280, height: 900 } } },
    { name: "mobile", use: devices["Pixel 7"] },
  ]) {
    for (const language of ["de", "en"]) {
      for (const theme of ["light", "dark"]) {
        const actor = browserUsers[language];
        const context = await browser.newContext({ ...profile.use, baseURL: site });
        try {
          await context.addInitScript(
            ({ language, theme }) => {
              localStorage.setItem("luminovia.language", language);
              localStorage.setItem("luminovia.theme", theme);
            },
            { language, theme },
          );
          const page = await context.newPage();
          const entry = theme === "dark" ? "/api/swagger" : "/api/docs";
          await page.goto(entry);
          await expect(page).toHaveURL(/\/login$/, { timeout: 15_000 });
          await page.locator("#email").fill(language === "de" ? actor.email.toUpperCase() : actor.email);
          await page.locator("#password").fill(actor.password);
          await page.locator("form button[type=submit]").press("Enter");
          await expect(page).toHaveURL(new RegExp(entry + "$"), { timeout: 25_000 });
          if (entry.endsWith("/swagger")) await page.locator('a[href="/api/docs"]').press("Enter");
          const search = page.getByRole("searchbox", {
            name: language === "de" ? "Schnittstellen suchen" : "Search operations",
          });
          await expect(search).toBeVisible({ timeout: 25_000 });
          await expect(page.locator("html")).toHaveAttribute("lang", language);
          await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
          const authorize = language === "de" ? "Mit meinem Konto autorisieren" : "Authorize with my account";
          await page.getByRole("button", { name: authorize }).press("Enter");
          for (const [path, status] of [[own, 200], [audit, 403]]) {
            await search.fill(`post ${path}`);
            await search.press("Enter");
            await page.locator(".opblock-post .opblock-summary-control")
              .filter({ has: page.locator(`[data-path="${path}"]`) }).press("Enter");
            const expanded = page.locator(".opblock.is-open");
            await expanded.getByRole("button", { name: "Try it out", exact: true }).press("Enter");
            await expanded.locator("textarea").fill("{}");
            const observed = page.waitForResponse(
              (r) => r.url() === backend + path && r.request().method() === "POST",
            );
            await expanded.getByRole("button", { name: "Execute", exact: true }).press("Enter");
            const result = await observed;
            assert.equal(result.status(), status, path);
            const json = await result.json();
            if (status === 200) schema.parse(json);
            else assert.equal(json.code, "42501");
            await expect(expanded.locator(".curl-command")).not.toContainText(/authorization|apikey/i);
          }
          const disable = language === "de" ? "Anfragen deaktivieren" : "Disable requests";
          await page.getByRole("button", { name: disable }).press("Enter");
          await expect(page.getByRole("button", { name: "Execute", exact: true })).toHaveCount(0);
          await page.getByRole("link", { name: "Swagger UI" }).click();
          await expect(page.getByRole("heading", { name: "Swagger UI" })).toBeVisible();
          await expect(page.locator('a[href="/api/workflows.json"]')).toBeVisible();
          if (profile.name === "mobile") await page.setViewportSize({ width: 320, height: 700 });
          assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= globalThis.innerWidth));
          const manifest = await (await context.request.get("/manifest.webmanifest")).json();
          assert.equal(manifest.name, name);
        } finally {
          await context.close();
        }
      }
    }
  }
} finally {
  await browser?.close();
  server.httpServer.close();
  if (server.httpServer.listening) await once(server.httpServer, "close");
}
"##;
}
pub mod runtime_config;
pub mod staging;
pub mod staging_schema;
pub mod tools;

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// Structured error carrying a canonical error code and process exit status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliError {
    pub code: String,
    pub exit_code: u8,
}

impl CliError {
    pub fn new(code: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            exit_code: 1,
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.code)
    }
}

impl std::error::Error for CliError {}

#[cfg(unix)]
pub fn current_uid() -> u32 {
    rustix::process::getuid().as_raw()
}

#[cfg(not(unix))]
pub fn current_uid() -> u32 {
    0
}

#[cfg(unix)]
pub fn same_canonical_path(path: &Path) -> bool {
    fs::canonicalize(path).is_ok_and(|canon| canon == path)
}

#[cfg(not(unix))]
pub fn same_canonical_path(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_symlink())
        && fs::canonicalize(path).is_ok()
}

#[cfg(unix)]
pub fn open_nofollow_readonly(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(not(unix))]
pub fn open_nofollow_readonly(path: &Path) -> io::Result<File> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "refusing symbolic link",
        ));
    }
    OpenOptions::new().read(true).open(path)
}

#[cfg(unix)]
pub fn open_private_new(path: &Path, mode: u32) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(mode)
        .open(path)
}

#[cfg(not(unix))]
pub fn open_private_new(path: &Path, _mode: u32) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

#[cfg(unix)]
pub fn set_mode(path: &Path, mode: u32) -> Result<(), CliError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|e| CliError::new(format!("chmod_failed: {e}")))
}

#[cfg(not(unix))]
pub fn set_mode(_path: &Path, _mode: u32) -> Result<(), CliError> {
    Ok(())
}

#[cfg(unix)]
pub fn metadata_identity(meta: &fs::Metadata) -> (u64, u64, i64, i64) {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino(), meta.mtime_nsec(), meta.ctime_nsec())
}

#[cfg(not(unix))]
pub fn metadata_identity(meta: &fs::Metadata) -> (u64, u64, i64, i64) {
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    (meta.len(), 0, modified, modified)
}

/// Read up to `max_bytes` from stdin, rejecting oversized streams.
pub fn read_bounded_stdin(max_bytes: usize) -> Result<Vec<u8>, CliError> {
    let mut buf = Vec::new();
    io::stdin()
        .lock()
        .take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| CliError::new("stdin_read_failed"))?;
    if buf.len() > max_bytes {
        return Err(CliError::new("stdin_limit_exceeded"));
    }
    Ok(buf)
}

/// Read a bounded, single-link, non-symlink regular file owned by the operator.
pub fn read_academy_operator_input(path: &Path, limit: usize) -> Result<Vec<u8>, CliError> {
    if !path.is_absolute() {
        return Err(CliError::new("academy_staging_absolute_input"));
    }
    let mut file =
        open_nofollow_readonly(path).map_err(|_| CliError::new("academy_staging_input_file"))?;
    let before = file
        .metadata()
        .map_err(|_| CliError::new("academy_staging_input_file"))?;
    #[cfg(unix)]
    let single_link = {
        use std::os::unix::fs::MetadataExt;
        before.nlink() == 1
    };
    #[cfg(not(unix))]
    let single_link = true;
    if !before.is_file() || !single_link || before.len() < 1 || before.len() > limit as u64 {
        return Err(CliError::new("academy_staging_input_file"));
    }
    let mut buf = Vec::with_capacity(before.len() as usize);
    file.read_to_end(&mut buf)
        .map_err(|_| CliError::new("academy_staging_input_changed"))?;
    let after = file
        .metadata()
        .map_err(|_| CliError::new("academy_staging_input_changed"))?;
    #[cfg(unix)]
    let after_single = {
        use std::os::unix::fs::MetadataExt;
        after.nlink() == 1
    };
    #[cfg(not(unix))]
    let after_single = true;
    if buf.len() != before.len() as usize
        || !after_single
        || metadata_identity(&before) != metadata_identity(&after)
    {
        return Err(CliError::new("academy_staging_input_changed"));
    }
    Ok(buf)
}

/// Validate and read a bounded runtime handoff or trust anchor file.
pub fn read_runtime_handoff_file(path: &Path, private_file: bool) -> Result<Vec<u8>, CliError> {
    if !path.is_absolute() || !same_canonical_path(path) {
        return Err(CliError::new("academy_runtime_handoff_path"));
    }
    let mut file =
        open_nofollow_readonly(path).map_err(|_| CliError::new("academy_runtime_handoff_file"))?;
    let before = file
        .metadata()
        .map_err(|_| CliError::new("academy_runtime_handoff_file"))?;
    #[cfg(unix)]
    let perm_ok = {
        use std::os::unix::fs::MetadataExt;
        let uid = current_uid();
        if private_file {
            before.uid() == uid && (before.mode() & 0o077) == 0
        } else {
            (before.uid() == uid || before.uid() == 0) && (before.mode() & 0o022) == 0
        }
    };
    #[cfg(not(unix))]
    let perm_ok = {
        let _ = private_file;
        true
    };
    #[cfg(unix)]
    let single_link = {
        use std::os::unix::fs::MetadataExt;
        before.nlink() == 1
    };
    #[cfg(not(unix))]
    let single_link = true;
    if !before.is_file() || !single_link || before.len() < 1 || before.len() > 16_384 || !perm_ok {
        return Err(CliError::new("academy_runtime_handoff_file"));
    }
    let mut buf = Vec::with_capacity(before.len() as usize);
    file.read_to_end(&mut buf)
        .map_err(|_| CliError::new("academy_runtime_handoff_changed"))?;
    let after = file
        .metadata()
        .map_err(|_| CliError::new("academy_runtime_handoff_changed"))?;
    if buf.len() != before.len() as usize || metadata_identity(&before) != metadata_identity(&after)
    {
        return Err(CliError::new("academy_runtime_handoff_changed"));
    }
    Ok(buf)
}

/// Validate that `binary` is an absolute canonical regular executable with safe permissions.
pub fn require_academy_operator(binary: &Path) -> Result<(), CliError> {
    if !binary.is_absolute() || !same_canonical_path(binary) {
        return Err(CliError::new("academy_native_operator_required"));
    }
    let meta = fs::symlink_metadata(binary)
        .map_err(|_| CliError::new("academy_native_operator_required"))?;
    if !meta.is_file() {
        return Err(CliError::new("academy_native_operator_required"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let uid = current_uid();
        if (meta.mode() & 0o6022) != 0 || (meta.uid() != 0 && meta.uid() != uid) {
            return Err(CliError::new("academy_native_operator_required"));
        }
    }
    Ok(())
}

/// Locate the repository checkout root from `CARGO_MANIFEST_DIR` or `current_dir`.
pub fn repo_root() -> Result<PathBuf, CliError> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(parent) = manifest_dir.parent()
        && parent.join("backend/Cargo.toml").is_file()
    {
        return Ok(parent.to_path_buf());
    }
    let cwd = std::env::current_dir().map_err(|_| CliError::new("repo_root_unavailable"))?;
    if cwd.join("backend/Cargo.toml").is_file() {
        return Ok(cwd);
    }
    Err(CliError::new("repo_root_unavailable"))
}

/// Run a child process asynchronously with an explicit clean environment and timeout.
pub async fn run_clean_cmd(
    program: &Path,
    args: &[&str],
    cwd: Option<&Path>,
    env: &[(&str, &str)],
    stdin_bytes: Option<&[u8]>,
    timeout_ms: u64,
) -> Result<(i32, Vec<u8>, Vec<u8>), CliError> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .env_clear()
        .stdin(if stdin_bytes.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| CliError::new(format!("spawn_failed: {e}")))?;
    if let Some(bytes) = stdin_bytes
        && let Some(mut stdin) = child.stdin.take()
    {
        stdin
            .write_all(bytes)
            .await
            .map_err(|_| CliError::new("stdin_write_failed"))?;
        drop(stdin);
    }
    let output = tokio::time::timeout(Duration::from_millis(timeout_ms), child.wait_with_output())
        .await
        .map_err(|_| CliError::new("command_timeout"))?
        .map_err(|e| CliError::new(format!("wait_failed: {e}")))?;
    Ok((
        output.status.code().unwrap_or(-1),
        output.stdout,
        output.stderr,
    ))
}

/// Validate a canonical lowercase UUID string.
pub fn is_canonical_uuid(value: &str) -> bool {
    luminovia_backend::identifiers::canonical_uuid(value)
}

/// Validate a dedicated Academy edition identifier.
pub fn is_valid_edition(value: &str) -> bool {
    matches!(value, "customer-self-hosted" | "customer-managed")
}
