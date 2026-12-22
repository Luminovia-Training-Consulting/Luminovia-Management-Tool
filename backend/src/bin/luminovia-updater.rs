//! Host CMS update orchestrator and release packager entrypoint.

#[path = "updater/compose.rs"]
mod compose;
#[path = "updater/config.rs"]
mod config;
#[path = "updater/gateway.rs"]
mod gateway;
#[path = "updater/github.rs"]
mod github;
#[path = "updater/migration.rs"]
mod migration;
#[path = "updater/orchestrator.rs"]
mod orchestrator;
#[path = "updater/packer.rs"]
mod packer;
#[path = "updater/tarball.rs"]
mod tarball;
#[path = "updater/uploads.rs"]
mod uploads;

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    orchestrator::run(&args).await
}
