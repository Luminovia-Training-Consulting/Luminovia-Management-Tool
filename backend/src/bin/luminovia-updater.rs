//! Host CMS update orchestrator and release packager entrypoint.

#[cfg_attr(not(unix), allow(dead_code))]
#[path = "updater/compose.rs"]
mod compose;
#[cfg_attr(not(unix), allow(dead_code))]
#[path = "updater/config.rs"]
mod config;
#[cfg_attr(not(unix), allow(dead_code))]
#[path = "updater/gateway.rs"]
mod gateway;
#[cfg_attr(not(unix), allow(dead_code))]
#[path = "updater/github.rs"]
mod github;
#[cfg_attr(not(unix), allow(dead_code))]
#[path = "updater/migration.rs"]
mod migration;
#[cfg_attr(not(unix), allow(dead_code))]
#[path = "updater/orchestrator.rs"]
mod orchestrator;
#[cfg_attr(not(unix), allow(dead_code))]
#[path = "updater/packer.rs"]
mod packer;
#[cfg_attr(not(unix), allow(dead_code))]
#[path = "updater/tarball.rs"]
mod tarball;

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    orchestrator::run(&args).await
}
