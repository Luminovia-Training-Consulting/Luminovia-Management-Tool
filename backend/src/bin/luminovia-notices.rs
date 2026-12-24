//! Notification delivery worker entrypoint for `luminovia-notices`.

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    luminovia_workers::run_notices().await
}
