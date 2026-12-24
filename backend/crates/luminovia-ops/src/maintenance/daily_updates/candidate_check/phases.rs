//! Baseline, upgrade, and post-upgrade execution phases for candidate check.

use super::{
    CandidatePorts, CandidateScope, OWNERSHIP_LABEL, catalogue, compose, config, diagnostics,
    link_candidate_www, migrations,
    process::{ChildCommand, run_child, run_compose, run_sql},
    service_images_map, suites,
};
use crate::maintenance::daily_updates::runner::{
    ProofEnvironment, maintenance_inventory, maintenance_queries,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use jiff::Timestamp;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

pub(super) struct CandidateRunContext<'a> {
    pub(super) baseline_root: &'a Path,
    pub(super) candidate_root: &'a Path,
    pub(super) baseline_commit: &'a Option<String>,
    pub(super) proof_output: Option<&'a PathBuf>,
    pub(super) proof_env: &'a ProofEnvironment,
    pub(super) scope: &'a CandidateScope,
    pub(super) scratch: &'a Path,
    pub(super) compose_file: &'a Path,
    pub(super) environment: &'a BTreeMap<String, String>,
    pub(super) secrets: &'a mut Vec<String>,
    pub(super) network_created: &'a mut bool,
    pub(super) has_configuration: &'a mut bool,
    pub(super) web_image_for_cleanup: &'a mut String,
}

async fn run_probe_phase(
    maint_str: &str,
    phase: &str,
    scratch: &Path,
    child_env: &BTreeMap<String, String>,
    secrets: &[String],
) -> Result<Value, String> {
    let out = run_child(ChildCommand {
        file: maint_str,
        args: &[
            "--daily-updates".to_owned(),
            "probe".to_owned(),
            phase.to_owned(),
        ],
        cwd: scratch,
        env_map: child_env,
        input: None,
        timeout_ms: 120_000,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await?;
    diagnostics::financial_probe_receipt(&out, phase)
}

fn build_fixture_env(
    ports: CandidatePorts,
    origin: &str,
    server_env: &BTreeMap<String, String>,
    secrets: &mut Vec<String>,
) -> Result<BTreeMap<String, String>, String> {
    let mut pw_bytes = [0u8; 24];
    getrandom::fill(&mut pw_bytes).map_err(|e| e.to_string())?;
    let fixture_password = format!("Candidate!{}Aa9", URL_SAFE_NO_PAD.encode(pw_bytes));
    secrets.push(fixture_password.clone());
    Ok(BTreeMap::from([
        (
            "SUPABASE_URL".to_owned(),
            format!("https://127.0.0.1:{}", ports.api),
        ),
        (
            "SUPABASE_SERVICE_ROLE_KEY".to_owned(),
            server_env["SERVICE_ROLE_KEY"].clone(),
        ),
        (
            "SUPABASE_ANON_KEY".to_owned(),
            server_env["ANON_KEY"].clone(),
        ),
        ("E2E_PASSWORD".to_owned(), fixture_password),
        ("PORTAL_APP_ORIGIN".to_owned(), origin.to_owned()),
        ("E2E_BASE_URL".to_owned(), origin.to_owned()),
        (
            "E2E_MAILPIT_URL".to_owned(),
            format!("https://127.0.0.1:{}", ports.mail),
        ),
    ]))
}

struct GatewayGuard {
    child: Option<std::process::Child>,
}

impl GatewayGuard {
    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            #[cfg(unix)]
            {
                let _ = std::process::Command::new("kill")
                    .args(["-TERM", &child.id().to_string()])
                    .status();
            }
            for _ in 0..40 {
                if let Ok(Some(_)) = child.try_wait() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for GatewayGuard {
    fn drop(&mut self) {
        self.stop();
    }
}

async fn start_candidate_gateway(
    ops_bin: &Path,
    scratch: &Path,
    ports: CandidatePorts,
    origin: &str,
    server_env: &BTreeMap<String, String>,
    pw_file: &Path,
) -> Result<GatewayGuard, String> {
    let sock_path = scratch.join("runtime-data/functions/http.sock");
    let pg_sock_dir = scratch.join("runtime-data/pg-socket");
    let upstream = format!("https://127.0.0.1:{}", ports.api);
    let cert_file = scratch.join("certs/cert.pem");
    let mut cmd = std::process::Command::new(ops_bin);
    cmd.args([
        "--local-gateway",
        "--unix-socket",
        sock_path.to_str().ok_or("non-UTF8 socket path")?,
        "--upstream",
        &upstream,
        "--db-socket",
        pg_sock_dir.to_str().ok_or("non-UTF8 pg socket dir")?,
        "--db-user",
        "postgres",
        "--db-name",
        "postgres",
        "--db-password-file",
        pw_file.to_str().ok_or("non-UTF8 password file")?,
    ])
    .env_clear()
    .env("PATH", env::var("PATH").unwrap_or_default())
    .env("SUPABASE_SERVICE_ROLE_KEY", &server_env["SERVICE_ROLE_KEY"])
    .env("SUPABASE_ANON_KEY", &server_env["ANON_KEY"])
    .env("PORTAL_APP_ORIGIN", origin)
    .env("PORTAL_ALLOWED_ORIGINS", origin)
    .env(
        "E2E_MAILPIT_URL",
        format!("https://127.0.0.1:{}", ports.mail),
    )
    .env("SSL_CERT_FILE", &cert_file)
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::inherit());
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start candidate local-gateway: {e}"))?;
    let mut guard = GatewayGuard { child: Some(child) };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while std::time::Instant::now() < deadline {
        if let Some(c) = guard.child.as_mut()
            && let Ok(Some(status)) = c.try_wait()
        {
            return Err(format!("Candidate local-gateway exited early: {status}"));
        }
        if sock_path.exists() {
            return Ok(guard);
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Err("Candidate local-gateway socket did not appear in time.".to_owned())
}

pub(super) async fn execute_candidate_phases(
    ctx: CandidateRunContext<'_>,
) -> Result<(Value, Option<Value>), String> {
    let CandidateRunContext {
        baseline_root,
        candidate_root,
        baseline_commit,
        proof_output,
        proof_env,
        scope,
        scratch,
        compose_file,
        environment,
        secrets,
        network_created,
        has_configuration,
        web_image_for_cleanup,
    } = ctx;
    let project = &scope.project;

    println!("Candidate: preparing fictional isolated self-host topology.");
    let baseline_inventory = config::stage_candidate_source(baseline_root, scratch, proof_env)?;
    let ports = config::allocate_candidate_ports()?;
    let origin = format!("https://127.0.0.1:{}", ports.public);
    config::write_candidate_supabase_config(scratch, project, ports, &origin)?;
    let env_file = scratch.join("selfhost.env");
    let server_env =
        config::generate_candidate_env(scratch, &env_file, &origin, &scope.network, secrets)?;

    fs::create_dir_all(scratch.join("certs")).map_err(|e| e.to_string())?;
    let cert_args = config::candidate_certificate_arguments(&scratch.join("certs"));
    run_child(ChildCommand {
        file: "openssl",
        args: &cert_args,
        cwd: scratch,
        env_map: environment,
        input: None,
        timeout_ms: 30_000,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await?;
    link_candidate_www(scratch)?;

    let mut configuration =
        compose::render_candidate_configuration(compose::CandidateConfigParams {
            scratch,
            env_file: &env_file,
            compose_file,
            scope,
            ports,
            server_env: &server_env,
            environment,
            secrets,
            archived: true,
        })
        .await?;
    *has_configuration = true;
    *web_image_for_cleanup = configuration["services"]["web"]["image"]
        .as_str()
        .unwrap_or("")
        .to_owned();

    run_compose(
        project,
        scratch,
        compose_file,
        environment,
        secrets,
        &["config", "--quiet"],
        60_000,
    )
    .await?;
    run_child(ChildCommand {
        file: "docker",
        args: &[
            "network".to_owned(),
            "create".to_owned(),
            "--label".to_owned(),
            format!("{OWNERSHIP_LABEL}={project}"),
            scope.network.clone(),
        ],
        cwd: scratch,
        env_map: environment,
        input: None,
        timeout_ms: 30_000,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await?;
    *network_created = true;
    println!("Candidate: pulling exact source pins and starting health-gated services.");
    run_compose(
        project,
        scratch,
        compose_file,
        environment,
        secrets,
        &["pull", "--quiet"],
        600_000,
    )
    .await?;
    let runtime_data = scratch.join("runtime-data");
    fs::create_dir_all(&runtime_data).map_err(|e| e.to_string())?;
    config::set_dir_private(&runtime_data)?;
    for name in ["postgres", "storage", "mailpit"] {
        let dir = runtime_data.join(name);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        config::set_dir_private(&dir)?;
    }
    let functions_dir = runtime_data.join("functions");
    fs::create_dir_all(&functions_dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&functions_dir, fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    let pg_sock_dir = runtime_data.join("pg-socket");
    fs::create_dir_all(&pg_sock_dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&pg_sock_dir, fs::Permissions::from_mode(0o1777))
            .map_err(|e| e.to_string())?;
    }
    let pg_pw_file = runtime_data.join("pg.pw");
    config::write_private_file(&pg_pw_file, &server_env["POSTGRES_PASSWORD"])?;
    let storage_image = configuration["services"]["storage"]["image"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    config::chown_storage_directory(
        scratch,
        project,
        &storage_image,
        web_image_for_cleanup,
        environment,
        secrets,
    )
    .await?;
    run_compose(
        project,
        scratch,
        compose_file,
        environment,
        secrets,
        &[
            "up",
            "-d",
            "--remove-orphans",
            "--wait",
            "--wait-timeout",
            "600",
        ],
        660_000,
    )
    .await?;
    migrations::verify_candidate_containers(
        project,
        scratch,
        compose_file,
        &scope.network,
        &configuration,
        environment,
        secrets,
    )
    .await?;

    let queries = maintenance_queries(proof_env)?;
    if run_sql(
        project,
        scratch,
        environment,
        secrets,
        &queries.ready,
        30_000,
        false,
    )
    .await?
        != "true"
    {
        return Err("Candidate database is not ready.".to_owned());
    }
    run_sql(
        project,
        scratch,
        environment,
        secrets,
        &queries.bootstrap,
        30_000,
        false,
    )
    .await?;

    let baseline_sources = migrations::staged_migration_map(scratch, &baseline_inventory)?;
    let baseline_names: Vec<String> = baseline_sources.keys().cloned().collect();
    let accepted_baseline = migrations::accepted_baseline_migrations(&baseline_names);
    let fixture_migrations = migrations::baseline_fixture_migrations(&accepted_baseline)?;
    migrations::replay_migrations(migrations::ReplayParams {
        project,
        scratch,
        environment,
        secrets,
        queries: &queries,
        proof_env,
        expected: &baseline_sources,
        migrations: &fixture_migrations,
        upgrade: false,
    })
    .await?;
    run_sql(
        project,
        scratch,
        environment,
        secrets,
        "NOTIFY pgrst,'reload schema';",
        30_000,
        false,
    )
    .await?;

    let fixture_env = build_fixture_env(ports, &origin, &server_env, secrets)?;
    let fixture_env_text: String = fixture_env
        .iter()
        .map(|(k, v)| format!("{k}={v}\n"))
        .collect();
    config::write_private_file(&scratch.join(".env.test.local"), &fixture_env_text)?;
    let child_env = suites::build_candidate_child_env(environment, &fixture_env, scratch, project);

    println!(
        "Candidate: baseline initialized; retaining password-only Auth/private event/file bytes and accepted claims/invoice snapshots."
    );
    let ops_bin = suites::resolve_ops_binary(candidate_root, environment, secrets).await?;
    let mut gateway_guard = if !configuration["services"]
        .as_object()
        .is_some_and(|s| s.contains_key("functions"))
    {
        Some(
            start_candidate_gateway(&ops_bin, scratch, ports, &origin, &server_env, &pg_pw_file)
                .await?,
        )
    } else {
        None
    };
    suites::run_ops_subcommand(
        &ops_bin,
        "--local-seed",
        scratch,
        &child_env,
        secrets,
        240_000,
    )
    .await?;
    if fixture_migrations != accepted_baseline {
        println!(
            "Candidate: completing the exact baseline migration history after fictional provisioning."
        );
        migrations::replay_migrations(migrations::ReplayParams {
            project,
            scratch,
            environment,
            secrets,
            queries: &queries,
            proof_env,
            expected: &baseline_sources,
            migrations: &accepted_baseline,
            upgrade: false,
        })
        .await?;
        run_sql(
            project,
            scratch,
            environment,
            secrets,
            "NOTIFY pgrst,'reload schema';",
            30_000,
            false,
        )
        .await?;
    }

    let current_maint = env::current_exe()
        .map_err(|e| format!("Failed to locate luminovia-maintenance executable: {e}"))?;
    let maint_str = current_maint.to_string_lossy().into_owned();
    let financial_before =
        run_probe_phase(&maint_str, "--create", scratch, &child_env, secrets).await?;
    println!("{financial_before}");

    let baseline_images = service_images_map(&configuration);
    let baseline_roles_raw = run_sql(
        project,
        scratch,
        environment,
        secrets,
        &queries.roles,
        30_000,
        false,
    )
    .await?;
    let baseline_roles: Value =
        serde_json::from_str(&baseline_roles_raw).map_err(|e| e.to_string())?;

    drop(gateway_guard.take());
    run_compose(
        project,
        scratch,
        compose_file,
        environment,
        secrets,
        &["stop"],
        120_000,
    )
    .await?;
    let candidate_inventory = config::stage_candidate_source(candidate_root, scratch, proof_env)?;
    configuration = compose::render_candidate_configuration(compose::CandidateConfigParams {
        scratch,
        env_file: &env_file,
        compose_file,
        scope,
        ports,
        server_env: &server_env,
        environment,
        secrets,
        archived: false,
    })
    .await?;
    let baseline_db_image = baseline_images.get("db").cloned().unwrap_or_default();
    let candidate_images = service_images_map(&configuration);
    let candidate_db_image = candidate_images.get("db").cloned().unwrap_or_default();
    if !baseline_db_image.starts_with("supabase/postgres:17.")
        || !candidate_db_image.starts_with("supabase/postgres:17.")
    {
        return Err(
            "Major PostgreSQL upgrades require a dedicated migration procedure.".to_owned(),
        );
    }
    let changed_services =
        diagnostics::changed_runtime_services(&baseline_images, &candidate_images);

    run_compose(
        project,
        scratch,
        compose_file,
        environment,
        secrets,
        &["pull", "--quiet"],
        600_000,
    )
    .await?;
    run_compose(
        project,
        scratch,
        compose_file,
        environment,
        secrets,
        &[
            "up",
            "-d",
            "--remove-orphans",
            "--wait",
            "--wait-timeout",
            "600",
            "--force-recreate",
        ],
        660_000,
    )
    .await?;
    let leftover_clamav = run_child(ChildCommand {
        file: "docker",
        args: &[
            "ps".to_owned(),
            "-aq".to_owned(),
            "--filter".to_owned(),
            format!("label=com.docker.compose.project={project}"),
            "--filter".to_owned(),
            "label=com.docker.compose.service=clamav".to_owned(),
        ],
        cwd: scratch,
        env_map: environment,
        input: None,
        timeout_ms: 30_000,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await?;
    if !leftover_clamav.is_empty() {
        return Err(
            "The retired scanner service remains in the candidate Compose project.".to_owned(),
        );
    }
    migrations::verify_candidate_containers(
        project,
        scratch,
        compose_file,
        &scope.network,
        &configuration,
        environment,
        secrets,
    )
    .await?;

    let candidate_sources = migrations::staged_migration_map(scratch, &candidate_inventory)?;
    let candidate_migrations: Vec<String> = candidate_sources.keys().cloned().collect();
    let upgrade_batch = migrations::replay_migrations(migrations::ReplayParams {
        project,
        scratch,
        environment,
        secrets,
        queries: &queries,
        proof_env,
        expected: &candidate_sources,
        migrations: &candidate_migrations,
        upgrade: true,
    })
    .await?;

    let after_roles_raw = run_sql(
        project,
        scratch,
        environment,
        secrets,
        &queries.roles,
        30_000,
        false,
    )
    .await?;
    let after_roles: Value = serde_json::from_str(&after_roles_raw).map_err(|e| e.to_string())?;
    if after_roles != baseline_roles {
        return Err("Baseline database roles, grantors and membership options changed.".to_owned());
    }
    run_sql(
        project,
        scratch,
        environment,
        secrets,
        "NOTIFY pgrst,'reload schema';",
        30_000,
        false,
    )
    .await?;

    let mut gateway_guard = if !configuration["services"]
        .as_object()
        .is_some_and(|s| s.contains_key("functions"))
    {
        Some(
            start_candidate_gateway(&ops_bin, scratch, ports, &origin, &server_env, &pg_pw_file)
                .await?,
        )
    } else {
        None
    };

    let financial_after =
        run_probe_phase(&maint_str, "--verify", scratch, &child_env, secrets).await?;
    let mut normalized_after = financial_after.clone();
    normalized_after["phase"] = json!("--create");
    if normalized_after != financial_before {
        return Err("Pre/post-upgrade financial probe receipts differ".to_owned());
    }
    println!("{financial_after}");
    println!(
        "PASS candidate retained-data upgrade: {} changed runtime services; existing password-only Auth/roles/private event/file bytes, accepted financial/invoice snapshots and migration history survived.",
        changed_services.len()
    );

    suites::verify_public_https_boundaries(
        &origin,
        &server_env["SUPABASE_PUBLISHABLE_KEY"],
        &server_env["SERVICE_ROLE_KEY"],
        &scratch.join("certs/cert.pem"),
    )
    .await?;
    suites::run_ops_subcommand(
        &ops_bin,
        "--local-seed",
        scratch,
        &child_env,
        secrets,
        240_000,
    )
    .await?;
    catalogue::restore_catalogue_if_present(scratch, candidate_root, project, environment, secrets)
        .await?;
    println!(
        "Candidate: TLS/public boundaries, retained-data proof and canonical curriculum fixture passed; running Rust suites."
    );
    let suite_count = suites::run_candidate_rust_suites(
        candidate_root,
        scratch,
        project,
        &ops_bin,
        environment,
        &child_env,
        secrets,
    )
    .await?;
    drop(gateway_guard.take());

    let mut pg_proof = None;
    if proof_output.is_some() && baseline_db_image != candidate_db_image {
        let rechecked = maintenance_inventory(scratch, None, proof_env)?;
        if rechecked != candidate_inventory {
            return Err("The candidate migration inventory changed after replay.".to_owned());
        }
        pg_proof = Some(json!({
            "schemaVersion": 1,
            "sourceImage": baseline_db_image,
            "targetImage": candidate_db_image,
            "postgresMajor": 17,
            "sourceCommit": baseline_commit,
            "migrationInventory": candidate_inventory.migration_inventory,
            "migrationInventorySha256": candidate_inventory.migration_inventory_sha256,
            "validation": {
                "kind": "isolated-selfhost-upgrade-fixture",
                "passed": true,
                "migrationSourcesExact": true,
                "existingCredentialsAndFileExact": true,
                "roleAndMembershipExact": true,
                "acceptedFinancialSnapshotsExact": true,
            },
            "requiresLiveDataPreflight": true,
        }));
    }
    let summary = json!({
        "status": "passed",
        "topology": "actual candidate eight-service selfhost Compose",
        "migrations": candidate_migrations.len(),
        "baselineUpgradePassed": true,
        "upgradeMigrationBatch": {
            "pendingMigrations": upgrade_batch.pending_migrations,
            "durationMs": upgrade_batch.duration_ms,
        },
        "changedServices": changed_services,
        "retainedPasswordOnlyAuthPrivateEventAndFile": true,
        "retainedAcceptedClaimsAndInvoices": true,
        "suites": suite_count,
        "realTlsWebSockets": true,
        "claims": 50,
        "privateMailpit": true,
        "fictionalOnly": true,
        "checkedAt": Timestamp::now().to_string(),
    });
    Ok((summary, pg_proof))
}
