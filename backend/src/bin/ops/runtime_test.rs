//! Canonical isolated acceptance runner across system and browser phases.
//!
//! Ported from `scripts/runtime-test.mjs`.

use super::local_ops::{clean_environment, private_directory, private_write, read_env_file};
use super::runtime_h5p_fixture::prepare_h5p_browser_runtime;
use super::runtime_test_browser::run_browser_stages;
use super::runtime_test_config::{
    hash_source_tree, program_name, rewrite_test_supabase_config, tool_bin,
};
use super::runtime_test_evidence::browser_project_selection;
use super::runtime_test_exec::{copy_dir_filtered, link_node_modules, run_command};
use super::runtime_test_lock::{
    DEFAULT_TEST_PORTS, acquire_test_lock, assert_test_ports_available, shared_test_lock_directory,
};
use super::runtime_test_phase::{RuntimePhase, runtime_test_phase_plan};
use super::runtime_test_preview::stop_test_preview;
use super::runtime_test_snapshot::{
    assert_local_qa_memory, local_qa_temp_root, runtime_snapshot_source,
};
use super::runtime_test_stages::{
    DEFAULT_TIMEOUT, EvidenceStore, RunnerContext, run_system_prechecks, run_system_stack_stages,
};
use luminovia_backend::{hex::random_hex, sysutil::now_utc_iso};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, watch};

fn spawn_signal_watcher(cancel_tx: watch::Sender<bool>) {
    tokio::spawn(async move {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            let mut sigint = signal(SignalKind::interrupt()).ok();
            let mut sigterm = signal(SignalKind::terminate()).ok();
            tokio::select! {
                _ = async {
                    if let Some(ref mut s) = sigint { let _ = s.recv().await; }
                    else { std::future::pending::<()>().await; }
                } => {}
                _ = async {
                    if let Some(ref mut s) = sigterm { let _ = s.recv().await; }
                    else { std::future::pending::<()>().await; }
                } => {}
            }
        }
        #[cfg(not(unix))]
        {
            let _ = tokio::signal::ctrl_c().await;
        }
        println!("Cancelling test; cleaning up isolated services …");
        let _ = cancel_tx.send(true);
    });
}

/// CLI entrypoint for `--runtime-test`.
pub async fn run_runtime_test(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --runtime-test [--phase all|system|browser] [--external-gates quality,coverage]"
        );
        return ExitCode::SUCCESS;
    }
    match run_runtime_test_impl(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn run_runtime_test_impl(args: &[String]) -> Result<(), String> {
    let phase = runtime_test_phase_plan(args).map_err(|e| e.to_string())?;
    let random_service_ports = std::env::var("PORTAL_TEST_RANDOM_SERVICE_PORTS")
        .ok()
        .as_deref()
        == Some("1");
    let browser_projects = browser_project_selection(
        std::env::var("PORTAL_BROWSER_PROJECT").ok().as_deref(),
        phase.phase,
    )?;
    assert_local_qa_memory(3)?;

    let root = std::env::current_dir().map_err(|e| format!("cwd error: {e}"))?;
    let run_id = random_hex(4).map_err(|e| format!("random run id error: {e}"))?;
    let project = format!("luminovia-portal-test-{run_id}");
    let runtime_dir = root.join(".local");
    let artifacts = runtime_dir.join("tests").join(&run_id);

    let lock_guard =
        acquire_test_lock(&shared_test_lock_directory(), &root).map_err(|e| e.to_string())?;
    let probe_ports: &[u16] = if random_service_ports {
        &[5273, 4273]
    } else {
        &DEFAULT_TEST_PORTS
    };
    assert_test_ports_available(probe_ports).map_err(|e| e.to_string())?;
    private_directory(&runtime_dir)?;
    let qa_temp = local_qa_temp_root()?;
    let run_dir = tempfile::Builder::new()
        .prefix("luminovia-portal-test-")
        .tempdir_in(&qa_temp)
        .map_err(|e| format!("failed to create QA temp dir: {e}"))?;
    let tmp_dir = run_dir.path().join("tmp");
    private_directory(&tmp_dir)?;
    private_directory(&artifacts)?;

    let scratch = run_dir.path().join("source");
    let mut env: BTreeMap<String, String> = clean_environment().into_iter().collect();
    env.insert("PORTAL_TEST_MODE".into(), "1".into());
    env.insert(
        "NODE_COMPILE_CACHE".into(),
        run_dir
            .path()
            .join("node-compile-cache")
            .to_string_lossy()
            .into_owned(),
    );
    if random_service_ports {
        env.insert("PORTAL_TEST_RANDOM_SERVICE_PORTS".into(), "1".into());
    }
    env.insert("TMPDIR".into(), tmp_dir.to_string_lossy().into_owned());
    env.insert(
        "PORTAL_DB_CONTAINER".into(),
        format!("supabase_db_{project}"),
    );
    env.insert("E2E_BASE_URL".into(), "http://127.0.0.1:5273".into());
    env.insert("E2E_MAILPIT_URL".into(), "http://127.0.0.1:55324".into());
    env.insert("PORTAL_APP_ORIGIN".into(), "http://127.0.0.1:5273".into());

    let profile = if env.get("SUPABASE_USE_SLIM_IMAGES").map(String::as_str) == Some("1") {
        "slim"
    } else {
        "standard"
    };
    let evidence = Arc::new(Mutex::new(EvidenceStore {
        path: artifacts.join("acceptance.json"),
        data: json!({
            "version": 1,
            "supabaseImageProfile": profile,
            "phase": phase.phase.as_str(),
            "externalGates": phase.external_gates,
            "stagePlan": phase.stages,
            "project": project,
            "startedAt": now_utc_iso(),
            "status": "running",
            "stages": [],
            "browsers": {},
        }),
    }));
    evidence.lock().await.save()?;

    let (cancel_tx, cancel_rx) = watch::channel(false);
    spawn_signal_watcher(cancel_tx);

    let docker_host = super::local_ops::assert_local_docker(false)?;
    env.insert("DOCKER_HOST".into(), docker_host);
    env.remove("DOCKER_CONTEXT");
    println!(
        "Isolated test environment {project}. Phase: {}. Supabase CLI image profile: {profile}. Development data remains unchanged.",
        phase.phase.as_str()
    );

    copy_dir_filtered(&root, &scratch, &|p| runtime_snapshot_source(p, &root))?;
    let source_sha = hash_source_tree(&scratch)?;
    {
        let mut store = evidence.lock().await;
        store.data["sourceSha256"] = json!(source_sha);
        store.save()?;
    }
    link_node_modules(&root.join("node_modules"), &scratch.join("node_modules"))?;

    let config_path = scratch.join("supabase/config.toml");
    let raw_cfg = fs::read_to_string(&config_path)
        .map_err(|e| format!("failed to read {}: {e}", config_path.display()))?;
    let rewritten = rewrite_test_supabase_config(&raw_cfg, &project, random_service_ports)?;
    fs::write(&config_path, rewritten)
        .map_err(|e| format!("failed to write {}: {e}", config_path.display()))?;

    let ops_exe = std::env::current_exe().map_err(|e| format!("current_exe error: {e}"))?;
    let mut ctx = RunnerContext {
        scratch: scratch.clone(),
        env,
        cancel_rx: cancel_rx.clone(),
        evidence: evidence.clone(),
        ops_exe,
    };

    let mut h5p = if phase.browser {
        let rt = prepare_h5p_browser_runtime(&run_dir.path().join("h5p")).await?;
        private_write(
            &scratch.join(".env.development.local"),
            &format!("VITE_H5P_CONTENT_HOST={}\n", rt.host),
        )?;
        Some(rt)
    } else {
        None
    };

    let mut failure: Option<String> = None;
    let body_res: Result<(), String> = async {
        if phase.system {
            run_system_prechecks(&ctx, &phase).await?;
        }
        ctx.run_portal_action("start").await?;
        let local_env = read_env_file(&scratch.join(".env.test.local"));
        for (k, v) in local_env {
            ctx.env.insert(k, v);
        }
        ctx.env
            .insert("E2E_BASE_URL".into(), "http://127.0.0.1:5273".into());
        ctx.env
            .entry("E2E_MAILPIT_URL".into())
            .or_insert_with(|| "http://127.0.0.1:55324".into());
        ctx.env
            .insert("PORTAL_APP_ORIGIN".into(), "http://127.0.0.1:5273".into());
        ctx.env.insert(
            "PORTAL_DB_CONTAINER".into(),
            format!("supabase_db_{project}"),
        );

        if scratch
            .join("scripts/runtime-persistence-check.mjs")
            .exists()
        {
            ctx.step(
                "Real stop/start persistence including password Auth, profiles and Storage",
                &program_name("node"),
                &["scripts/runtime-persistence-check.mjs".into()],
                &[],
                DEFAULT_TIMEOUT,
            )
            .await?;
        } else {
            ctx.step(
                "Real stop/start persistence including password Auth, profiles and Storage",
                &ctx.ops_exe,
                &["--persistence-check".into()],
                &[],
                DEFAULT_TIMEOUT,
            )
            .await?;
        }
        ctx.step(
            "Fictional commercial test configuration",
            &ctx.ops_exe,
            &["--local-seed".into()],
            &[
                ("PORTAL_TEST_MODE".into(), "1".into()),
                (
                    "PORTAL_DB_CONTAINER".into(),
                    format!("supabase_db_{project}"),
                ),
            ],
            DEFAULT_TIMEOUT,
        )
        .await?;
        if phase.system {
            run_system_stack_stages(&mut ctx, &run_id).await?;
        }
        if phase.browser
            && let Some(ref mut rt) = h5p
        {
            run_browser_stages(&ctx, rt, &browser_projects).await?;
        }
        Ok(())
    }
    .await;

    if let Err(err) = body_res {
        failure = Some(err);
    }

    if let Some(ref mut rt) = h5p {
        rt.close().await;
    }
    if ctx.env.contains_key("PORTAL_TEST_DB_TEMPLATE")
        && scratch
            .join("scripts/testing/prepare-database-template.mjs")
            .exists()
        && let Err(e) = run_command(
            &program_name("node"),
            &[
                "scripts/testing/prepare-database-template.mjs".into(),
                "--drop".into(),
            ],
            &scratch,
            &ctx.env,
            Duration::from_secs(30),
            true,
            None,
        )
        .await
    {
        failure.get_or_insert(e);
    }
    if phase.browser {
        let _ = stop_test_preview(&scratch);
    }
    if let Err(e) = ctx.run_portal_action("stop").await {
        failure.get_or_insert(e);
    }
    if let Err(e) = run_command(
        &tool_bin(&root, "supabase"),
        &[
            "stop".into(),
            "--project-id".into(),
            project.clone(),
            "--no-backup".into(),
        ],
        &scratch,
        &ctx.env,
        Duration::from_secs(180),
        true,
        None,
    )
    .await
    {
        failure.get_or_insert(e);
    }

    for name in [
        phase.browser.then_some("playwright-report"),
        phase.browser.then_some("test-results"),
        phase.system.then_some("coverage"),
    ]
    .into_iter()
    .flatten()
    {
        let src = scratch.join(name);
        if src.exists()
            && let Err(e) = copy_dir_filtered(&src, &artifacts.join(name), &|_| true)
        {
            failure.get_or_insert(e);
        }
    }
    if phase.browser {
        for (src_rel, dst_name) in [
            (".local/browser", "browser"),
            (".local/screenshots", "screenshots"),
        ] {
            let src = scratch.join(src_rel);
            if src.exists()
                && let Err(e) = copy_dir_filtered(&src, &artifacts.join(dst_name), &|_| true)
            {
                failure.get_or_insert(e);
            }
        }
    }
    let rlog = scratch.join(".local/runtime.log");
    if rlog.exists()
        && let Err(e) = fs::copy(&rlog, artifacts.join("runtime.log"))
    {
        failure.get_or_insert(e.to_string());
    }
    drop(run_dir);
    drop(lock_guard);

    if *cancel_rx.borrow() {
        failure.get_or_insert_with(|| {
            format!(
                "Isolated {} acceptance was cancelled.",
                phase.phase.as_str()
            )
        });
    }

    if let Some(err) = failure {
        let mut store = evidence.lock().await;
        store.data["status"] = json!("failed");
        store.data["completedAt"] = json!(now_utc_iso());
        let _ = store.save();
        if std::env::var("GITHUB_ACTIONS").ok().as_deref() == Some("true") {
            let failed_labels: Vec<String> = store.data["stages"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter(|s| s["status"] == "failed")
                        .filter_map(|s| s["label"].as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let detail = if failed_labels.is_empty() {
                "setup, reporting, or cleanup".to_owned()
            } else {
                failed_labels.join(", ")
            };
            let msg = format!(
                "Isolated {} acceptance failed: {detail}",
                phase.phase.as_str()
            )
            .replace('%', "%25")
            .replace('\r', "%0D")
            .replace('\n', "%0A");
            println!("::error::{msg}");
        }
        let _ = private_write(
            &artifacts.join("RESULT.txt"),
            &format!("FAIL\nPhase: {}\n{err}\n", phase.phase.as_str()),
        );
        eprintln!("Isolated test failed. Report: .local/tests/{run_id}/RESULT.txt");
        return Err(err);
    }

    let mut store = evidence.lock().await;
    store.data["status"] = json!("passed");
    store.data["completedAt"] = json!(now_utc_iso());
    store.save()?;
    let delegated = if phase.external_gates.is_empty() {
        String::new()
    } else {
        format!(
            "Delegated required gates: {}\n",
            phase.external_gates.join(", ")
        )
    };
    let scope_note = match phase.phase {
        RuntimePhase::System => "Browser/build/PWA acceptance was not run in this phase.\n",
        RuntimePhase::Browser => {
            "System SQL/API/operational acceptance was not run in this phase.\n"
        }
        RuntimePhase::All if !phase.external_gates.is_empty() => {
            "Selected phase acceptance passed; delegated CI gates are listed above.\n"
        }
        RuntimePhase::All => "Complete local acceptance.\n",
    };
    private_write(
        &artifacts.join("RESULT.txt"),
        &format!(
            "PASS\nPhase: {}\nStages: {}\n{delegated}{scope_note}Project: {project}\nCompleted: {}\nDevelopment database and object volumes were not targeted.\n",
            phase.phase.as_str(),
            phase.stages.join(", "),
            now_utc_iso()
        ),
    )?;
    println!(
        "\nIsolated {} acceptance and cleanup passed. Report: .local/tests/{run_id}/RESULT.txt",
        phase.phase.as_str()
    );
    Ok(())
}
