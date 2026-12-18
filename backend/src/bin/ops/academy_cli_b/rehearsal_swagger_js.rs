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
