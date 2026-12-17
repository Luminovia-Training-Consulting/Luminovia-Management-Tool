//! Unified operational CLI entrypoint for `luminovia-ops`.

#[cfg_attr(not(unix), allow(dead_code))]
mod ops;

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    ops::run(&args).await
}
