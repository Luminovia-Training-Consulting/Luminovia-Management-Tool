//! CI, pull-request verification, metadata, and security-scan CLI entrypoint for `luminovia-ci`.

#[cfg_attr(not(unix), allow(dead_code))]
mod ci;

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    ci::run(&args).await
}
