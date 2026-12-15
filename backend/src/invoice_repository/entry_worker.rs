//! Dedicated trusted service transactions, outside user RPC dispatch.
//! The caller authenticates the service, accepts only POST with the public
//! schema, and supplies its configured installation independently of the body.
//! Commit successful results (including false). Roll back every error.
use super::{arguments, parse_uuid_bytes, period::stamp};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction};
mod enquiry;
mod login;
pub use enquiry::{receive_website_enquiry, receive_website_form};
pub use login::{reserve_human_login, reserve_human_login_fields};
#[derive(Debug)]
pub enum WorkerError {
    Denied,
    Invalid,
    RateLimit,
    Missing,
    Conflict,
    Unavailable,
}
impl WorkerError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Denied => "42501",
            Self::Invalid => "22023",
            Self::RateLimit => "54000",
            Self::Missing => "P0002",
            Self::Conflict => "40001",
            Self::Unavailable => "08006",
        }
    }
}
impl From<sqlx::Error> for WorkerError {
    fn from(error: sqlx::Error) -> Self {
        match error.as_database_error().and_then(|e| e.code()).as_deref() {
            Some("42501") => Self::Denied,
            Some("22023" | "23514") => Self::Invalid,
            Some("40001" | "40P01" | "23505") => Self::Conflict,
            _ => Self::Unavailable,
        }
    }
}
type Result<T> = std::result::Result<T, WorkerError>;
use WorkerError::{Denied, Invalid, Unavailable};
fn hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
async fn scope(
    db: &mut PgConnection,
    installation: &str,
    op: &'static str,
    target: Option<&str>,
    digest: Option<&str>,
) -> Result<bool> {
    parse_uuid_bytes(installation).map_err(|_| Denied)?;
    if let Some(id) = target {
        parse_uuid_bytes(id).map_err(|_| Invalid)?;
    }
    sqlx::query("select set_config('luminovia.entry_installation',$1,true),set_config('luminovia.entry_op',$2,true),
        set_config('luminovia.entry_target',$3,true),set_config('luminovia.entry_hash',$4,true),
        set_config('TimeZone','UTC',true),set_config('DateStyle','ISO, YMD',true)
        where current_user='service_role' and current_setting('role',true)='service_role'")
        .bind(installation).bind(op).bind(target.unwrap_or_default()).bind(digest.unwrap_or_default())
        .fetch_optional(&mut *db).await?.ok_or(Denied)?;
    sqlx::query_scalar::<_, String>(
        "select edition::text from private.entry_worker_scope where operation=$1",
    )
    .bind(op)
    .fetch_optional(db)
    .await?
    .map(|edition| edition == "internal")
    .ok_or(Denied)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    p_user_id: String,
}
pub async fn human_login_profile_active(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    let p: Profile = arguments(body).ok_or(Invalid)?;
    Ok(Value::Bool(
        human_login_profile_active_user(tx, installation, &p.p_user_id).await?,
    ))
}

/// Typed profile activity query for the native login HTTP adapter.
pub async fn human_login_profile_active_user(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    user_id: &str,
) -> Result<bool> {
    let internal = scope(
        tx,
        installation,
        "human_login_profile_active",
        Some(user_id),
        None,
    )
    .await?;
    let Some(row) =
        sqlx::query("select active,confirmed,has_email from private.entry_worker_active")
            .fetch_optional(&mut **tx)
            .await?
    else {
        return Ok(false);
    };
    Ok(row.try_get("active")?
        && (internal
            || row.try_get::<bool, _>("confirmed")? && row.try_get::<bool, _>("has_email")?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Attempt {
    #[serde(deserialize_with = "Option::deserialize")]
    p_identifier_hash: Option<String>,
}
pub async fn reserve_login_attempt(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    let p: Attempt = arguments(body).ok_or(Invalid)?;
    let digest = p.p_identifier_hash.as_deref().filter(|s| hash(s));
    reserve_login_attempt_hash(tx, installation, digest).await
}

async fn reserve_login_attempt_hash(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    digest: Option<&str>,
) -> Result<Value> {
    scope(tx, installation, "reserve_login_attempt", None, digest).await?;
    let Some(digest) = digest else {
        return Ok(Value::Bool(false));
    };
    let db = &mut **tx;
    // The unique key serializes concurrent first attempts. Existing windows
    // are read under a row lock, shared with the legacy atomic upsert.
    let observed =
        super::period::calendar_precision(jiff::Timestamp::now()).map_err(|_| Unavailable)?;
    let now = super::period::utc(observed);
    let inserted=sqlx::query("insert into private.entry_worker_budget(identifier_hash,window_start,attempts) values($1,$2::text::timestamptz,1) on conflict do nothing")
        .bind(digest).bind(&now).execute(&mut *db).await?;
    if inserted.rows_affected() == 1 {
        return Ok(Value::Bool(true));
    }
    let (start,attempts):(String,i32)=sqlx::query_as("select window_start::text,attempts::int from private.entry_worker_budget where identifier_hash=$1 for update")
        .bind(digest).fetch_optional(&mut *db).await?.ok_or(WorkerError::Conflict)?;
    let elapsed =
        observed.as_nanosecond() - stamp(&start).map_err(|_| Unavailable)?.as_nanosecond();
    let reset = elapsed > 600_000_000_000;
    let next = if reset {
        1
    } else {
        attempts.saturating_add(1).min(11)
    };
    let updated=sqlx::query("update private.entry_worker_budget set window_start=$1::text::timestamptz,attempts=$2 where identifier_hash=$3")
        .bind(if reset{now}else{start}).bind(next).bind(digest).execute(db).await?;
    if updated.rows_affected() != 1 {
        return Err(WorkerError::Conflict);
    }
    Ok(Value::Bool(next <= 10))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AccessMail {
    p_creation_id: String,
    p_requested: bool,
}
pub async fn _record_account_access_mail(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    let p: AccessMail = arguments(body).ok_or(Invalid)?;
    scope(
        tx,
        installation,
        "_record_account_access_mail",
        Some(&p.p_creation_id),
        None,
    )
    .await?;
    let event = if p.p_requested {
        "account.access_mail_requested"
    } else {
        "account.access_mail_failed"
    };
    let result=sqlx::query("insert into private.entry_worker_activity(id,actor_id,action,resource_id,created_at)
        select $4::text::uuid,actor_id,$1,auth_user_id,$3::text::timestamptz from private.entry_worker_creation where id=$2::text::uuid")
        .bind(event).bind(&p.p_creation_id).bind(jiff::Timestamp::now().to_string()).bind(crate::invoice_repository::request_keys::fresh().map_err(|_| WorkerError::Unavailable)?).execute(&mut **tx).await?;
    if result.rows_affected() != 1 {
        return Err(WorkerError::Missing);
    }
    Ok(Value::Null)
}

/// Record account-access email delivery through the fixed private entry socket.
/// The caller controls only the creation ID and outcome; family, operation and
/// socket location are fixed here.
#[cfg(target_os = "linux")]
pub async fn record_creation_mail(
    key: &zeroize::Zeroizing<String>,
    creation_id: &str,
    requested: bool,
) -> std::result::Result<(), &'static str> {
    use crate::worker_ipc::{Client, Error, Family};
    use std::{os::unix::fs::MetadataExt, path::Path, time::Duration};
    use tokio::time::Instant;
    const ERROR: &str = "unavailable account mail receipt";
    parse_uuid_bytes(creation_id).map_err(|_| ERROR)?;
    let dir = Path::new("/run/luminovia-edge/entry");
    let metadata = std::fs::symlink_metadata(dir).map_err(|_| ERROR)?;
    if !metadata.is_dir() || metadata.mode() & 0o027 != 0 {
        return Err(ERROR);
    }
    let path = dir.join("entry.sock");
    let client = Client::new(key, &path, metadata.uid(), Family::Entry).map_err(|_| ERROR)?;
    let args = json!({
        "p_creation_id":creation_id,
        "p_requested":requested
    });
    let started = Instant::now();
    let wait = Duration::from_secs(12);
    client
        .call(
            "_record_account_access_mail",
            &args,
            started,
            started + wait,
            wait,
            |result| result.is_null().then_some(()).ok_or(Error::Reply),
        )
        .await
        .map_err(|_| ERROR)
}
