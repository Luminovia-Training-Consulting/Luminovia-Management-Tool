//! Local Academy operator CLI entrypoint for `luminovia-academy`.

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    luminovia_ops::run_academy().await
}
