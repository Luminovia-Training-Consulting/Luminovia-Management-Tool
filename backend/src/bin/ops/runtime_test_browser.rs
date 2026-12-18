//! Browser acceptance stages for the isolated QA runner.
//!
//! Ported from `scripts/runtime-test.mjs`.

use super::runtime_h5p_fixture::H5pBrowserRuntime;
use super::runtime_test_config::{program_name, resolve_h5p_binary};
use super::runtime_test_snapshot::assert_local_qa_memory;
use super::runtime_test_stages::{DEFAULT_TIMEOUT, RunnerContext};
use std::time::Duration;

pub(super) async fn run_browser_stages(
    ctx: &RunnerContext,
    h5p: &mut H5pBrowserRuntime,
    browser_projects: &[String],
) -> Result<(), String> {
    assert_local_qa_memory(2)?;
    let ci = std::env::var("CI").ok().as_deref() == Some("true");
    let include_webkit = browser_projects.iter().any(|p| p == "desktop-chromium")
        && (ci || std::env::var("PORTAL_BROWSER_WEBKIT").ok().as_deref() == Some("true"));
    let install_deps = ci
        && std::env::var("PORTAL_BROWSER_SYSTEM_DEPS_READY")
            .ok()
            .as_deref()
            != Some("1");
    let mut install_args = vec!["--no-install".into(), "playwright".into(), "install".into()];
    if install_deps {
        install_args.push("--with-deps".into());
    }
    install_args.push("chromium".into());
    if include_webkit {
        install_args.push("webkit".into());
    }
    ctx.step(
        "Install test browsers",
        &program_name("npx"),
        &install_args,
        &[],
        DEFAULT_TIMEOUT,
    )
    .await?;

    let player = "deploy/lms-content/h5p";
    ctx.step(
        "Install pinned H5P player dependencies",
        &program_name("npm"),
        &[
            "--prefix".into(),
            player.into(),
            "ci".into(),
            "--ignore-scripts".into(),
        ],
        &[],
        DEFAULT_TIMEOUT,
    )
    .await?;

    let h5p_bin = resolve_h5p_binary(&ctx.scratch)?;
    let h5p_root = ctx.scratch.join(player);
    ctx.step(
        "Build isolated H5P player and verified browser sample",
        &h5p_bin,
        &[
            "--build".into(),
            "--root".into(),
            h5p_root.to_string_lossy().into_owned(),
        ],
        &[(
            "LUMINOVIA_H5P_BUILD_TEST_SAMPLE".into(),
            h5p.sample.to_string_lossy().into_owned(),
        )],
        DEFAULT_TIMEOUT,
    )
    .await?;

    let base_url = ctx
        .env
        .get("E2E_BASE_URL")
        .cloned()
        .unwrap_or_else(|| "http://127.0.0.1:5273".into());
    h5p.start(&h5p_bin, &h5p_root.join("dist"), &base_url)
        .await?;

    let app_timeout = Duration::from_secs(65 * 60 * browser_projects.len() as u64);
    ctx.browser_stage(
        "application",
        "Desktop and mobile browsers",
        &["--grep-invert".into(), "built PWA".into()],
        &[
            ("E2E_H5P_CONTENT_HOST".into(), h5p.host.clone()),
            (
                "E2E_H5P_SAMPLE".into(),
                h5p.sample.to_string_lossy().into_owned(),
            ),
            (
                "E2E_H5P_CERTIFICATE_PIN".into(),
                h5p.certificate_pin.clone(),
            ),
        ],
        app_timeout,
        browser_projects,
    )
    .await?;

    ctx.step(
        "Production build",
        &program_name("npx"),
        &["--no-install".into(), "vite".into(), "build".into()],
        &[],
        DEFAULT_TIMEOUT,
    )
    .await?;

    ctx.step(
        "Start built PWA",
        &ctx.ops_exe,
        &["--runtime-test-preview".into(), "start".into()],
        &[],
        DEFAULT_TIMEOUT,
    )
    .await?;

    let pwa_env = vec![
        ("E2E_PWA".into(), "1".into()),
        ("E2E_BASE_URL".into(), "http://127.0.0.1:4273".into()),
    ];
    ctx.browser_stage(
        "pwa",
        "PWA, offline shell and absence of private caches",
        &["tests/e2e/pwa.spec.ts".into()],
        &pwa_env,
        DEFAULT_TIMEOUT,
        browser_projects,
    )
    .await?;

    if include_webkit {
        ctx.browser_stage(
            "pwa-webkit",
            "WebKit PWA, offline navigation and private cache boundaries",
            &["tests/e2e/pwa.spec.ts".into()],
            &pwa_env,
            DEFAULT_TIMEOUT,
            &["desktop-webkit".into()],
        )
        .await?;
    }
    Ok(())
}
