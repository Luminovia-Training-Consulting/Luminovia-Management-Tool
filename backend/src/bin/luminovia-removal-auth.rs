//! Optional isolated GoTrue bridge for already authorized account receipts.
//! Only the explicitly provisioned Linux container can serve the private socket.
#[cfg(target_os = "linux")]
mod removal_auth;

#[cfg(target_os = "linux")]
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    if removal_auth::run().await.is_ok() {
        std::process::ExitCode::SUCCESS
    } else {
        // No provider responses, identities or secrets are written to logs.
        eprintln!("removal auth unavailable");
        std::process::ExitCode::FAILURE
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!("removal auth requires Linux");
    std::process::ExitCode::FAILURE
}
