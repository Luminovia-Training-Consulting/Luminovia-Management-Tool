//! Local operator. Only --check-public performs public HTTP probes. No listener, HTTP parameters, DSN or credential
//! arguments. A single signed command and its receipt travel over private pipes.
#[cfg(target_os = "linux")]
mod academy_exchange;
mod academy_export;
mod academy_health;
mod academy_operator;
mod academy_public;
mod academy_registry;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    #[cfg(target_os = "linux")]
    if let [mode, stage] = args.as_slice()
        && mode == "--publish-browser"
    {
        if academy_exchange::publish(std::path::Path::new(stage)).is_err() {
            eprintln!("academy_install_atomic_replacement_failed");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(target_os = "linux")]
    if args.first().is_some_and(|s| s == "--offboard") {
        match academy_export::host::run(&args[1..]) {
            Ok(receipt) => println!("{receipt}"),
            Err(_) => {
                eprintln!("academy_offboard_rejected");
                std::process::exit(1)
            }
        }
        return;
    }
    if let [mode] = args.as_slice() {
        if mode == "--browser-inventory" {
            if let Err(reason) = academy_registry::sbom_build::run() {
                eprintln!("academy_inventory_rejected: {reason}");
                std::process::exit(1);
            }
            return;
        }
        if mode == "--browser-clients" {
            if let Err(reason) = academy_registry::clients::run() {
                eprintln!("academy_clients_rejected: {reason}");
                std::process::exit(1);
            }
            return;
        }
        if mode == "--browser-pack" || mode == "--browser-index" || mode == "--browser-sbom" {
            if let Err(reason) = academy_registry::archive::run(mode.to_str().unwrap_or_default()) {
                eprintln!("academy_archive_rejected: {reason}");
                std::process::exit(1);
            }
            return;
        }
        if mode == "--public-evidence" {
            match academy_public::offline() {
                Ok(value) => println!("{value}"),
                Err(reason) => {
                    eprintln!("academy_public_{reason}");
                    std::process::exit(1)
                }
            }
            return;
        }
        if mode == "--check-public" {
            match academy_public::run().await {
                Ok(count) => println!("{count}"),
                Err(reason) => {
                    eprintln!("academy_public_{reason}");
                    std::process::exit(1)
                }
            }
            return;
        }
        if mode == "--registry-plan" {
            let Some(result) = academy_registry::run() else {
                eprintln!("academy_registry_rejected");
                std::process::exit(1)
            };
            println!("{result}");
            return;
        }
        if mode == "--health-topology" || mode == "--health-report" {
            let Some(report) = academy_health::run(mode == "--health-topology") else {
                eprintln!("academy_health_rejected");
                std::process::exit(1)
            };
            println!("{report}");
            return;
        }
        if mode == "--inventory-plan" {
            let Some(plan) = academy_operator::inventory::plan::build() else {
                eprintln!("academy_status_target_mismatch");
                std::process::exit(1)
            };
            println!("{plan}");
            return;
        }
        if mode == "--read-inventory" {
            let Some(receipt) = academy_operator::inventory::read() else {
                eprintln!("academy_status_target_mismatch");
                std::process::exit(1)
            };
            println!("{receipt}");
            return;
        }
        if mode == "--validate-terms" {
            let Ok(window) = academy_operator::inspect_terms() else {
                eprintln!("academy_licence_terms");
                std::process::exit(1)
            };
            println!("{window}");
            return;
        }
        if mode == "--verify-licence" || mode == "--verify-renewal" {
            match academy_operator::offline(mode == "--verify-renewal") {
                Ok(receipt) => println!("{receipt}"),
                Err(error) => {
                    let code = match error.to_string().as_str() {
                        "academy_install_renewal_inactive" => "academy_install_renewal_inactive",
                        "academy_install_renewal_issue_time" => {
                            "academy_install_renewal_issue_time"
                        }
                        _ => "academy_licence_rejected",
                    };
                    eprintln!("{code}");
                    std::process::exit(1)
                }
            }
            return;
        }
        if academy_export::dispatch(mode).is_err() {
            eprintln!("academy_export_rejected");
            std::process::exit(1)
        }
        return;
    }
    match academy_operator::run().await {
        Ok(receipt) => println!("{receipt}"),
        Err(error) if error.is::<academy_operator::StatusTargetMismatch>() => {
            eprintln!("academy_status_target_mismatch");
            std::process::exit(42)
        }
        Err(_) => {
            eprintln!("academy_installation_database_rejected");
            std::process::exit(1)
        }
    }
}
