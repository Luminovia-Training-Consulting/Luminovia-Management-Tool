//! Class attendance, lesson signatures and preparation confirmations.
//! Scope is bound to the transaction, including each imported subject.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments,
    period::{Cursor, stamp, utc},
    training::receipts::fingerprint,
};
use crate::identifiers::parse_uuid_bytes;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod lessons;
mod marks;
mod readiness;
mod register;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
 ATTENDANCE_ROUTES,AttendanceRequest,attendance;
 Summary(register::Page),"course_attendance_summary",false,register::summary;
 Register(register::Session),"course_session_register",false,register::read;
 History(register::Inspection),"inspect_retained_course_attendance",true,register::inspect;
 Lessons(lessons::List),"course_lesson_log_list",false,lessons::list;
 Lesson(lessons::Detail),"course_lesson_log_detail",false,lessons::detail;
 Sign(lessons::Sign),"sign_course_lesson_log",true,lessons::sign;
 Save(marks::Save),"save_course_session_attendance",true,marks::save;
 Import(marks::Import),"import_course_session_attendance",true,marks::import;
 Confirm(readiness::Confirm),"confirm_course_sessions",true,readiness::confirm;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn bounded(s: &str, min: usize, max: usize) -> Result<&str> {
    let s = s.trim_matches(' ');
    if s.contains('\0') || !(min..=max).contains(&s.chars().count()) {
        return Err(BAD);
    }
    Ok(s)
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn time(s: &str) -> Result<Timestamp> {
    let at = s.parse::<Timestamp>().map_err(|_| BAD)?;
    Timestamp::from_microsecond(at.as_microsecond()).map_err(|_| BAD)
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
async fn context(db: &mut PgConnection, run: &str, session: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.att_run',$1,true),set_config('luminovia.att_session',$2,true)")
 .bind(run).bind(session).execute(db).await?;
    Ok(())
}
async fn advisory(db: &mut PgConnection, key: &str) -> Result<()> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(key)
        .execute(db)
        .await?;
    Ok(())
}
async fn profile(db: &mut PgConnection) -> Result<(String, String)> {
    Ok(
        sqlx::query_as("select id::text,display_name from private.att_lock_actor for share")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?,
    )
}
async fn lms(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select singleton from private.att_lock_platform for share")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
async fn audit(db: &mut PgConnection, action: &str, key: &str, details: Value) -> Result<()> {
    sqlx::query(
        "insert into private.att_lock_events(actor_id,action,resource_id,details)
 values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    )
    .bind(action)
    .bind(key)
    .bind(details.to_string())
    .execute(db)
    .await?;
    Ok(())
}
