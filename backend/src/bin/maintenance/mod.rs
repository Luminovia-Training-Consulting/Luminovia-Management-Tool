pub(crate) mod academy;
pub(crate) mod activation;
pub(crate) mod alerts;
pub(crate) mod auth_events;
pub(crate) mod baseline;
mod chat;
pub(crate) mod edge_groups;
pub(crate) mod ingress;
#[cfg(target_os = "linux")]
pub(crate) mod monitor;
pub(crate) mod ownership;
mod provision;
pub(crate) mod publication;
pub(crate) mod push;
#[cfg(unix)]
pub(crate) mod relay_env;
pub(crate) mod runtime_images;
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

const ROLE:&str="select current_user=session_user and current_setting('role')='none'
 and current_setting('session_replication_role')='origin' and r.rolcanlogin
 and not (r.rolinherit or r.rolsuper or r.rolcreaterole or r.rolcreatedb or r.rolreplication or r.rolbypassrls)
 and not exists(select from pg_catalog.pg_auth_members where member=r.oid or roleid=r.oid)
 and not exists(select from pg_catalog.pg_namespace n where n.nspname in ('private','public','maintenance','portal_publication','portal_alerts','cron','auth')
  and has_schema_privilege(r.oid,n.oid,'CREATE'))
 and not exists(select from pg_catalog.pg_class c join pg_catalog.pg_namespace n on n.oid=c.relnamespace
  where n.nspname in ('private','public','auth','cron') and c.relkind in ('r','p')
  and (c.relowner=r.oid or has_table_privilege(r.oid,c.oid,'DELETE,TRUNCATE')
    or has_any_column_privilege(r.oid,c.oid,'UPDATE,INSERT')))
 from pg_catalog.pg_roles r where r.rolname=session_user and r.rolname=$1";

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

macro_rules! prune {
    ($db:expr,$view:literal,$key:literal,$time:literal,$op:literal,$limit:literal,$before:expr) => {
        sqlx::query(concat!(
            "with due as (select ",
            $key,
            " from maintenance.",
            $view,
            " where ",
            $time,
            $op,
            "$1::text::timestamptz order by ",
            $time,
            ",",
            $key,
            " limit ",
            stringify!($limit),
            " for update skip locked)
            delete from maintenance.",
            $view,
            " d using due where d.",
            $key,
            "=due.",
            $key
        ))
        .bind($before)
        .execute(&mut *$db)
        .await?
        .rows_affected()
    };
}
async fn administration(db: &mut PgConnection, now: Timestamp) -> Result<u64> {
    let removed = prune!(
        db,
        "activity",
        "id",
        "created_at",
        "<=",
        10000,
        cutoff(now, 720)?
    );
    prune!(
        db,
        "plans",
        "id",
        "expires_at",
        "<=",
        10000,
        now.to_string()
    );
    prune!(
        db,
        "permits",
        "id",
        "expires_at",
        "<=",
        10000,
        now.to_string()
    );
    Ok(removed)
}

// Only static statements use the simple protocol. Keep login and scope
// values bound separately, before allowing any worker to access rows.
enum TransactionProfile {
    Retention,
    Delivery,
    AuthEvents,
    Push,
}
impl TransactionProfile {
    async fn prepare(self, db: &mut PgConnection, login: &str) -> Result<()> {
        macro_rules! settings {
            ($path:literal, $clock:literal, $lock:literal, $timeout:literal) => {
                concat!(
                    "set transaction isolation level read committed, read write;",
                    "set local search_path=",
                    $path,
                    ";",
                    $clock,
                    "set local lock_timeout='",
                    $lock,
                    "';",
                    "set local statement_timeout='",
                    $timeout,
                    "';",
                    "set local idle_in_transaction_session_timeout='10s'"
                )
            };
        }
        let sql = match self {
            Self::Retention => settings!(
                "''",
                "set local timezone='UTC';set local datestyle='ISO, YMD';",
                "2s",
                "30s"
            ),
            Self::Delivery => settings!(
                "''",
                "set local timezone='UTC';set local datestyle='ISO, YMD';",
                "2s",
                "20s"
            ),
            Self::AuthEvents => settings!(
                "pg_catalog",
                "set local timezone='UTC';set local datestyle='ISO, YMD';",
                "2s",
                "15s"
            ),
            Self::Push => settings!("pg_catalog", "", "5s", "20s"),
        };
        sqlx::Executor::execute(&mut *db, sql).await?;
        if !sqlx::query_scalar::<_, bool>(ROLE)
            .bind(login)
            .fetch_one(db)
            .await?
        {
            return Err(refused());
        }
        Ok(())
    }
}

async fn run(
    options: &PgConnectOptions,
    installation: &str,
    job: &str,
    now: Timestamp,
    slot: i64,
) -> Result<Option<u64>> {
    let mut connection = PgConnection::connect_with(options).await?;
    let mut tx = connection.begin().await?;
    let db = &mut *tx;
    TransactionProfile::Retention.prepare(db, LOGIN).await?;
    sqlx::query("select set_config('luminovia.maintenance_installation',$1,true),set_config('luminovia.maintenance_job',$2,true)")
        .bind(installation).bind(job).execute(&mut *db).await?;
    // A shared lock blocks re-scheduling old jobs during the tick. The view owner
    // sees every pg_cron role, including jobs invisible to this login under RLS.
    sqlx::query("lock table maintenance.legacy in share mode nowait")
        .execute(&mut *db)
        .await?;
    if !sqlx::query_scalar::<_, bool>("select ready from maintenance.identity")
        .fetch_one(&mut *db)
        .await?
    {
        return Err(refused());
    }
    let last = sqlx::query_scalar::<_, i64>(
        "select last_slot from maintenance.cursor where job=$1 for update skip locked",
    )
    .bind(job)
    .fetch_optional(&mut *db)
    .await?;
    if last.is_none_or(|last| last >= slot) {
        return Ok(None);
    }
    let removed = match job {
        "administration-activity" => administration(db, now).await?,
        "login-attempt" => prune!(
            db,
            "login_attempt",
            "identifier_hash",
            "window_start",
            "<",
            5000,
            cutoff(now, 1)?
        ),
        "company-course-webhook" => prune!(
            db,
            "webhook",
            "id",
            "occurred_at",
            "<",
            10000,
            cutoff(now, 720)?
        ),
        "chat" => match chat::run(db, now).await? {
            Some(n) => n,
            None => return Ok(None),
        },
        _ => return Err(refused()),
    };
    let marked = sqlx::query("update maintenance.cursor set last_slot=$2 where job=$1")
        .bind(job)
        .bind(slot)
        .execute(db)
        .await?;
    if marked.rows_affected() != 1 {
        return Err(refused());
    }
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
