//! Optional, bounded diagnostic for the owned, disposable QA stack.
mod cleanup;
mod exercise;
mod fixture;
#[cfg(test)]
mod loopback;
mod samples;
mod target;
use target::Target;

use serde_json::Value;
use std::{env, process::ExitCode};

type Check<T> = Result<T, &'static str>;

fn uuid() -> Check<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| "randomness unavailable")?;
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let n = u128::from_be_bytes(bytes);
    Ok(format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        n >> 96,
        (n >> 80) as u16,
        (n >> 64) as u16,
        (n >> 48) as u16,
        n & 0xffff_ffff_ffff
    ))
}

async fn measure() -> Check<Value> {
    let root = env::current_dir().map_err(|_| "missing working directory")?;
    let target = target::load(&root).await?;
    run_owned(&target).await
}

async fn run_owned(target: &Target) -> Check<Value> {
    let mut fixture = fixture::Fixture::new(target)?;
    let result = exercise::run(&mut fixture, target.sessions).await;
    // Do not publish even a partial report if disposal could not be confirmed.
    fixture.finish().await?;
    result
}

fn passed(report: &Value) -> bool {
    let Some(sessions @ (15 | 25)) = report["sessions"].as_u64() else {
        return false;
    };
    let transfers = exercise::TRANSFERS as u64;
    report["plannedTransfersPerDirection"] == transfers
        && [
            "auth",
            "marketplace",
            "calendar",
            "file_upload",
            "file_download",
        ]
        .into_iter()
        .all(|op| {
            let expected = if op.starts_with("file_") {
                transfers
            } else {
                sessions * exercise::ROUNDS as u64
            };
            let row = &report["operations"][op];
            row["requests"] == expected && row["succeeded"] == expected
        })
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    if env::args_os().len() != 1 {
        eprintln!("Configure QA sessions through LUMINOVIA_QA_LOAD_SESSIONS only.");
        return ExitCode::FAILURE;
    }
    if env::var_os("LUMINOVIA_QA_LOAD_SESSIONS").is_none() {
        println!(
            "QA load exercise disabled. Set LUMINOVIA_QA_LOAD_SESSIONS to 15 or 25 to measure the owned stack."
        );
        return ExitCode::SUCCESS;
    }
    match measure().await {
        Ok(report) => {
            println!("{report:#}");
            if passed(&report) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(_) => {
            eprintln!(
                "QA load exercise did not finish. Check ownership, stack readiness, fixture setup and cleanup locally."
            );
            ExitCode::FAILURE
        }
    }
}

#[test]
fn rejects_partial_reports_and_missing_transfers() {
    use serde_json::json;
    let mut report = json!({"sessions":15,"plannedTransfersPerDirection":6,"operations":{}});
    assert!(!passed(&report));
    for name in [
        "auth",
        "marketplace",
        "calendar",
        "file_upload",
        "file_download",
    ] {
        let count = if name.starts_with("file_") { 6 } else { 45 };
        report["operations"][name] = json!({"requests":count,"succeeded":count});
    }
    assert!(passed(&report));
    report["operations"]["calendar"]["succeeded"] = json!(44);
    assert!(!passed(&report));
    report["operations"]["calendar"]["succeeded"] = json!(45);
    report["operations"]["file_download"] = json!({"requests":5,"succeeded":5});
    assert!(!passed(&report));
}
