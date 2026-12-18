//! Port of `scripts/academy-course-material-rehearsal.mjs`.

use super::rehearsal_env::{
    assert_local_docker, build_local_config, clean_env, copy_filtered_dir, ensure_loopback_network,
    remove_loopback_network, run_env_cmd, verify_loopback_bindings,
};
use super::rehearsal_http::run_course_material_http_check;
use super::rehearsal_stack::build_http_client;
use super::rehearsal_swagger::run_swagger_http_check;
use super::{CliError, is_valid_edition, repo_root, set_mode};
use luminovia_backend::hex::random_hex;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::time::Duration;
use tokio::process::Command;

async fn wait_for_files(base: &str, origin: &str) -> Result<(), CliError> {
    let client = build_http_client(2)?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    while tokio::time::Instant::now() < deadline {
        if let Ok(resp) = client
            .request(
                reqwest::Method::OPTIONS,
                format!("{base}/functions/v1/files"),
            )
            .header("Origin", origin)
            .send()
            .await
            && resp.status().as_u16() == 204
        {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    Err(CliError::new(
        "Isolated Academy file gateway did not return HTTP 204.",
    ))
}

async fn stage_migrations(
    root: &Path,
    dst: &Path,
    env: &[(String, String)],
) -> Result<(), CliError> {
    let crate_dir = root.join("scripts/revamp/migration-history");
    let target_dir = crate_dir.join("target");
    let bin = target_dir.join(if cfg!(windows) {
        "debug/migration-history.exe"
    } else {
        "debug/migration-history"
    });
    if !bin.exists() {
        run_env_cmd(
            Path::new("cargo"),
            &[
                "build",
                "--locked",
                "--offline",
                "--quiet",
                "--bin",
                "migration-history",
                "--manifest-path",
                &crate_dir.join("Cargo.toml").to_string_lossy(),
                "--target-dir",
                &target_dir.to_string_lossy(),
            ],
            root,
            env,
            300_000,
        )
        .await?;
    }
    run_env_cmd(
        &bin,
        &[
            "stage-migrations",
            &root.to_string_lossy(),
            &dst.to_string_lossy(),
        ],
        root,
        &[],
        120_000,
    )
    .await?;
    Ok(())
}

fn link_node_modules(src: &Path, dst: &Path) -> Result<(), CliError> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(src, dst)
            .map_err(|_| CliError::new("Failed to symlink node_modules"))
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(src, dst)
            .map_err(|_| CliError::new("Failed to symlink node_modules"))
    }
}

pub async fn run_course_material_rehearsal_cli(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --academy-course-material-rehearsal [--swagger] [--auth-mail] [customer-self-hosted|customer-managed]"
        );
        return ExitCode::SUCCESS;
    }
    match rehearsal_impl(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn rehearsal_impl(args: &[String]) -> Result<(), CliError> {
    let check_swagger = args.iter().any(|a| a == "--swagger");
    let check_auth_mail = args.iter().any(|a| a == "--auth-mail");
    let requested: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|&a| a != "--swagger" && a != "--auth-mail")
        .collect();
    if requested.len() > 1 || !requested.iter().all(|e| is_valid_edition(e)) {
        return Err(CliError::new(
            "Usage: luminovia-ops --academy-course-material-rehearsal [--swagger] [--auth-mail] [customer-self-hosted|customer-managed]",
        ));
    }
    let editions: Vec<&str> = if requested.is_empty() {
        vec!["customer-self-hosted", "customer-managed"]
    } else {
        requested
    };
    let root = repo_root()?;
    let docker_host = assert_local_docker().await?;
    let env = clean_env(&docker_host);
    let release = run_env_cmd(
        Path::new("git"),
        &["rev-parse", "HEAD"],
        &root,
        &env,
        15_000,
    )
    .await?
    .trim()
    .to_owned();
    let working_tree_modified = !run_env_cmd(
        Path::new("git"),
        &["status", "--porcelain"],
        &root,
        &env,
        15_000,
    )
    .await?
    .trim()
    .is_empty();

    for edition in editions {
        let project = format!(
            "luminovia-portal-test-{}",
            random_hex(4).map_err(|_| CliError::new("random_hex failed"))?
        );
        let directory: PathBuf = std::env::temp_dir().join(format!(
            "luminovia-academy-material-{}",
            random_hex(6).map_err(|_| CliError::new("random_hex failed"))?
        ));
        fs::create_dir_all(&directory).map_err(|_| CliError::new("mkdtemp failed"))?;
        let cli = directory.join(if cfg!(windows) {
            "node_modules/.bin/supabase.exe"
        } else {
            "node_modules/.bin/supabase"
        });
        let mut edge_child: Option<tokio::process::Child> = None;
        let mut network_ready = false;
        let mut stack_attempted = false;

        let attempt: Result<(), CliError> = async {
            let (config, origin, base) =
                build_local_config(&root, &project, check_swagger, check_auth_mail)?;
            fs::create_dir_all(directory.join("supabase"))
                .map_err(|_| CliError::new("mkdir supabase failed"))?;
            stage_migrations(&root, &directory.join("supabase/migrations"), &env).await?;
            for component in ["functions", "templates"] {
                copy_filtered_dir(
                    &root.join("supabase").join(component),
                    &directory.join("supabase").join(component),
                    &root,
                )?;
            }
            link_node_modules(&root.join("node_modules"), &directory.join("node_modules"))?;
            let cfg_path = directory.join("supabase/config.toml");
            fs::write(&cfg_path, config).map_err(|_| CliError::new("write config.toml failed"))?;
            set_mode(&cfg_path, 0o600)?;

            let network = ensure_loopback_network(&project, &directory, &env).await?;
            network_ready = true;
            println!("Starting isolated Academy rehearsal for {edition}.");
            stack_attempted = true;
            run_env_cmd(
                &cli,
                &[
                    "start",
                    "--network-id",
                    &network,
                    "--exclude",
                    "studio,postgres-meta,edge-runtime,logflare,vector,imgproxy,supavisor",
                ],
                &directory,
                &env,
                240_000,
            )
            .await?;
            verify_loopback_bindings(&project, false, &directory, &env).await?;

            let edge_env = directory.join("edge.env");
            let edge_env_body = format!(
                "PORTAL_ALLOWED_ORIGINS={origin}\nPORTAL_APP_ORIGIN={origin}\n{}",
                if check_auth_mail {
                    "PORTAL_INVITES_ENABLED=true\n"
                } else {
                    ""
                }
            );
            fs::write(&edge_env, edge_env_body)
                .map_err(|_| CliError::new("write edge.env failed"))?;
            set_mode(&edge_env, 0o600)?;

            let mut edge_cmd = Command::new(&cli);
            edge_cmd
                .args([
                    "functions",
                    "serve",
                    "--network-id",
                    &network,
                    "--env-file",
                    &edge_env.to_string_lossy(),
                ])
                .current_dir(&directory)
                .env_clear()
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            for (k, v) in &env {
                edge_cmd.env(k, v);
            }
            edge_child = Some(
                edge_cmd
                    .spawn()
                    .map_err(|_| CliError::new("Failed to start functions serve"))?,
            );

            wait_for_files(&base, &origin).await?;
            verify_loopback_bindings(&project, true, &directory, &env).await?;

            let mut receipt = run_course_material_http_check(&directory, edition, &release).await?;
            if check_auth_mail {
                let auth_mail_out = run_env_cmd(
                    Path::new("node"),
                    &[&root
                        .join("scripts/testing/academy-auth-delivery-check.mjs")
                        .to_string_lossy()],
                    &directory,
                    &env,
                    90_000,
                )
                .await?;
                let auth_mail: Value = serde_json::from_str(&auth_mail_out)
                    .map_err(|_| CliError::new("Invalid auth_mail JSON"))?;
                receipt["auth_mail"] = auth_mail;
            }
            if check_swagger {
                receipt["swagger"] = run_swagger_http_check(&directory, edition).await?;
            }
            receipt["evidence"] = json!("isolated-local");
            receipt["working_tree_modified"] = json!(working_tree_modified);
            println!("{receipt}");
            Ok(())
        }
        .await;

        if let Some(mut child) = edge_child {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        if stack_attempted {
            let _ = run_env_cmd(
                &cli,
                &["stop", "--project-id", &project, "--no-backup"],
                &directory,
                &env,
                120_000,
            )
            .await;
        }
        if network_ready {
            let _ = remove_loopback_network(&project, &directory, &env).await;
        }
        let _ = fs::remove_dir_all(&directory);
        attempt?;
    }
    Ok(())
}
