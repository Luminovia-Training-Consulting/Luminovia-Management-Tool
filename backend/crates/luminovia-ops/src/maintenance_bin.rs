//! Offline provisioning or one opt-in tick from an external five-minute timer.
//! This executable never installs grants, enables jobs, or edits pg_cron.
use crate::maintenance;
#[cfg(unix)]
use crate::xapi;

pub(crate) async fn run(args: &[std::ffi::OsString]) -> std::process::ExitCode {
    if let [arg, rest @ ..] = args {
        if arg == "--create-recovery-key" {
            return match maintenance::recovery_key::run(rest) {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(_) => std::process::ExitCode::FAILURE,
            };
        }
        if arg == "--atomic-recovery" {
            return match maintenance::atomic_recovery::run(rest) {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(message) => {
                    eprintln!("{message}");
                    std::process::ExitCode::FAILURE
                }
            };
        }
        if arg == "--daily-updates" {
            return match maintenance::daily_updates::run(rest).await {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(message) => {
                    eprintln!("{message}");
                    std::process::ExitCode::FAILURE
                }
            };
        }
        if arg == "--restore-ops" {
            return match maintenance::restore_ops::run(rest).await {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(message) => {
                    eprintln!("{message}");
                    std::process::ExitCode::FAILURE
                }
            };
        }
        #[cfg(target_os = "linux")]
        if arg == "--complete-backup" {
            return match maintenance::complete_backup::run(rest).await {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(message) => {
                    eprintln!("{message}");
                    std::process::ExitCode::FAILURE
                }
            };
        }
        #[cfg(target_os = "linux")]
        if arg == "--reset-live" {
            return match maintenance::reset_live::run(rest).await {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(message) => {
                    eprintln!("{message}");
                    std::process::ExitCode::FAILURE
                }
            };
        }
    }
    let result = match args {
        #[cfg(target_os = "linux")]
        [arg, rest @ ..] if arg == "--database-socket" => maintenance::database_socket::run(rest),
        #[cfg(target_os = "linux")]
        [arg, tree] if arg == "--postgres-preflight-plan" => {
            maintenance::preflight::check_plan(std::path::Path::new(tree))
        }
        #[cfg(target_os = "linux")]
        [arg] if arg == "--postgres-preflight" => maintenance::preflight::execute().await,
        #[cfg(target_os = "linux")]
        [arg] if arg == "--runtime-checkpoint" => maintenance::checkpoint::execute().await,
        #[cfg(target_os = "linux")]
        [arg] if arg == "--update-backup" => maintenance::update_backup::execute().await,
        #[cfg(target_os = "linux")]
        [arg] if arg == "--update-backup-version" => {
            println!("update-backup-v1");
            Ok(())
        }
        #[cfg(target_os = "linux")]
        [arg] if arg == "--complete-backup-version" => {
            println!("{}", maintenance::complete_backup::FORMAT);
            Ok(())
        }
        #[cfg(target_os = "linux")]
        [arg] if arg == "--runtime-checkpoint-version" => {
            println!("runtime-checkpoint-v2");
            Ok(())
        }
        [arg] if arg == "--edge-retirement" => maintenance::edge_groups::run(),
        [arg] if arg == "--plan-runtime-images" => maintenance::runtime_images::run(),
        [arg] if arg == "--plan-activation-v2" => maintenance::activation::run_with_inventory(),
        [arg] if arg == "--plan-activation" => maintenance::activation::run(),
        [arg] if arg == "--check-release-health" => maintenance::release_health::run(),
        #[cfg(target_os = "linux")]
        [arg, rest @ ..] if arg == "--release-status" => {
            maintenance::monitor::release_status(rest).await
        }
        #[cfg(target_os = "linux")]
        [arg] if arg == "--verify-monitor-unit" => maintenance::monitor::unit::verify(),
        #[cfg(target_os = "linux")]
        [arg, rest @ ..] if arg == "--deployment-monitor" => maintenance::monitor::run(rest).await,
        #[cfg(target_os = "linux")]
        [arg, rest @ ..] if arg == "--generate-env" => maintenance::setup::run(rest),
        #[cfg(target_os = "linux")]
        [arg, rest @ ..] if arg == "--generate-academy-env" => {
            maintenance::setup::academy::run(rest)
        }
        [arg, ..]
            if arg == "--describe-academy-runtime"
                || arg == "--plan-academy-staging"
                || arg == "--academy-capacity"
                || arg == "--academy-host"
                || arg == "--academy-target"
                || arg == "--academy-ingress"
                || arg == "--academy-exchange"
                || arg == "--academy-rate" =>
        {
            maintenance::academy::run(args)
        }
        #[cfg(unix)]
        [arg, file] if arg == "--configure-mail-relay" => {
            maintenance::relay_env::run(file.as_ref(), false)
        }
        #[cfg(unix)]
        [arg, file, apply] if arg == "--configure-mail-relay" && apply == "--apply" => {
            maintenance::relay_env::run(file.as_ref(), true)
        }
        #[cfg(unix)]
        [arg, file] if arg == "--xapi-deliver" => xapi::deliver(file.as_ref())
            .await
            .map_err(|_| "xAPI delivery incomplete"),
        #[cfg(unix)]
        [arg, courses, checkpoint] if arg == "--xapi-dispatch" => {
            xapi::dispatch(courses.as_ref(), checkpoint.as_ref())
                .await
                .map_err(|_| "xAPI dispatch incomplete")
        }
        [arg] if arg == "--emit-push-views" => {
            maintenance::push::emit(&mut std::io::stdout().lock())
                .map_err(|_| "cannot emit push operator views")
        }
        [arg] if arg == "--configure-web-push" => maintenance::push::configure().await,
        [arg] if arg == "--emit-views" => maintenance::emit(&mut std::io::stdout().lock())
            .map_err(|_| "cannot emit maintenance views"),
        [arg] if arg == "--verify-native-relay" => maintenance::ingress::verify_relay(),
        [arg] if arg == "--verify-native-compose" => maintenance::ingress::verify_native_compose(),
        [arg] if arg == "--render-native-clusters" => maintenance::ingress::native_clusters(),
        #[cfg(unix)]
        [arg] if arg == "--sync-storage-routes" => maintenance::ingress::sync_routes::run(),
        [arg] if arg == "--render-storage-reference" => maintenance::ingress::reference(),
        [arg] if arg == "--render-storage-routes" => maintenance::ingress::render(),
        [arg] if arg == "--verify-storage-routes" => maintenance::ingress::verify(),
        [arg] if arg == "--fingerprint-preflight" => maintenance::preflight::run(),
        [arg] if arg == "--emit-storage-history" => maintenance::baseline::emit(),
        [arg] if arg == "--verify-storage-history" => maintenance::baseline::verify(),
        [arg] if arg == "--emit-database-probes" => maintenance::database_dao::emit(),
        [arg] if arg == "--emit-dba-indexes" => {
            maintenance::dba_indexes_dao::emit(&mut std::io::stdout().lock())
                .map_err(|_| "cannot emit dba index statements")
        }
        [arg] if arg == "--emit-log-partitioning" => maintenance::log_partitioning_dao::run(),
        [arg] if arg == "--check-database-collations" => maintenance::database_dao::check(),
        [arg] if arg == "--emit-schedule-facts" => maintenance::ownership::emit(),
        [arg, id] if arg == "--verify-schedule-sources" => id
            .to_str()
            .ok_or("invalid installation")
            .and_then(maintenance::ownership::verify_sources),
        [arg, id] if arg == "--verify-schedule-owners" => id
            .to_str()
            .ok_or("invalid installation")
            .and_then(maintenance::ownership::verify),
        [arg] if arg == "--tick" => maintenance::tick().await,
        [arg] if arg == "--auth-events-tick" => maintenance::auth_events::tick().await,
        [arg] if arg == "--emit-auth-events-views" => {
            maintenance::auth_events::emit(&mut std::io::stdout().lock())
                .map_err(|_| "cannot emit auth event views")
        }
        [arg] if arg == "--refresh-auth-events-views" => {
            maintenance::auth_events::refresh(&mut std::io::stdout().lock())
                .map_err(|_| "cannot emit auth event views")
        }
        [arg] if arg == "--emit-auth-events-handoff" => {
            maintenance::auth_events::handoff(&mut std::io::stdout().lock())
                .map_err(|_| "cannot emit auth event handoff")
        }
        [arg] if arg == "--alerts-tick" => maintenance::alerts::tick().await,
        [arg] if arg == "--emit-alerts-views" => {
            maintenance::alerts::emit(&mut std::io::stdout().lock())
                .map_err(|_| "cannot emit course alert views")
        }
        [arg] if arg == "--publication-tick" => maintenance::publication::tick().await,
        [arg] if arg == "--refresh-publication-views" => {
            maintenance::publication::refresh_job_views(&mut std::io::stdout().lock())
                .map_err(|_| "cannot emit publication refresh")
        }
        [arg] if arg == "--emit-publication-views" => {
            maintenance::publication::emit(&mut std::io::stdout().lock())
                .map_err(|_| "cannot emit publication views")
        }
        _ => Err(
            "expected --create-recovery-key --directory DIR [--age-keygen PATH], --atomic-recovery ..., --daily-updates ..., --restore-ops ..., --complete-backup ..., --complete-backup-version, --reset-live ..., --database-socket MODE LOGINS, --postgres-preflight-plan TREE, --postgres-preflight, --runtime-checkpoint, --runtime-checkpoint-version, --update-backup, --update-backup-version, --fingerprint-preflight, --edge-retirement, --plan-activation, --plan-activation-v2, --check-release-health, --emit-database-probes, --emit-dba-indexes, --emit-log-partitioning, --check-database-collations, --plan-runtime-images, --release-status --installed|--check, --verify-monitor-unit, --deployment-monitor --status|--once [--recover-stateless], --academy-target, --academy-host, --academy-ingress, --academy-rate, --academy-exchange, --plan-academy-staging, --academy-capacity, --generate-env --help, --generate-academy-env ROOT ORIGIN ID EDITION BIND, --describe-academy-runtime, --configure-mail-relay FILE [--apply], --xapi-deliver ARCHIVE, --xapi-dispatch COURSES CHECKPOINT, --verify-native-relay, --verify-native-compose, --render-native-clusters, --emit-push-views, --configure-web-push, --render-storage-reference, --render-storage-routes, --verify-storage-routes, --emit-storage-history, --verify-storage-history, --verify-schedule-owners INSTALLATION, --emit-schedule-facts, --verify-schedule-sources INSTALLATION, --tick, --emit-views, --alerts-tick, --emit-alerts-views, --publication-tick, --emit-publication-views, --refresh-publication-views, --auth-events-tick, --emit-auth-events-views, --refresh-auth-events-views or --emit-auth-events-handoff",
        ),
    };
    if let Err(message) = result {
        eprintln!("{message}");
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}
