//! Course calendars and atomic copies. Each command runs in one transaction.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments,
    canonical::canonical,
    parse_uuid_bytes,
    period::{bounded, stamp, utc},
    records::instant,
    training::{delivery_plan, venues},
};
use jiff::{
    Timestamp,
    civil::{Date, Time},
    tz::TimeZone,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
mod calendar;
mod copy;
mod facts;
mod offer;
mod plan;
mod revise;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;
super::api_routes::api_routes! {
 COURSE_SERIES_ROUTES,CourseSeriesRequest,course_series;
 Plan(plan::Input),"plan_course_series",true,plan::plan;
 Revise(revise::Input),"revise_course_series",true,revise::revise;
 Read(revise::Read),"course_series_for_run",false,revise::read;
 Copy(copy::Input),"copy_training_course",true,copy::copy;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text(v: &Value) -> Result<&str> {
    v.as_str().ok_or(BAD)
}
fn decode(s: String) -> Result<Value> {
    serde_json::from_str(&s).map_err(|_| INVALID)
}
fn parse<T: serde::de::DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|_| BAD)
}
fn revision(v: Value) -> String {
    format!("{:x}", Sha256::digest(canonical(&v).as_bytes()))
}
fn valid(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
async fn actor(db: &mut PgConnection, write: bool) -> Result<(bool, bool, bool)> {
    let (manager, internal, active): (bool, bool, bool) =
        sqlx::query_as("select manager,internal,active from private.calendar_actor")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if write {
        if !active {
            return Err(DENIED);
        }
        sqlx::query("select id from private.calendar_profile for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select role from private.calendar_roles order by role for share")
            .execute(db)
            .await?;
    }
    Ok((manager, internal, active))
}
async fn company(db: &mut PgConnection, org: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.series_org',$1,true)")
        .bind(org)
        .execute(&mut *db)
        .await?;
    if !sqlx::query_scalar::<_, bool>("select manager from private.calendar_actor")
        .fetch_one(&mut *db)
        .await?
    {
        sqlx::query("select user_id from private.calendar_membership for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.calendar_company for share")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
async fn lock(db: &mut PgConnection, org: &str) -> Result<()> {
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('course-series-organisation:'||$1::text,0))",
    )
    .bind(org)
    .execute(db)
    .await?;
    Ok(())
}
async fn target(db: &mut PgConnection, run: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.series_target',$1,true)")
        .bind(run)
        .execute(db)
        .await?;
    Ok(())
}
async fn audit(db: &mut PgConnection, run: &str, action: &str, details: Value) -> Result<()> {
    sqlx::query(crate::admin_activity::CALENDAR_LOG)
        .bind(action)
        .bind(run)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(())
}
async fn settings(
    db: &mut PgConnection,
    run: &str,
    contact: Option<&str>,
    defaults: &Value,
    overrides: bool,
) -> Result<()> {
    if let Some(key) = contact {
        sqlx::query(crate::invoice_repository::business_activity::CREATED_CALENDAR_WORKSPACE)
            .bind(run)
            .bind(key)
            .execute(&mut *db)
            .await?;
    }
    if defaults.is_object() {
        sqlx::query("insert into private.calendar_delivery(course_run_id,defaults,overrides_enabled) values($1::text::uuid,$2::text::jsonb,$3)").bind(run).bind(defaults.to_string()).bind(overrides).execute(db).await?;
    }
    Ok(())
}
// Calendar commands can create 12 runs of 60 sessions. Keep each batch
// inside its single authorized target and journal every inserted session.
// A copy can attach overrides by start time, never by RETURNING order.
async fn insert_slots(
    db: &mut PgConnection,
    run: &str,
    slots: &[calendar::Slot],
) -> Result<Vec<(String, String)>> {
    if slots.is_empty() {
        return Ok(Vec::new());
    }
    let (starts, ends): (Vec<_>, Vec<_>) = slots.iter().map(|&(a, b)| (utc(a), utc(b))).unzip();
    let rows = sqlx::query_as(crate::invoice_repository::business_activity::CREATED_CALENDAR_SLOTS)
        .bind(run)
        .bind(starts)
        .bind(ends)
        .fetch_all(db)
        .await?;
    if rows.len() != slots.len() {
        return Err(CONFLICT);
    }
    Ok(rows)
}
