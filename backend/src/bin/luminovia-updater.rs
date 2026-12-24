//! Host CMS update orchestrator and release packager entrypoint for `luminovia-updater`.

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    luminovia_ops::run_updater().await
}
