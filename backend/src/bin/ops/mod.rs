//! Unified operational subcommand dispatcher for `luminovia-ops`.

pub mod academy_a;
pub mod academy_cli_b;
pub mod admin_reset;
pub mod api_catalogue;
pub mod api_reference;
pub mod caddy_check;
pub mod course_catalogue;
pub mod examples_cli;
pub mod local_gateway;
pub mod local_ops;
pub mod local_runtime;
pub mod lti_browser_check;
pub mod ops_db;
pub mod pdf_import;
pub mod runtime_github;
pub mod runtime_github_cli;
pub mod runtime_github_config;
pub mod runtime_github_fs;
pub mod runtime_guard;
pub mod runtime_h5p_fixture;
pub mod runtime_pr_preview;
pub mod runtime_test;
pub mod runtime_test_browser;
pub mod runtime_test_config;
pub mod runtime_test_evidence;
pub mod runtime_test_exec;
pub mod runtime_test_lock;
pub mod runtime_test_phase;
pub mod runtime_test_preview;
pub mod runtime_test_snapshot;
pub mod runtime_test_stages;
pub mod scorm_browser_check;
pub mod scorm_host;
pub mod source_inventory;
pub mod sql_calculation_inventory;
pub mod ts_rpc_scan;
pub mod webhook_receiver;

use std::ffi::OsString;
use std::process::ExitCode;

pub const SUBCOMMANDS: &[&str] = &[
    "--local-env",
    "--local-bootstrap",
    "--local-credentials",
    "--local-reset",
    "--local-seed",
    "--local-admin-recovery",
    "--local-api-check",
    "--local-functions-ready",
    "--local-gateway",
    "--local-invite-check",
    "--local-preview-admin",
    "--admin-local-reset",
    "--portal",
    "--runtime-supervisor",
    "--local-check",
    "--persistence-check",
    "--prepare-database-template",
    "--academy-installation",
    "--academy-health",
    "--academy-browser-inventory",
    "--academy-browser-package",
    "--academy-check-public",
    "--academy-customer-draft",
    "--academy-host-preflight",
    "--academy-install-browser",
    "--academy-operator-bin",
    "--academy-rust-tool",
    "--academy-maintenance-bin",
    "--academy-plan",
    "--extract-git-archive",
    "--academy-registry-decide",
    "--academy-mail-profile",
    "--academy-target",
    "--academy-licence",
    "--academy-runtime-handoff",
    "--academy-runtime-config",
    "--academy-read-operator-input",
    "--academy-staging-plan",
    "--academy-course-material-http-check",
    "--academy-course-material-rehearsal",
    "--academy-swagger-http-check",
    "--import-job-pdfs",
    "--worker-dispatch",
    "--memory-pressure",
    "--runtime-test",
    "--runtime-test-preview",
    "--runtime-github",
    "--runtime-pr-preview",
    "--lti-browser-check",
    "--scorm-host",
    "--scorm-browser-check",
    "--caddy-check",
    "--course-catalogue",
    "--sql-calculation-inventory",
    "--native-rpc-catalogue",
    "--generate-api-reference",
    "--source-inventory",
    "--validate-portal-registry",
    "--example-academy-workflow",
    "--example-course-index",
    "--example-portal-plan",
    "--webhook-receiver",
];

fn print_usage() {
    eprintln!("Usage: luminovia-ops <subcommand> [args...]\n\nSubcommands:");
    for cmd in SUBCOMMANDS {
        eprintln!("  {cmd}");
    }
}

/// Dispatches CLI arguments (excluding argv[0]) to the matching operational subcommand.
pub async fn run(args: &[OsString]) -> ExitCode {
    let mut parsed = Vec::with_capacity(args.len());
    for arg in args {
        let Some(s) = arg.to_str() else {
            eprintln!("arguments must be valid UTF-8");
            return ExitCode::FAILURE;
        };
        parsed.push(s.to_owned());
    }

    let Some((cmd, rest)) = parsed.split_first() else {
        print_usage();
        return ExitCode::FAILURE;
    };

    if cmd == "--help" || cmd == "-h" {
        print_usage();
        return ExitCode::SUCCESS;
    }

    match cmd.as_str() {
        "--local-env" => local_ops::run_local_env(rest).await,
        "--local-bootstrap" => local_ops::run_local_bootstrap(rest).await,
        "--local-credentials" => local_ops::run_local_credentials(rest).await,
        "--local-reset" => local_ops::run_local_reset(rest).await,
        "--local-seed" => local_ops::run_local_seed(rest).await,
        "--local-admin-recovery" => local_ops::run_local_admin_recovery(rest).await,
        "--local-api-check" => local_ops::run_local_api_check(rest).await,
        "--local-functions-ready" => local_ops::run_local_functions_ready(rest).await,
        "--local-gateway" => local_gateway::run_local_gateway(rest).await,
        "--local-invite-check" => local_ops::run_local_invite_check(rest).await,
        "--local-preview-admin" => local_ops::run_local_preview_admin(rest).await,
        "--admin-local-reset" => admin_reset::run_admin_local_reset(rest).await,
        "--portal" => local_runtime::cli::run_portal(rest).await,
        "--runtime-supervisor" => local_runtime::supervisor::run_runtime_supervisor(rest).await,
        "--local-check" => local_runtime::check::run_local_check_cli(rest).await,
        "--persistence-check" => local_runtime::persistence::run_persistence_check(rest).await,
        "--prepare-database-template" => ops_db::run_prepare_database_template(rest).await,
        "--academy-installation" => local_ops::run_academy_installation(rest).await,
        "--academy-health" => local_ops::run_academy_health(rest).await,
        "--academy-browser-inventory" => academy_a::run_academy_browser_inventory(rest).await,
        "--academy-browser-package" => academy_a::run_academy_browser_package(rest).await,
        "--academy-check-public" => academy_a::run_academy_check_public(rest).await,
        "--academy-customer-draft" => academy_a::run_academy_customer_draft(rest).await,
        "--academy-host-preflight" => academy_a::run_academy_host_preflight(rest).await,
        "--academy-install-browser" => academy_a::run_academy_install_browser(rest).await,
        "--academy-operator-bin" => academy_cli_b::tools::run_academy_operator_bin(rest).await,
        "--academy-rust-tool" => academy_cli_b::tools::run_academy_rust_tool(rest).await,
        "--academy-maintenance-bin" => {
            academy_cli_b::tools::run_academy_maintenance_bin(rest).await
        }
        "--academy-plan" => academy_cli_b::tools::run_academy_plan_cli(rest).await,
        "--extract-git-archive" => academy_cli_b::tools::run_extract_git_archive(rest).await,
        "--academy-registry-decide" => {
            academy_cli_b::tools::run_academy_registry_decide(rest).await
        }
        "--academy-mail-profile" => academy_cli_b::tools::run_academy_mail_profile_cli(rest).await,
        "--academy-target" => academy_cli_b::tools::run_academy_target_cli(rest).await,
        "--academy-licence" => academy_cli_b::licence::run_academy_licence_cli(rest).await,
        "--academy-runtime-handoff" => {
            academy_cli_b::licence::run_academy_runtime_handoff_cli(rest).await
        }
        "--academy-runtime-config" => {
            academy_cli_b::runtime_config::run_academy_runtime_config_cli(rest).await
        }
        "--academy-read-operator-input" => {
            academy_cli_b::staging::run_academy_read_operator_input_cli(rest).await
        }
        "--academy-staging-plan" => {
            academy_cli_b::staging::run_academy_staging_plan_cli(rest).await
        }
        "--academy-course-material-http-check" => {
            academy_cli_b::rehearsal_http::run_course_material_http_check_cli(rest).await
        }
        "--academy-course-material-rehearsal" => {
            academy_cli_b::rehearsal::run_course_material_rehearsal_cli(rest).await
        }
        "--academy-swagger-http-check" => {
            academy_cli_b::rehearsal_swagger::run_swagger_http_check_cli(rest).await
        }
        "--import-job-pdfs" => pdf_import::run_import_job_pdfs(rest).await,
        "--worker-dispatch" => runtime_guard::run_worker_dispatch(rest).await,
        "--memory-pressure" => runtime_guard::run_memory_pressure(rest).await,
        "--runtime-test" => runtime_test::run_runtime_test(rest).await,
        "--runtime-test-preview" => runtime_test_preview::run_runtime_test_preview(rest).await,
        "--runtime-github" => runtime_github_cli::run_runtime_github(rest).await,
        "--runtime-pr-preview" => runtime_pr_preview::run_runtime_pr_preview(rest).await,
        "--lti-browser-check" => lti_browser_check::run_lti_browser_check(rest).await,
        "--scorm-host" => scorm_host::run_scorm_host(rest).await,
        "--scorm-browser-check" => scorm_browser_check::run_scorm_browser_check(rest).await,
        "--caddy-check" => caddy_check::run_caddy_check(rest).await,
        "--course-catalogue" => course_catalogue::run_course_catalogue(rest).await,
        "--sql-calculation-inventory" => {
            sql_calculation_inventory::run_sql_calculation_inventory(rest).await
        }
        "--native-rpc-catalogue" => api_catalogue::run_native_rpc_catalogue(rest).await,
        "--generate-api-reference" => api_reference::run_generate_api_reference(rest).await,
        "--source-inventory" => source_inventory::run_source_inventory(rest).await,
        "--validate-portal-registry" => source_inventory::run_validate_portal_registry(rest).await,
        "--example-academy-workflow" => examples_cli::run_example_academy_workflow(rest).await,
        "--example-course-index" => examples_cli::run_example_course_index(rest).await,
        "--example-portal-plan" => examples_cli::run_example_portal_plan(rest).await,
        "--webhook-receiver" => webhook_receiver::run_webhook_receiver(rest).await,
        other => {
            eprintln!("unknown subcommand: {other}");
            print_usage();
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn help_and_unknown_subcommand_return_expected_exit_codes() {
        assert_eq!(run(&[OsString::from("--help")]).await, ExitCode::SUCCESS);
        assert_eq!(run(&[]).await, ExitCode::FAILURE);
        assert_eq!(
            run(&[OsString::from("--nonexistent")]).await,
            ExitCode::FAILURE
        );
        assert!(SUBCOMMANDS.len() >= 16);
    }
}
