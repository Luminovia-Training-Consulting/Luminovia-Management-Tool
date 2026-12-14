//! Private, per-service IPC, with an opt-in integration-only HTTP Unix socket.
#[cfg(unix)]
#[path = "common/account_auth.rs"]
mod account_auth;
#[cfg(unix)]
mod storage;
#[cfg(unix)]
mod worker;
#[cfg(unix)]
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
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
    std::process::ExitCode::FAILURE
}
