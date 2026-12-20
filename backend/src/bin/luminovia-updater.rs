//! Host CMS update orchestrator and release packager entrypoint.

#[allow(dead_code)]
#[path = "updater/compose.rs"]
mod compose;
#[allow(dead_code)]
#[path = "updater/config.rs"]
mod config;
#[allow(dead_code)]
#[path = "updater/gateway.rs"]
mod gateway;
#[allow(dead_code)]
#[path = "updater/github.rs"]
mod github;
#[allow(dead_code)]
#[path = "updater/migration.rs"]
mod migration;
#[allow(dead_code)]
#[path = "updater/orchestrator.rs"]
mod orchestrator;
#[allow(dead_code)]
#[path = "updater/packer.rs"]
mod packer;
#[allow(dead_code)]
#[path = "updater/tarball.rs"]
mod tarball;
#[path = "updater/uploads.rs"]
mod uploads;

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    orchestrator::run(&args).await
}
