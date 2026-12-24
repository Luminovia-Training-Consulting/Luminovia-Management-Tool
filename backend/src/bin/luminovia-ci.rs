//! CI, pull-request verification, metadata, and security-scan CLI entrypoint for `luminovia-ci`.

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    luminovia_ops::run_ci().await
}
