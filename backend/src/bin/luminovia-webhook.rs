//! Course webhook dispatcher entrypoint for `luminovia-webhook`.

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    luminovia_workers::run_webhook().await
}
