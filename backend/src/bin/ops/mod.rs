//! Unified operational subcommand dispatcher for `luminovia-ops`.

pub mod admin_reset;
pub mod local_ops;
pub mod pdf_import;
pub mod runtime_guard;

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
    "--local-invite-check",
    "--local-preview-admin",
    "--local-capture",
    "--admin-local-reset",
    "--academy-installation",
    "--academy-health",
    "--import-job-pdfs",
    "--worker-dispatch",
    "--memory-pressure",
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
        "--local-invite-check" => local_ops::run_local_invite_check(rest).await,
        "--local-preview-admin" => local_ops::run_local_preview_admin(rest).await,
        "--local-capture" => local_ops::run_local_capture(rest).await,
        "--admin-local-reset" => admin_reset::run_admin_local_reset(rest).await,
        "--academy-installation" => local_ops::run_academy_installation(rest).await,
        "--academy-health" => local_ops::run_academy_health(rest).await,
        "--import-job-pdfs" => pdf_import::run_import_job_pdfs(rest).await,
        "--worker-dispatch" => runtime_guard::run_worker_dispatch(rest).await,
        "--memory-pressure" => runtime_guard::run_memory_pressure(rest).await,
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
        assert_eq!(SUBCOMMANDS.len(), 17);
    }
}
