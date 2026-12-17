//! Class attendance, lesson signatures and preparation confirmations.
//! Scope is bound to the transaction, including each imported subject.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments,
    period::{Cursor, stamp, utc},
};
use crate::identifiers::parse_uuid_bytes;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod dao;
pub use dao::mark_signature;
mod lessons;
mod marks;
pub(super) use marks::AttendanceSnapshot;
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
    local_context!(db,
        "att_run" => run,
        "att_session" => session,
    )
    .await?;
    Ok(())
}
async fn advisory(db: &mut PgConnection, key: &str) -> Result<()> {
    crate::invoice_repository::context_dao::Lock::key(key)
        .acquire(db)
        .await?;
    Ok(())
}
async fn profile(db: &mut PgConnection) -> Result<(String, String)> {
    crate::invoice_repository::projection_dao::att_lock_actor()
        .record_optional(db)
        .await?
        .ok_or(DENIED)
}
async fn lms(db: &mut PgConnection) -> Result<()> {
    crate::invoice_repository::row_dao::att_lock_platform()
        .optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
async fn audit(db: &mut PgConnection, action: &str, key: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::ATT_LOCK_EVENTS
        .record(db, action, key, &details)
        .await?;
    Ok(())
}
