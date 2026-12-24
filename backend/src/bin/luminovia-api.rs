//! Loopback HTTP API server entrypoint for `luminovia-api`.

#[tokio::main(flavor = "multi_thread")]
async fn main() -> std::process::ExitCode {
    luminovia_api::run().await
}
