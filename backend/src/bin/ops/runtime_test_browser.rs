//! Browser acceptance stages for the isolated QA runner.
//!
//! Ported from `scripts/runtime-test.mjs`.

use super::local_ops::read_env_file;
use super::runtime_test_config::{frontend_tool_bin, program_name};
use super::runtime_test_snapshot::assert_local_qa_memory;
use super::runtime_test_stages::{DEFAULT_TIMEOUT, RunnerContext};
use std::time::Duration;

pub(super) async fn run_browser_stages(
    ctx: &RunnerContext,
    browser_projects: &[String],
) -> Result<(), String> {
    assert_local_qa_memory(2)?;
    let ci = std::env::var("CI").ok().as_deref() == Some("true");
    let install_deps = ci
        && std::env::var("PORTAL_BROWSER_SYSTEM_DEPS_READY")
            .ok()
            .as_deref()
            != Some("1");
    let frontend_dir = ctx.scratch.join("frontend");
    let playwright = frontend_tool_bin(&ctx.scratch, "playwright");

    let mut install_args = vec!["install".into()];
    if install_deps {
        install_args.push("--with-deps".into());
    }
    install_args.push("chromium".into());
    ctx.step_in(
        "Install test browsers",
        &frontend_dir,
        &playwright,
        &install_args,
        &[],
        DEFAULT_TIMEOUT,
    )
    .await?;

    let mut mocked_args = vec!["test".into()];
    let mut academy_args = vec![
        "test".into(),
        "-c".into(),
        "playwright.academy.config.ts".into(),
    ];
    for project in browser_projects {
        let names: &[&str] = match project.as_str() {
            "desktop-chromium" => &["light-1440", "dark-1440"],
            "mobile-chromium" => &["light-390", "dark-390"],
            _ => &[],
        };
        for name in names {
            mocked_args.push("--project".into());
            mocked_args.push((*name).to_owned());
            academy_args.push("--project".into());
            academy_args.push((*name).to_owned());
        }
    }
    ctx.step_in(
        "Mocked Nuxt portal browser acceptance",
        &frontend_dir,
        &playwright,
        &mocked_args,
        &[],
        DEFAULT_TIMEOUT,
    )
    .await?;
    ctx.step_in(
        "Mocked Nuxt Academy browser acceptance",
        &frontend_dir,
        &playwright,
        &academy_args,
        &[],
        DEFAULT_TIMEOUT,
    )
    .await?;

    let app_timeout = Duration::from_secs(65 * 60 * browser_projects.len() as u64);
    ctx.browser_stage(
        "application",
        "Live multi-role Nuxt browser acceptance",
        &["roles.spec.ts".into()],
        &[],
        app_timeout,
        browser_projects,
    )
    .await?;

    let public_env = read_env_file(&ctx.scratch.join(".env.local"));
    let mut build_env = Vec::new();
    if let Some(url) = public_env.get("VITE_SUPABASE_URL") {
        build_env.push(("VITE_SUPABASE_URL".into(), url.clone()));
    }
    if let Some(url) = public_env
        .get("NUXT_PUBLIC_SUPABASE_URL")
        .or_else(|| public_env.get("VITE_SUPABASE_URL"))
    {
        build_env.push(("NUXT_PUBLIC_SUPABASE_URL".into(), url.clone()));
    }
    if let Some(key) = public_env.get("VITE_SUPABASE_PUBLISHABLE_KEY") {
        build_env.push(("VITE_SUPABASE_PUBLISHABLE_KEY".into(), key.clone()));
    }
    if let Some(key) = public_env
        .get("NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY")
        .or_else(|| public_env.get("VITE_SUPABASE_PUBLISHABLE_KEY"))
    {
        build_env.push(("NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".into(), key.clone()));
    }
    build_env.push(("NUXT_IGNORE_LOCK".into(), "1".into()));
    build_env.push(("NUXT_BUILD_DIR".into(), ".nuxt-prod-build".into()));
    ctx.step(
        "Production build",
        &program_name("npm"),
        &["run".into(), "build".into()],
        &build_env,
        DEFAULT_TIMEOUT,
    )
    .await?;

    ctx.step(
        "Start built Nuxt preview",
        &ctx.ops_exe,
        &["--runtime-test-preview".into(), "start".into()],
        &[],
        DEFAULT_TIMEOUT,
    )
    .await?;

    let preview_env = vec![("E2E_BASE_URL".into(), "http://127.0.0.1:4273".into())];
    ctx.browser_stage(
        "pwa",
        "Built Nuxt static preview and cache boundaries",
        &["static-preview.spec.ts".into()],
        &preview_env,
        DEFAULT_TIMEOUT,
        browser_projects,
    )
    .await?;
    Ok(())
}
