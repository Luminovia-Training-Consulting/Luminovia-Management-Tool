//! Offline provisioning or one opt-in tick from an external five-minute timer.
//! This executable never installs grants, enables jobs, or edits pg_cron.
mod maintenance;
mod storage;

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let result = match &args[..] {
        [arg] if arg == "--emit-views" => maintenance::emit(&mut std::io::stdout().lock())
            .map_err(|_| "cannot emit maintenance views"),
        [arg] if arg == "--tick" => maintenance::tick().await,
        [arg] if arg == "--alerts-tick" => maintenance::alerts::tick().await,
        [arg] if arg == "--emit-alerts-views" => {
            maintenance::alerts::emit(&mut std::io::stdout().lock())
                .map_err(|_| "cannot emit course alert views")
        }
        [arg] if arg == "--publication-tick" => maintenance::publication::tick().await,
        [arg] if arg == "--emit-publication-views" => {
            maintenance::publication::emit(&mut std::io::stdout().lock())
                .map_err(|_| "cannot emit publication views")
        }
        _ => Err(
            "expected --tick, --emit-views, --alerts-tick, --emit-alerts-views, --publication-tick or --emit-publication-views",
        ),
    };
    if let Err(message) = result {
        eprintln!("{message}");
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}
