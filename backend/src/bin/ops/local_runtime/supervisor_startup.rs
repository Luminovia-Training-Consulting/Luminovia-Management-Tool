//! Startup sequence executed by the native runtime supervisor.
//!
//! Separated from `supervisor.rs` to keep each module focused and concise.

use super::super::local_ops::{self, ProjectConfig};
use super::helpers::{
    clean_environment, local_edge_origins, supabase_bin, vite_bin, wait_for_http,
};
use super::migration::{migration_digest, with_migration_workspace};
use super::network::{
    assert_local_portal_port_available, assert_no_running_project, ensure_loopback_network,
    stack_needs_network_migration, verify_loopback_bindings,
};
use super::supervisor::SupervisorContext;
use super::supervisor_dao::legacy_schedules_script;
use super::{RuntimeError, RuntimeErrorKind};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, atomic::Ordering};
use std::time::Duration;

fn write_functions_env(runtime_dir: &Path, config: &ProjectConfig) -> Result<(), RuntimeError> {
    let mut merged: BTreeMap<String, String> =
        local_ops::read_env_file(&runtime_dir.join("services.env"));
    let local_lti = local_ops::read_env_file(&runtime_dir.join("lti.env"));
    if let (Some(issuer), Some(jwk)) = (
        local_lti
            .get("LTI_PLATFORM_ISSUER")
            .filter(|s| !s.is_empty()),
        local_lti
            .get("LTI_PLATFORM_RSA_PRIVATE_JWK")
            .filter(|s| !s.is_empty()),
    ) {
        merged.insert("LTI_PLATFORM_ISSUER".to_owned(), issuer.clone());
        merged.insert("LTI_PLATFORM_RSA_PRIVATE_JWK".to_owned(), jwk.clone());
        if let Some(svc_url) = local_lti
            .get("LTI_PLATFORM_SERVICE_URL")
            .filter(|s| !s.is_empty())
        {
            merged.insert("LTI_PLATFORM_SERVICE_URL".to_owned(), svc_url.clone());
        }
    }
    merged.insert("PORTAL_INVITES_ENABLED".to_owned(), "true".to_owned());
    merged.insert(
        "PORTAL_ALLOWED_ORIGINS".to_owned(),
        local_edge_origins(&config.id, &config.site).join(","),
    );
    merged.insert("PORTAL_APP_ORIGIN".to_owned(), config.site.clone());
    let content = merged
        .into_iter()
        .map(|(k, v)| format!("{k}={v}\n"))
        .collect::<String>();
    local_ops::private_write(&runtime_dir.join("functions.env"), &content)
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Io, e))
}

/// Runs the ordered startup of Supabase DB/Auth/Storage, migrations, legacy schedules,
/// environment files, initial accounts, Edge Functions, and Vite dev server.
pub(super) async fn run_startup(ctx: Arc<SupervisorContext>) -> Result<(), RuntimeError> {
    let cancel = ctx.cancel_ctrl.signal();
    if std::env::var("PORTAL_RUST_STORAGE_ONLY")
        .as_deref()
        .unwrap_or("0")
        != "0"
    {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Config,
            "This local Supabase launcher requires legacy mode. Use the native host with Rust workers for storage-only mode.",
        ));
    }
    ctx.write_phase_state("Starting local Supabase services …", Some("starting"));
    assert_local_portal_port_available(&ctx.config.site).await?;
    assert_no_running_project(&ctx.checkout, None, &ctx.config.id).await?;
    ctx.stage(
        "Starting PostgreSQL, Auth, Storage, Realtime and local Mailpit …",
        &cancel,
    )?;

    let digest = migration_digest(&ctx.checkout)?;
    if let Ok(mut g) = ctx.track.migrations.lock() {
        *g = Some(digest.clone());
    }

    let net = ensure_loopback_network(&ctx.checkout, None, &ctx.config.id).await?;
    if let Ok(mut g) = ctx.track.network.lock() {
        *g = Some(net.clone());
    }

    if stack_needs_network_migration(&ctx.checkout, None, &ctx.config.id).await? {
        ctx.stage(
            "Switching existing local services to loopback binding while preserving data …",
            &cancel,
        )?;
        let supa = supabase_bin(&ctx.checkout);
        let mut opts = ctx.cmd_opts(&ctx.checkout, Duration::from_secs(120));
        opts.cancel = Some(cancel.clone());
        ctx.run_cmd(&supa, &["stop", "--project-id", &ctx.config.id], opts)
            .await?;
        let new_net = ensure_loopback_network(&ctx.checkout, None, &ctx.config.id).await?;
        if let Ok(mut g) = ctx.track.network.lock() {
            *g = Some(new_net);
        }
    }

    ctx.track.stack_touched.store(true, Ordering::SeqCst);
    let active_net = ctx
        .track
        .network
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or(net);

    let supa = supabase_bin(&ctx.checkout);
    with_migration_workspace(&ctx.checkout, &ctx.runtime_dir, |cwd| {
        let ctx = Arc::clone(&ctx);
        let cancel = cancel.clone();
        let digest = digest.clone();
        let active_net = active_net.clone();
        let supa = supa.clone();
        let cwd = cwd.to_path_buf();
        async move {
            if migration_digest(&cwd)? != digest {
                return Err(RuntimeError::new(
                    RuntimeErrorKind::Verification,
                    "Migration sources changed during startup.",
                ));
            }
            let mut start_opts = ctx.cmd_opts(&cwd, Duration::from_secs(300));
            start_opts.cancel = Some(cancel.clone());
            ctx.run_cmd(
                &supa,
                &[
                    "start",
                    "--network-id",
                    &active_net,
                    "--exclude",
                    "studio,postgres-meta,edge-runtime,logflare,vector,imgproxy,supavisor",
                ],
                start_opts,
            )
            .await?;
            verify_loopback_bindings(&ctx.checkout, None, &ctx.config.id, false).await?;
            ctx.stage(
                "Applying new local migrations without resetting data …",
                &cancel,
            )?;
            let mut push_opts = ctx.cmd_opts(&cwd, Duration::from_secs(300));
            push_opts.cancel = Some(cancel.clone());
            ctx.run_cmd(&supa, &["db", "push", "--yes"], push_opts)
                .await?;
            Ok(())
        }
    })
    .await?;

    let db_container = format!("supabase_db_{}", ctx.config.id);
    let mut psql_opts = ctx.cmd_opts(&ctx.checkout, Duration::from_secs(10));
    psql_opts.input = Some(legacy_schedules_script().into_bytes());
    psql_opts.cancel = Some(cancel.clone());
    ctx.run_cmd(
        Path::new("docker"),
        &[
            "exec",
            "-i",
            &db_container,
            "psql",
            "-X",
            "-qAt",
            "-U",
            "supabase_admin",
            "-d",
            "postgres",
            "-v",
            "ON_ERROR_STOP=1",
            "-f",
            "-",
        ],
        psql_opts,
    )
    .await?;

    let mut env_opts = ctx.cmd_opts(&ctx.checkout, Duration::from_secs(300));
    env_opts.cancel = Some(cancel.clone());
    ctx.run_cmd(&ctx.exe, &["--local-env"], env_opts).await?;

    let local_env = local_ops::read_env_file(&ctx.checkout.join(".env.test.local"));
    let api_url = local_env
        .get("SUPABASE_URL")
        .map(String::as_str)
        .unwrap_or("");
    let service_key = local_env
        .get("SUPABASE_SERVICE_ROLE_KEY")
        .map(String::as_str)
        .unwrap_or("");
    let marker_path = ctx.runtime_dir.join("bootstrap.json");

    local_ops::ensure_local_accounts_with_log(
        api_url,
        service_key,
        &ctx.config.id,
        &marker_path,
        |msg| {
            let _ = ctx.stage(msg, &cancel);
        },
        || async {
            let mut seed_opts = ctx.cmd_opts(&ctx.checkout, Duration::from_secs(300));
            seed_opts.cancel = Some(cancel.clone());
            ctx.run_cmd(&ctx.exe, &["--local-seed"], seed_opts)
                .await
                .map(|_| ())
                .map_err(|e| e.message)
        },
    )
    .await
    .map_err(|e| RuntimeError::new(RuntimeErrorKind::Process, e))?;

    if ctx
        .config
        .id
        .strip_prefix("luminovia-portal-github-")
        .is_some_and(|hex| luminovia_backend::hex::is_lower_hex(hex, 12))
    {
        let mut admin_opts = ctx.cmd_opts(&ctx.checkout, Duration::from_secs(300));
        admin_opts.cancel = Some(cancel.clone());
        ctx.run_cmd(&ctx.exe, &["--local-preview-admin"], admin_opts)
            .await?;
    }

    if cancel.is_cancelled() {
        return Err(RuntimeError::cancelled("Startup cancelled."));
    }

    write_functions_env(&ctx.runtime_dir, &ctx.config)?;
    ctx.stage("Starting local Edge Functions …", &cancel)?;
    let fn_env_path = ctx.runtime_dir.join("functions.env");
    let fn_env_str = fn_env_path.to_string_lossy().into_owned();
    ctx.spawn_background(
        "supabase functions serve",
        &supa,
        &[
            "functions",
            "serve",
            "--network-id",
            &active_net,
            "--env-file",
            &fn_env_str,
        ],
        clean_environment(&[]),
    )?;

    let mut ready_opts = ctx.cmd_opts(&ctx.checkout, Duration::from_secs(300));
    ready_opts.env = clean_environment(&[("PORTAL_APP_ORIGIN", &ctx.config.site)]);
    ready_opts.cancel = Some(cancel.clone());
    ctx.run_cmd(&ctx.exe, &["--local-functions-ready"], ready_opts)
        .await?;

    verify_loopback_bindings(&ctx.checkout, None, &ctx.config.id, true).await?;

    ctx.stage("Starting React/Vite …", &cancel)?;
    let public_env = local_ops::read_env_file(&ctx.checkout.join(".env.local"));
    let mut vite_env: BTreeMap<String, String> = clean_environment(&[]).into_iter().collect();
    for (k, v) in public_env {
        vite_env.insert(k, v);
    }
    let is_local_reset_project = ctx.config.id == "luminovia-portal"
        || ctx
            .config
            .id
            .strip_prefix("luminovia-portal-test-")
            .is_some_and(|hex| luminovia_backend::hex::is_lower_hex(hex, 8));
    if is_local_reset_project {
        vite_env.insert(
            "PORTAL_LOCAL_RESET_SUPERVISOR".to_owned(),
            ctx.session.clone(),
        );
    }

    let site_url = local_ops::local_url(&ctx.config.site, "Portal URL")
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Config, e))?;
    let port_str = site_url.port_or_known_default().unwrap_or(5173).to_string();
    let vite = vite_bin(&ctx.checkout);
    ctx.spawn_background(
        "vite",
        &vite,
        &["--host", "127.0.0.1", "--port", &port_str, "--strictPort"],
        vite_env.into_iter().collect(),
    )?;

    wait_for_http(
        &format!("{}/login", ctx.config.site.trim_end_matches('/')),
        Duration::from_secs(45),
        200,
        Some(&cancel),
    )
    .await?;
    if cancel.is_cancelled() {
        return Err(RuntimeError::cancelled("Startup cancelled."));
    }

    ctx.write_phase_state(
        "Ready. Changes are stored persistently in local Docker volumes.",
        Some("ready"),
    );
    Ok(())
}
