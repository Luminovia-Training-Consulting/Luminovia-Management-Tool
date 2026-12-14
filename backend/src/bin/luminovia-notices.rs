#[cfg(target_os = "linux")]
#[path = "notices/runtime.rs"]
mod runtime;

#[cfg(target_os = "linux")]
#[tokio::main(flavor = "current_thread")]
async fn main() {
    std::process::exit(runtime::main().await);
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("notification worker requires Linux");
    std::process::exit(2);
}
