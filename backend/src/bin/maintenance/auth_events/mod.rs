//! Project a bounded batch of GoTrue audit facts. No session, payload,
//! address or user credential ever enters this executable.
mod provision;
use super::{Connection, Duration, PgConnection, Result, SignedDuration, env, refused, timestamp};
use luminovia_backend::identifiers::UserId;
pub(crate) use provision::{emit, handoff};

const LOGIN: &str = "luminovia_auth_events";
// Keep the private projection allowlists and the worker's tag dispatch
// generated from one list, including which events may retain an actor.
macro_rules! auth_events {
    ($(($source:literal, $action:literal, $actor:literal $(,)?)),+ $(,)?) => {
        const EVENTS: &[(&str, &str, bool)] = &[$(($source, $action, $actor)),+];
        fn classify(tag: &str) -> Option<(&'static str, bool)> {
            match tag {
                $($source => Some(($action, $actor)),)+
                _ => None,
            }
        }
    };
}
auth_events![
    ("user_signedup", "account.auth.created", true),
    ("user_invited", "account.auth.invited", true),
    ("user_modified", "account.auth.updated", true),
    (
        "user_updated_password",
        "account.auth.password_updated",
        true,
    ),
    ("user_deleted", "account.auth.deleted", true),
    (
        "user_recovery_requested",
        "mail.auth.recovery_requested",
        false,
    ),
    (
        "user_confirmation_requested",
        "mail.auth.confirmation_requested",
        false,
    ),
    (
        "user_email_change_requested",
        "mail.auth.email_change_requested",
        false,
    ),
];

const READ: &str =
    "select id::text,tag,actor,occurred::text from portal_auth_events.pending limit 1024";
const ACK: &str =
    "insert into portal_auth_events.acknowledge(id) select unnest($1::text[]::uuid[])";
const WRITE:&str = "insert into portal_auth_events.journal(actor_id,action,created_at)
 select actor::uuid,label,occurred::timestamptz from unnest($1::text[],$2::text[],$3::text[]) facts(actor,label,occurred)";

pub(crate) async fn tick() -> std::result::Result<(), &'static str> {
    if env::var("LUMINOVIA_AUTH_EVENTS").as_deref() != Ok("auth-audit-v1") {
        return Err("auth event projection disabled");
    }
    let installation = env::var("LUMINOVIA_INSTALLATION_ID").map_err(|_| "missing installation")?;
    installation
        .parse::<UserId>()
        .map_err(|_| "invalid installation")?;
    let options = crate::storage::options(
        [
            env::var_os("LUMINOVIA_INVOICE_DB_SOCKET"),
            env::var_os("LUMINOVIA_INVOICE_DB_DATABASE"),
            Some(LOGIN.into()),
            env::var_os("LUMINOVIA_AUTH_EVENTS_DB_PASSWORD_FILE"),
        ],
        "invalid auth event database settings",
    )?;
    match tokio::time::timeout(Duration::from_secs(40), run(&options, &installation)).await {
        Ok(Ok((read, written))) => {
            println!("auth-events consumed {read} published {written}");
            Ok(())
        }
        _ => Err("auth event projection unavailable"),
    }
}
async fn run(options: &super::PgConnectOptions, installation: &str) -> Result<(usize, usize)> {
    let mut conn = PgConnection::connect_with(options).await?;
    let mut tx = conn.begin().await?;
    let db = &mut *tx;
    for command in [
        "set transaction isolation level read committed,read write",
        "set local search_path=pg_catalog",
        "set local timezone='UTC'",
        "set local datestyle='ISO, YMD'",
        "set local lock_timeout='2s'",
        "set local statement_timeout='15s'",
        "set local idle_in_transaction_session_timeout='10s'",
    ] {
        sqlx::query(command).execute(&mut *db).await?;
    }
    if !sqlx::query_scalar::<_, bool>(super::ROLE)
        .bind(LOGIN)
        .fetch_one(&mut *db)
        .await?
    {
        return Err(refused());
    }
    sqlx::query("select set_config('luminovia.auth_event_installation',$1,true)")
        .bind(installation)
        .execute(&mut *db)
        .await?;
    // SHARE UPDATE EXCLUSIVE conflicts with a second tick and trigger DDL,
    // but not GoTrue INSERTs. Lock the destination before reading pending
    // events, in the same order used by the native journal clear.
    sqlx::query("lock table portal_auth_events.source_lock in share update exclusive mode nowait")
        .execute(&mut *db)
        .await?;
    // An empty signed insert takes ROW EXCLUSIVE on the journal only.
    // A LOCK on this view would recursively lock its identity dependencies.
    sqlx::query(WRITE)
        .bind(Vec::<Option<String>>::new())
        .bind(Vec::<String>::new())
        .bind(Vec::<String>::new())
        .execute(&mut *db)
        .await?;
    let raw: String = sqlx::query_scalar(
        "select clock_timestamp()::text from portal_auth_events.identity where ready",
    )
    .fetch_one(&mut *db)
    .await?;
    let now = timestamp(&raw)?;
    let cutoff = now
        .checked_sub(SignedDuration::from_hours(720))
        .map_err(|_| refused())?;
    type Fact = (String, Option<String>, Option<String>, Option<String>);
    let facts = sqlx::query_as::<_, Fact>(READ).fetch_all(&mut *db).await?;
    let mut seen = Vec::with_capacity(facts.len());
    let mut actors = Vec::with_capacity(facts.len());
    let mut labels = Vec::with_capacity(facts.len());
    let mut dates = Vec::with_capacity(facts.len());
    for (id, tag, actor, occurred) in facts {
        seen.push(id);
        let Some((label, keep_actor)) = tag.as_deref().and_then(classify) else {
            continue;
        };
        let at = match occurred.as_deref() {
            Some("-infinity") => continue,
            None | Some("infinity") => now,
            Some(value) => timestamp(value)?.min(now),
        };
        if at <= cutoff {
            continue;
        }
        actors.push(actor.filter(|value| keep_actor && value.parse::<UserId>().is_ok()));
        labels.push(label);
        dates.push(at.to_string());
    }
    if !labels.is_empty()
        && sqlx::query(WRITE)
            .bind(&actors)
            .bind(&labels)
            .bind(&dates)
            .execute(&mut *db)
            .await?
            .rows_affected()
            != labels.len() as u64
    {
        return Err(refused());
    }
    if !seen.is_empty()
        && sqlx::query(ACK)
            .bind(&seen)
            .execute(&mut *db)
            .await?
            .rows_affected()
            != seen.len() as u64
    {
        return Err(refused());
    }
    // Keep UUID receipts while their source is present, even after a clear.
    // Pruning a source cannot leave an unlimited second journal behind.
    sqlx::query("delete from portal_auth_events.orphans where id in(select id from portal_auth_events.orphans limit 1024)")
        .execute(&mut *db).await?;
    tx.commit().await?;
    Ok((seen.len(), labels.len()))
}
