//! Loopback HTTP API server library for Luminovia.

pub mod api_log;
pub mod calendar;
pub mod finance;
pub mod server;

/// Run the HTTP API server and translate startup or drain failures to an exit code.
pub async fn run() -> std::process::ExitCode {
    match server::run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            std::process::ExitCode::FAILURE
        }
    }
}
