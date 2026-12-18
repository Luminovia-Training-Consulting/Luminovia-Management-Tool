//! Private per-service IPC and explicitly enabled Unix HTTP listeners.
#[cfg(unix)]
#[path = "common/account_auth.rs"]
mod account_auth;
#[cfg(unix)]
mod relay;
#[cfg(unix)]
mod storage;
#[cfg(unix)]
mod worker;
#[cfg(unix)]
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() == 1 && args[0] == "--mail-relay" {
        return relay::serve().await;
    }
    if args.len() == 1 && args[0] == "--mail-relay-health" {
        return relay::health().await;
    }
    match worker::run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("worker unavailable: {message}");
            std::process::ExitCode::FAILURE
        }
    }
}
#[cfg(not(unix))]
fn main() -> std::process::ExitCode {
    eprintln!("worker requires Unix");
    std::process::ExitCode::FAILURE
}
