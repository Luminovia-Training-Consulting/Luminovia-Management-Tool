//! Unified operational CLI entrypoint for `luminovia-ops`.

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    luminovia_ops::run_ops().await
}
