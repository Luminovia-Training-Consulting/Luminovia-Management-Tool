//! Web Push delivery worker entrypoint for `luminovia-push`.

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    luminovia_workers::run_push().await
}
