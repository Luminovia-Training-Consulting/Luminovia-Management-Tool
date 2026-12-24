//! Offline release verification CLI entrypoint for `luminovia-release-check`.

fn main() -> std::process::ExitCode {
    luminovia_ops::run_release_check()
}
