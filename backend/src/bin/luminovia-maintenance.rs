//! Offline maintenance and provisioning CLI entrypoint for `luminovia-maintenance`.

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    luminovia_ops::run_maintenance().await
}
