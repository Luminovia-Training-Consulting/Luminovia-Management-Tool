//! Startup sequence executed by the native runtime supervisor.
//!
//! Separated from `supervisor.rs` to keep each module focused and concise.

use super::super::local_ops;
use super::helpers::{
    clean_environment, local_edge_origins, nuxt_bin, supabase_bin, wait_for_http,
};
use super::migration::{migration_digest, with_migration_workspace_api_port};
use super::network::{
    assert_local_portal_port_available, assert_no_running_project, ensure_loopback_network,
    stack_needs_network_migration, verify_loopback_bindings,
};
use super::supervisor::SupervisorContext;
use super::supervisor_dao::legacy_schedules_script;
use super::{RuntimeError, RuntimeErrorKind};
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::Path;
use std::sync::{Arc, atomic::Ordering};
use std::time::Duration;
use tokio::net::TcpListener;

async fn assert_api_port_available(port: u16) -> Result<(), RuntimeError> {
    let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    match TcpListener::bind(addr).await {
        Ok(listener) => {
            drop(listener);
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => Err(RuntimeError::bind_failed(
            format!("Local API gateway port {port} is already in use."),
        )),
        Err(err) => Err(RuntimeError::bind_failed(format!(
            "Cannot bind local API gateway port {port} ({err})."
        ))),
    }
}

async fn allocate_kong_port(avoid: &[u16]) -> Result<u16, RuntimeError> {
    for _ in 0..16 {
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|e| {
                RuntimeError::bind_failed(format!("Cannot reserve upstream Kong port ({e})."))
            })?;
        let port = listener
            .local_addr()
            .map_err(|e| {
                RuntimeError::bind_failed(format!("Cannot read upstream Kong port ({e})."))
            })?
            .port();
        drop(listener);
        if port != 0 && !avoid.contains(&port) {
            return Ok(port);
        }
    }
    Err(RuntimeError::bind_failed(
        "Could not allocate an unused upstream Kong port.",
    ))
}

/// Runs the ordered startup of Supabase DB/Auth/Storage, migrations, legacy schedules,
/// environment files, the local Rust `/functions/v1/*` gateway, initial accounts, and Nuxt.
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
    assert_api_port_available(ctx.config.api).await?;
    assert_no_running_project(&ctx.checkout, None, &ctx.config.id).await?;
    ctx.stage(
        "Starting PostgreSQL, Auth, Storage, Realtime and local Mailpit …",
        &cancel,
    )?;

    let site_port = local_ops::local_url(&ctx.config.site, "Portal URL")
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Config, e))?
        .port_or_known_default()
        .unwrap_or(5173);
    let kong_port = allocate_kong_port(&[
        ctx.config.api,
        ctx.config.database,
        ctx.config.mail,
        site_port,
    ])
    .await?;
    local_ops::private_directory(&ctx.runtime_dir)
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Io, e))?;
    local_ops::private_write(
        &ctx.runtime_dir.join("gateway-upstream.port"),
        &format!("{kong_port}\n"),
    )
    .map_err(|e| RuntimeError::new(RuntimeErrorKind::Io, e))?;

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
    with_migration_workspace_api_port(&ctx.checkout, &ctx.runtime_dir, Some(kong_port), |cwd| {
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

    ctx.stage("Starting local Rust API gateway …", &cancel)?;
    let listen_addr = format!("127.0.0.1:{}", ctx.config.api);
    let upstream_url = format!("http://127.0.0.1:{kong_port}");
    let allowed_origins = local_edge_origins(&ctx.config.id, &ctx.config.site).join(",");
    let mut gw_env: BTreeMap<String, String> = clean_environment(&[]).into_iter().collect();
    for key in [
        "DATABASE_URL",
        "SUPABASE_SERVICE_ROLE_KEY",
        "SUPABASE_ANON_KEY",
        "E2E_MAILPIT_URL",
        "PORTAL_APP_ORIGIN",
    ] {
        if let Some(val) = local_env.get(key) {
            gw_env.insert(key.to_owned(), val.clone());
        }
    }
    let is_local_reset_project = ctx.config.id == "luminovia-portal"
        || ctx
            .config
            .id
            .strip_prefix("luminovia-portal-test-")
            .is_some_and(|hex| luminovia_backend::hex::is_lower_hex(hex, 8));
    if is_local_reset_project {
        gw_env.insert(
            "PORTAL_LOCAL_RESET_SUPERVISOR".to_owned(),
            ctx.session.clone(),
        );
    }
    gw_env.insert("PORTAL_ALLOWED_ORIGINS".to_owned(), allowed_origins);
    ctx.spawn_background(
        "gateway",
        &ctx.exe,
        &[
            "--local-gateway",
            "--listen",
            &listen_addr,
            "--upstream",
            &upstream_url,
        ],
        gw_env.into_iter().collect(),
    )?;
    wait_for_http(
        &format!("http://{listen_addr}/health/live"),
        Duration::from_secs(30),
        200,
        Some(&cancel),
    )
    .await?;
    let mut ready_opts = ctx.cmd_opts(&ctx.checkout, Duration::from_secs(60));
    ready_opts.cancel = Some(cancel.clone());
    ctx.run_cmd(&ctx.exe, &["--local-functions-ready"], ready_opts)
        .await?;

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

    verify_loopback_bindings(&ctx.checkout, None, &ctx.config.id, false).await?;

    ctx.stage("Starting Nuxt frontend …", &cancel)?;
    let public_env = local_ops::read_env_file(&ctx.checkout.join(".env.local"));
    let mut nuxt_env: BTreeMap<String, String> = clean_environment(&[]).into_iter().collect();
    for (k, v) in public_env {
        nuxt_env.insert(k, v);
    }
    if !nuxt_env.contains_key("NUXT_PUBLIC_SUPABASE_URL")
        && let Some(url) = nuxt_env.get("VITE_SUPABASE_URL").cloned()
    {
        nuxt_env.insert("NUXT_PUBLIC_SUPABASE_URL".to_owned(), url);
    }
    if !nuxt_env.contains_key("NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY")
        && let Some(key) = nuxt_env.get("VITE_SUPABASE_PUBLISHABLE_KEY").cloned()
    {
        nuxt_env.insert("NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".to_owned(), key);
    }
    nuxt_env
        .entry("NUXT_PUBLIC_BUILD_ID".to_owned())
        .or_insert_with(|| "local".to_owned());
    if is_local_reset_project {
        nuxt_env.insert(
            "PORTAL_LOCAL_RESET_SUPERVISOR".to_owned(),
            ctx.session.clone(),
        );
    }

    let site_url = local_ops::local_url(&ctx.config.site, "Portal URL")
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::Config, e))?;
    let port_str = site_url.port_or_known_default().unwrap_or(5173).to_string();
    let nuxt = nuxt_bin(&ctx.checkout);
    ctx.spawn_background_in(
        "nuxt",
        &ctx.checkout.join("frontend"),
        &nuxt,
        &["dev", "--host", "127.0.0.1", "--port", &port_str],
        nuxt_env.into_iter().collect(),
    )?;

    wait_for_http(
        &format!("{}/login", ctx.config.site.trim_end_matches('/')),
        Duration::from_secs(90),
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
