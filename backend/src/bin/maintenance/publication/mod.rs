//! Independent publication login and explicit minute clock. Retention and
//! publication never share an enable switch, cursor, or database credential.
mod course;
mod job;
mod job_views;
mod matching;
mod provision;
pub(crate) use provision::emit;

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
        .parse::<luminovia_backend::identifiers::UserId>()
        .map_err(|_| "invalid installation")?;
    let options = crate::storage::options(
        [
            env::var_os("LUMINOVIA_INVOICE_DB_SOCKET"),
            env::var_os("LUMINOVIA_INVOICE_DB_DATABASE"),
            Some(LOGIN.into()),
            env::var_os("LUMINOVIA_PUBLICATION_DB_PASSWORD_FILE"),
        ],
        "invalid publication database settings",
    )?;
    let run = |kind| {
        tokio::time::timeout(
            Duration::from_secs(50),
            cycle(&options, &installation, kind),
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
async fn cycle(options: &PgConnectOptions, installation: &str, kind: &str) -> Result<Option<u32>> {
    let mut conn = PgConnection::connect_with(options).await?;
    let mut tx = conn.begin().await?;
    let db = &mut *tx;
    for sql in [
        "set transaction isolation level read committed, read write",
        "set local search_path=''",
        "set local timezone='UTC'",
        "set local datestyle='ISO, YMD'",
        "set local lock_timeout='2s'",
        "set local statement_timeout='20s'",
        "set local idle_in_transaction_session_timeout='10s'",
    ] {
        sqlx::query(sql).execute(&mut *db).await?;
    }
    if !sqlx::query_scalar::<_, bool>(super::ROLE)
        .bind(LOGIN)
        .fetch_one(&mut *db)
        .await?
    {
        return Err(refused());
    }
    sqlx::query("select set_config('luminovia.publication_installation',$1,true),set_config('luminovia.publication_family',$2,true)")
        .bind(installation).bind(kind).execute(&mut *db).await?;
    sqlx::query("lock table portal_publication.legacy in share mode nowait")
        .execute(&mut *db)
        .await?;
    let (ready, internal, now): (bool, bool, String) = sqlx::query_as(
        "select ready,internal,transaction_timestamp()::text from portal_publication.identity",
    )
    .fetch_one(&mut *db)
    .await?;
    if !ready {
        return Err(refused());
    }
    let slot = timestamp(&now)?.as_second().div_euclid(60);
    let last = sqlx::query_scalar::<_, i64>(
        "select last_slot from portal_publication.cursor where family=$1 for update skip locked",
    )
    .bind(kind)
    .fetch_optional(&mut *db)
    .await?;
    if last.is_none_or(|last| last >= slot) {
        return Ok(None);
    }
    let count = match kind {
        "course" => course::run(db, internal).await?,
        "job" if internal => job::run(db).await?,
        "job" => 0,
        _ => return Err(refused()),
    };
    one(
        sqlx::query("update portal_publication.cursor set last_slot=$2 where family=$1")
            .bind(kind)
            .bind(slot)
            .execute(db)
            .await?,
    )?;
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
            Self::Storage(e) => match e
                .as_database_error()
                .and_then(|d| d.code())
                .map(|v| v.into_owned())
                .as_deref()
            {
                Some("42501") => Ok("42501"),
                Some("P0002") => Ok("P0002"),
                Some("22023") if job => Ok("22023"),
                Some("40001") if job => Ok("40001"),
                _ => Err(e),
            },
        }
    }
}
async fn lock(db: &mut PgConnection, query: &'static str) -> Attempt<()> {
    if sqlx::query(query).fetch_all(db).await?.is_empty() {
        return Err(Failure::Blocked("42501"));
    }
    Ok(())
}
async fn reviewer(db: &mut PgConnection) -> Attempt<()> {
    lock(db, "select id from portal_publication.reviewer for share").await?;
    lock(
        db,
        "select role from portal_publication.roles order by role for share",
    )
    .await?;
    lock(
        db,
        "select role from portal_publication.permissions order by role for share",
    )
    .await
}
async fn target(
    db: &mut PgConnection,
    id: &str,
    published: i32,
    draft: i32,
    stage: &str,
) -> Result<()> {
    sqlx::query("select set_config('luminovia.publication_target',$1,true),set_config('luminovia.publication_published',$2,true),
        set_config('luminovia.publication_draft',$3,true),set_config('luminovia.publication_stage',$4,true)")
        .bind(id).bind(published.to_string()).bind(draft.to_string()).bind(stage).execute(db).await?;
    Ok(())
}
async fn audit(
    db: &mut PgConnection,
    actor: Option<&str>,
    action: &str,
    id: &str,
    details: Value,
) -> Result<()> {
    one(sqlx::query(
        "insert into portal_publication.audit(actor_id,action,resource_id,details)
        values($1::text::uuid,$2,$3::text::uuid,$4::text::jsonb)",
    )
    .bind(actor)
    .bind(action)
    .bind(id)
    .bind(details.to_string())
    .execute(db)
    .await?)
}
