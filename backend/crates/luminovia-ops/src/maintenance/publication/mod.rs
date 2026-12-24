//! Independent publication login and explicit minute clock. Retention and
//! publication never share an enable switch, cursor, or database credential.
mod course;
mod course_views;
mod job;
mod job_views;
mod matching;
mod provision;
mod schedule_views;
pub(crate) use provision::{emit, refresh_job_views};

use super::{
    Connection, Duration, PgConnectOptions, PgConnection, Result, env, refused, timestamp,
};
use serde_json::{Value, json};
use sqlx::Row;

const LOGIN: &str = "luminovia_publication";
pub(crate) async fn tick() -> std::result::Result<(), &'static str> {
    if env::var("LUMINOVIA_PUBLICATION").as_deref() != Ok("scheduled-v1") {
        return Err("publication disabled");
    }
    let installation = env::var("LUMINOVIA_INSTALLATION_ID").map_err(|_| "missing installation")?;
    installation
        .parse::<luminovia_domain::identifiers::UserId>()
        .map_err(|_| "invalid installation")?;
    let options = luminovia_db::storage::options(
        [
            env::var_os("LUMINOVIA_INVOICE_DB_SOCKET"),
            env::var_os("LUMINOVIA_INVOICE_DB_DATABASE"),
            Some(LOGIN.into()),
            env::var_os("LUMINOVIA_PUBLICATION_DB_PASSWORD_FILE"),
        ],
        "invalid publication database settings",
    )?;
    let slot = jiff::Timestamp::now().as_second().div_euclid(60);
    let run = |kind| {
        tokio::time::timeout(
            Duration::from_secs(50),
            cycle(&options, &installation, kind, slot),
        )
    };
    let (course, job) = tokio::join!(run("course"), run("job"));
    let mut result = Ok(());
    for (name, outcome) in [("course", course), ("job", job)] {
        match outcome {
            Ok(Ok(Some(n))) => println!("{name} {n}"),
            Ok(Ok(None)) => {}
            _ => {
                eprintln!("{name} unavailable");
                result = Err("publication tick incomplete")
            }
        }
    }
    result
}
async fn cycle(
    options: &PgConnectOptions,
    installation: &str,
    kind: &str,
    slot: i64,
) -> Result<Option<u32>> {
    let mut conn = PgConnection::connect_with(options).await?;
    let mut tx = super::TransactionProfile::Delivery
        .start(&mut conn, LOGIN)
        .await?;
    let db = &mut *tx;
    let (ready, internal, last) = dao::begin(db, installation, kind).await?;
    if !ready {
        return Err(refused());
    }
    if last.is_none_or(|last| last >= slot) {
        return Ok(None);
    }
    let count = match kind {
        "course" => course::run(db, internal).await?,
        "job" if internal => job::run(db).await?,
        "job" => 0,
        _ => return Err(refused()),
    };
    dao::finish(db, kind, slot).await?;
    tx.commit().await?;
    Ok(Some(count))
}

fn one(result: sqlx::postgres::PgQueryResult) -> Result<()> {
    if result.rows_affected() != 1 {
        return Err(refused());
    }
    Ok(())
}
#[derive(Debug)]
enum Failure {
    Blocked(&'static str),
    Storage(sqlx::Error),
}
type Attempt<T> = std::result::Result<T, Failure>;
impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        Self::Storage(error)
    }
}
impl Failure {
    fn resolve(self, job: bool) -> Result<&'static str> {
        match self {
            Self::Blocked(reason) => Ok(reason),
            Self::Storage(e) => {
                let code = e.as_database_error().and_then(|d| d.code());
                storage_block(code.as_deref(), job).ok_or(e)
            }
        }
    }
}

// SQLSTATE 40001 is retryable. Only a version mismatch checked in Rust
// explicitly creates a permanent Blocked("40001") decision.
fn storage_block(code: Option<&str>, job: bool) -> Option<&'static str> {
    match code {
        Some("42501") => Some("42501"),
        Some("P0002") => Some("P0002"),
        Some("22023") if job => Some("22023"),
        _ => None,
    }
}

#[test]
fn serialization_failures_retry_but_stale_reviewed_versions_block() {
    for job in [true, false] {
        assert_eq!(storage_block(Some("40001"), job), None);
        assert_eq!(storage_block(Some("40P01"), job), None);
        assert_eq!(storage_block(Some("42501"), job), Some("42501"));
    }
    assert_eq!(Failure::Blocked("40001").resolve(true).unwrap(), "40001");
    assert_eq!(storage_block(Some("22023"), true), Some("22023"));
    assert_eq!(storage_block(Some("22023"), false), None);
}
mod dao;
use dao::{Gate, audit, require, target};
async fn reviewer(db: &mut PgConnection) -> Attempt<()> {
    for gate in [Gate::Reviewer, Gate::Roles, Gate::Permissions] {
        require(db, gate).await?;
    }
    Ok(())
}
