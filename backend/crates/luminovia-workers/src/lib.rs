//! Background workers, mail relay, push, notices, webhook dispatcher, and website enquiry intake.

pub mod notices;
pub mod push;
#[cfg(unix)]
pub mod relay;
pub mod webhook;
pub mod webhook_bin;
pub mod website_enquiry_bin;
pub mod website_enquiry_listener;
pub mod website_enquiry_worker;
#[cfg(unix)]
pub mod worker;

/// Run the unified worker binary (`--mail-relay`, `--mail-relay-health`, `--notices`,
/// `--push`, `--webhook`, `--website-enquiry`, or default private Unix worker IPC).
pub async fn run_worker() -> std::process::ExitCode {
    #[cfg(unix)]
    {
        let args = std::env::args_os().skip(1).collect::<Vec<_>>();
        if args.is_empty() {
            return match worker::run().await {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(message) => {
                    eprintln!("worker unavailable: {message}");
                    std::process::ExitCode::FAILURE
                }
            };
        }
        if args.len() == 1 && args[0] == "--mail-relay" {
            return relay::serve().await;
        }
        if args.len() == 1 && args[0] == "--mail-relay-health" {
            return relay::health().await;
        }
        if args.len() == 1 && args[0] == "--website-enquiry" {
            return website_enquiry_bin::run().await;
        }
        if args[0] == "--notices" {
            return run_notices_with_args(&args[1..]).await;
        }
        if args[0] == "--push" {
            return run_push_with_args(&args[1..]).await;
        }
        if args[0] == "--webhook" {
            return webhook_bin::run_with_args(&args[1..]).await;
        }
        eprintln!("invalid worker arguments");
        std::process::ExitCode::from(2)
    }
    #[cfg(not(unix))]
    {
        eprintln!("worker requires Unix");
        std::process::ExitCode::FAILURE
    }
}

async fn run_notices_with_args(args: &[std::ffi::OsString]) -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    {
        let code = notices::runtime::main_with_args(args).await;
        std::process::ExitCode::from(u8::try_from(code).unwrap_or(1))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = args;
        eprintln!("notification worker requires Linux");
        std::process::ExitCode::from(2)
    }
}

async fn run_push_with_args(args: &[std::ffi::OsString]) -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    {
        let code = push::runtime::main_with_args(args).await;
        std::process::ExitCode::from(u8::try_from(code).unwrap_or(1))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = args;
        eprintln!("push delivery requires Linux");
        std::process::ExitCode::from(2)
    }
}

/// Run the notification mail delivery worker.
pub async fn run_notices() -> std::process::ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    run_notices_with_args(&args).await
}

/// Run the Web Push delivery worker.
pub async fn run_push() -> std::process::ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    run_push_with_args(&args).await
}

/// Run the tenant webhook dispatcher worker.
pub async fn run_webhook() -> std::process::ExitCode {
    webhook_bin::run().await
}

/// Run the website enquiry Unix socket HTTP ingress listener.
pub async fn run_website_enquiry() -> std::process::ExitCode {
    website_enquiry_bin::run().await
}
