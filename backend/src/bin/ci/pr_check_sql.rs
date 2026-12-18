//! Parallel SQL shard runner and CLI entrypoint for `luminovia-ci pr-check`.

use super::pr_check::{ImagePullCache, PrCheckOptions, pr_sql_shard_count, run_pr_check};
use super::pr_check_runner::{CancelSignal, SystemRunner, assert_local_docker};
use super::{CiError, append_file_text};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use tokio::task::JoinSet;

/// Run exhaustive SQL shards concurrently across separate owned PostgreSQL clusters.
pub async fn run_pr_sql_checks<FWorker, FutWorker>(
    sql_shards: usize,
    external_signal: Option<CancelSignal>,
    worker: FWorker,
) -> Result<(), CiError>
where
    FWorker: Fn(usize, usize, CancelSignal, Arc<ImagePullCache>) -> FutWorker + Send + Sync,
    FutWorker: Future<Output = Result<(), CiError>> + Send + 'static,
{
    if !(1..=4).contains(&sql_shards) {
        return Err(CiError::InvalidInput(
            "Use one to four valid SQL shards.".to_owned(),
        ));
    }
    let cancellation = CancelSignal::new();
    if external_signal
        .as_ref()
        .is_some_and(CancelSignal::is_aborted)
    {
        cancellation.cancel();
    }
    let pulls = Arc::new(Mutex::new(HashMap::new()));
    let mut set = JoinSet::new();
    for shard in 0..sql_shards {
        let cancel_clone = cancellation.clone();
        let pulls_clone = Arc::clone(&pulls);
        let fut = worker(shard, sql_shards, cancel_clone.clone(), pulls_clone);
        set.spawn(async move {
            let res = fut.await;
            if res.is_err() {
                cancel_clone.cancel();
            }
            res
        });
    }

    let mut failures = Vec::new();
    loop {
        tokio::select! {
            _ = async {
                if let Some(ref ext) = external_signal {
                    ext.aborted().await;
                } else {
                    std::future::pending::<()>().await;
                }
            }, if !cancellation.is_aborted() => {
                cancellation.cancel();
            }
            joined = set.join_next() => {
                match joined {
                    None => break,
                    Some(Ok(Ok(()))) => {}
                    Some(Ok(Err(err))) => failures.push(err),
                    Some(Err(join_err)) => failures.push(CiError::Subprocess(format!("SQL worker panicked: {join_err}"))),
                }
            }
        }
    }

    if !failures.is_empty() {
        let detail = failures
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        return Err(CiError::Aggregate(
            failures,
            format!(
                "PR SQL workers failed; owned cleanup completed or its errors are included. ({detail})"
            ),
        ));
    }
    if cancellation.is_aborted() {
        return Err(CiError::Subprocess("PR SQL checks cancelled.".to_owned()));
    }
    Ok(())
}

/// CLI entrypoint for `luminovia-ci pr-check <guards|sql|catalogue>`.
pub async fn cli(args: &[String]) -> ExitCode {
    let [mode] = args else {
        eprintln!("Choose guards, sql or catalogue.");
        return ExitCode::FAILURE;
    };
    let cwd = match std::env::current_dir() {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("Unable to determine current directory: {err}");
            return ExitCode::FAILURE;
        }
    };

    let cancel = CancelSignal::new();
    let cancel_sig = cancel.clone();
    tokio::spawn(async move {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            let mut sigterm = signal(SignalKind::terminate()).ok();
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = async {
                    if let Some(ref mut s) = sigterm {
                        s.recv().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => {}
            }
            cancel_sig.cancel();
        }
        #[cfg(not(unix))]
        {
            let _ = tokio::signal::ctrl_c().await;
            cancel_sig.cancel();
        }
    });

    let runner = Arc::new(SystemRunner);
    let summary_path = std::env::var_os("GITHUB_STEP_SUMMARY")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);

    let res = if mode == "sql" {
        let cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        match pr_sql_shard_count(cpus) {
            Ok(shards) => {
                let cwd = Arc::new(cwd);
                let summary_path = Arc::new(summary_path);
                run_pr_sql_checks(shards, Some(cancel), move |shard, total, sig, pulls| {
                    let cwd = Arc::clone(&cwd);
                    let runner = Arc::clone(&runner);
                    let summary_path = Arc::clone(&summary_path);
                    async move {
                        run_pr_check(
                            "sql",
                            PrCheckOptions {
                                cwd: &cwd,
                                node_executable: "node",
                                runner: runner.as_ref(),
                                docker: || assert_local_docker(runner.as_ref(), &cwd),
                                signal: Some(&sig),
                                report: |msg| println!("{msg}"),
                                sql_shard: shard,
                                sql_shards: total,
                                image_pulls: &pulls,
                                record_timing: |t| {
                                    if let Some(ref path) = *summary_path {
                                        let _ = append_file_text(
                                            path,
                                            &format!(
                                                "- SQL worker {}/{}: {} — {}s\n",
                                                t.worker, t.workers, t.suite, t.seconds
                                            ),
                                        );
                                    }
                                },
                            },
                        )
                        .await
                    }
                })
                .await
            }
            Err(err) => Err(err),
        }
    } else {
        let pulls = Mutex::new(HashMap::new());
        run_pr_check(
            mode,
            PrCheckOptions {
                cwd: &cwd,
                node_executable: "node",
                runner: runner.as_ref(),
                docker: || assert_local_docker(runner.as_ref(), &cwd),
                signal: Some(&cancel),
                report: |msg| println!("{msg}"),
                sql_shard: 0,
                sql_shards: 1,
                image_pulls: &pulls,
                record_timing: |_| {},
            },
        )
        .await
    };

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
