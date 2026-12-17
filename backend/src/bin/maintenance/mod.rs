pub(crate) mod academy;
pub(crate) mod activation;
pub(crate) mod alerts;
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) mod atomic_recovery;
pub(crate) mod auth_events;
pub(crate) mod baseline;
mod chat;
#[cfg(target_os = "linux")]
pub(crate) mod checkpoint;
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) mod complete_backup;
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) mod daily_updates;
mod dao;
pub(crate) mod database_dao;
#[cfg(target_os = "linux")]
pub(crate) mod database_socket;
#[path = "../common/edge_inputs.rs"]
mod edge_inputs;
#[path = "../common/native_inputs.rs"]
mod native_inputs;
#[cfg(target_os = "linux")]
pub(crate) mod update_backup;
use dao::Batch;
pub(crate) mod edge_groups;
pub(crate) mod health_policy;
mod history_dao;
#[cfg(target_os = "linux")]
mod host_files;
#[cfg(target_os = "linux")]
mod host_services;
pub(crate) mod ingress;
#[cfg(target_os = "linux")]
pub(crate) mod monitor;
pub(crate) mod ownership;
pub(crate) mod preflight;
mod provision;
pub(crate) mod publication;
pub(crate) mod push;
pub(crate) mod recovery_key;
#[cfg(unix)]
pub(crate) mod relay_env;
pub(crate) mod release_health;
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) mod reset_live;
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) mod restore_ops;
mod retention;
pub(crate) mod runtime_images;
mod schedule_dao;
mod scheduler;
#[cfg(target_os = "linux")]
pub(crate) mod setup;
pub(crate) use provision::emit;

use jiff::{SignedDuration, Timestamp};
use sqlx::{Connection, PgConnection, postgres::PgConnectOptions};
use std::{env, time::Duration};

type Result<T> = std::result::Result<T, sqlx::Error>;
const LOGIN: &str = "luminovia_maintenance";
const JOBS: [(&str, i64, &str); 4] = [
    (
        "administration-activity",
        15,
        "prune_administration_activity",
    ),
    ("chat", 5, "prune_chat_messages"),
    ("login-attempt", 5, "prune_login_attempt_budget"),
    (
        "company-course-webhook",
        15,
        "prune_company_course_webhook_deliveries",
    ),
];

fn refused() -> sqlx::Error {
    sqlx::Error::Protocol("invalid maintenance state".into())
}

pub(crate) async fn tick() -> std::result::Result<(), &'static str> {
    if env::var("LUMINOVIA_MAINTENANCE").as_deref() != Ok("retention-v1") {
        return Err("maintenance disabled");
    }
    let installation = env::var("LUMINOVIA_INSTALLATION_ID").map_err(|_| "missing installation")?;
    installation
        .parse::<luminovia_backend::identifiers::UserId>()
        .map_err(|_| "invalid installation")?;
    let options = crate::storage::options(
        [
            env::var_os("LUMINOVIA_INVOICE_DB_SOCKET"),
            env::var_os("LUMINOVIA_INVOICE_DB_DATABASE"),
            Some(LOGIN.into()),
            env::var_os("LUMINOVIA_MAINTENANCE_DB_PASSWORD_FILE"),
        ],
        "invalid maintenance database settings",
    )?;
    // Start the jobs together so a busy chat batch cannot push the other jobs
    // out of their scheduled minute. Each timed-out connection rolls back its own slot.
    let mut pending = tokio::task::JoinSet::new();
    // All jobs share the same tick, including at minute boundaries. Avoid
    // connecting and taking locks for jobs that are not due.
    let now = Timestamp::now();
    let slot = now.as_second().div_euclid(60);
    for (job, minutes, _) in JOBS {
        if slot.rem_euclid(minutes) != 0 {
            continue;
        }
        let options = options.clone();
        let installation = installation.clone();
        pending.spawn(async move {
            (
                job,
                tokio::time::timeout(
                    Duration::from_secs(50),
                    run(&options, &installation, job, now, slot),
                )
                .await,
            )
        });
    }
    let mut result = Ok(());
    while let Some(outcome) = pending.join_next().await {
        match outcome {
            Ok((job, Ok(Ok(Some(n))))) => println!("{job} {n}"),
            Ok((_, Ok(Ok(None)))) => {}
            Ok((job, _)) => {
                eprintln!("{job} unavailable");
                result = Err("retention tick incomplete");
            }
            Err(_) => result = Err("retention tick interrupted"),
        }
    }
    result
}

async fn administration(db: &mut PgConnection, now: Timestamp) -> Result<u64> {
    let removed = dao::prune(db, Batch::Activity, cutoff(now, 720)?).await?;
    dao::prune(db, Batch::Plans, now.to_string()).await?;
    dao::prune(db, Batch::Permits, now.to_string()).await?;
    Ok(removed)
}

enum TransactionProfile {
    Retention,
    Delivery,
    AuthEvents,
    Push,
}
async fn run(
    options: &PgConnectOptions,
    installation: &str,
    job: &str,
    now: Timestamp,
    slot: i64,
) -> Result<Option<u64>> {
    let mut connection = PgConnection::connect_with(options).await?;
    let mut tx = TransactionProfile::Retention
        .start(&mut connection, LOGIN)
        .await?;
    let db = &mut *tx;
    let (ready, last) = dao::begin(db, installation, job).await?;
    if !ready {
        return Err(refused());
    }
    if last.is_none_or(|last| last >= slot) {
        return Ok(None);
    }
    let removed = match job {
        "administration-activity" => administration(db, now).await?,
        "login-attempt" => dao::prune(db, Batch::Attempts, cutoff(now, 1)?).await?,
        "company-course-webhook" => dao::prune(db, Batch::Webhooks, cutoff(now, 720)?).await?,
        "chat" => match chat::run(db, now).await? {
            Some(n) => n,
            None => return Ok(None),
        },
        _ => return Err(refused()),
    };
    dao::mark(db, job, slot).await?;
    tx.commit().await?;
    Ok(Some(removed))
}
fn cutoff(now: Timestamp, hours: i64) -> Result<String> {
    now.checked_sub(SignedDuration::from_hours(hours))
        .map(|t| t.to_string())
        .map_err(|_| refused())
}

fn timestamp(input: &str) -> Result<Timestamp> {
    let now = input
        .strip_suffix("+00")
        .ok_or_else(refused)?
        .replace(' ', "T");
    format!("{now}Z")
        .parse::<Timestamp>()
        .map_err(|_| refused())
}
