//! Unified operational, CI, maintenance, updater, Academy operator, and release-check library.

#[cfg(target_os = "linux")]
pub use luminovia_academy_export::academy_exchange;
pub use luminovia_academy_export::academy_export;
pub mod academy_operator;
pub use luminovia_academy_export::academy_public;
pub mod academy_registry;
pub(crate) mod academy_runtime;
pub mod ci;
pub mod maintenance;
pub mod ops;
pub mod package_cli;
pub mod release_check;
#[cfg(feature = "ts-bindings")]
pub mod ts_bindings;
pub mod updater;
#[cfg(unix)]
pub use luminovia_academy_export::xapi;

mod academy_bin;
mod maintenance_bin;
mod release_check_bin;
mod updater_bin;

#[cfg(test)]
/// Returns the `backend/` workspace directory derived from `CARGO_MANIFEST_DIR`.
pub(crate) fn backend_root() -> std::path::PathBuf {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(std::path::Path::parent)
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

/// Returns the repository root directory derived from `CARGO_MANIFEST_DIR`.
pub(crate) fn repo_root() -> std::path::PathBuf {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(std::path::Path::parent)
        .and_then(std::path::Path::parent)
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

/// Entrypoint for `luminovia-ops`.
pub async fn run_ops() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    ops::run(&args).await
}

/// Entrypoint for `luminovia-ci`.
pub async fn run_ci() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    ci::run(&args).await
}

/// Entrypoint for `luminovia-maintenance`.
pub async fn run_maintenance() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    maintenance_bin::run(&args).await
}

/// Entrypoint for `luminovia-updater`.
pub async fn run_updater() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    updater_bin::run(&args).await
}

/// Entrypoint for `luminovia-academy`.
pub async fn run_academy() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    academy_bin::run(&args).await
}

/// Entrypoint for `luminovia-release-check`.
pub fn run_release_check() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    release_check_bin::run(&args)
}
