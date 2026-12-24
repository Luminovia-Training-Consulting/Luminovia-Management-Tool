//! Private IPC and Unix HTTP worker entrypoint for `luminovia-worker`.

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    luminovia_workers::run_worker().await
}
