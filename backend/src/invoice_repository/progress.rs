//! Course completion, progress statistics and reviewed course closeout.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, period::Cursor,
    training::receipts::fingerprint,
};
use crate::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod closeout;
mod policy;
mod statistics;
pub(super) mod status;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
 PROGRESS_ROUTES,ProgressRequest,progress;
 Closeout(closeout::Key),"course_closeout",false,closeout::read;
 Followups(closeout::Page),"course_closeout_followups",false,closeout::followups;
 Confirm(closeout::Confirm),"confirm_course_closeout",true,closeout::confirm;
 Policy(policy::Key),"course_completion_policy",false,policy::read;
 Change(policy::Change),"course_completion_policy_action",true,policy::change;
 Status(status::Key),"course_completion_status",false,status::read;
 Statistics(statistics::Page),"course_statistics",false,statistics::read;
 Filtered(statistics::Filter),"course_statistics_with_attendance_filter",false,statistics::filtered;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
// The completion view and policy editor share this closed field list.
macro_rules! policy_fields {
    ($head:literal,$tail:literal)=>{concat!($head," p.version,p.attendance_percent,p.assignment_id::text,p.competency_pin,
    p.competency_id::text,p.minimum_level_id::text,p.lecturer_verification,p.target_at::text,p.created_at::text ",$tail)};
}
use policy_fields;
fn policy_record(row: &PgRow) -> Result<Value> {
    use super::records::instant;
    let Some(version) = row.try_get::<Option<i32>, _>("version")? else {
        return Ok(Value::Null);
    };
    Ok(
        json!({"version":version,"attendance_percent":row.try_get::<i32,_>("attendance_percent")?,
    "assignment_id":row.try_get::<Option<&str>,_>("assignment_id")?,
    "competency_pin":row.try_get::<Option<i32>,_>("competency_pin")?,
    "competency_id":row.try_get::<Option<&str>,_>("competency_id")?,
    "minimum_level_id":row.try_get::<Option<&str>,_>("minimum_level_id")?,
    "lecturer_verification":row.try_get::<bool,_>("lecturer_verification")?,
    "target_at":row.try_get::<Option<&str>,_>("target_at")?.map(instant).transpose()?,
    "created_at":instant(text(row,"created_at")?)?}),
    )
}
async fn context(db: &mut PgConnection, run: &str, user: Option<&str>) -> Result<PgRow> {
    let scope = match user {
        Some(user) => sqlx::query("select set_config('luminovia.progress_run',$1,true),set_config('luminovia.progress_user',$2,true)").bind(run).bind(user),
        None => sqlx::query("select set_config('luminovia.progress_run',$1,true),set_config('luminovia.progress_user',auth.uid()::text,true)").bind(run),
    };
    scope.execute(&mut *db).await?;
    sqlx::query("select actor::text,manager,teacher,premium,internal,writable,jobs,staff,title,time_zone,locale from private.progress_context")
 .fetch_optional(db).await?.ok_or(DENIED)
}
async fn lock(db: &mut PgConnection, internal: bool, confirm: bool) -> Result<()> {
    if !internal {
        sqlx::query("select singleton from private.progress_lock_install for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    if confirm {
        sqlx::query("select id from private.progress_lock_actor for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.progress_lock_run for no key update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if internal {
        sqlx::query("select singleton from private.progress_lock_platform for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.progress_lock_company for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if internal {
        sqlx::query("select organisation_id from private.progress_lock_premium for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    if !confirm {
        sqlx::query("select id from private.progress_lock_auth for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select id from private.progress_lock_actor for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select role from private.progress_lock_roles order by role for share")
            .fetch_all(&mut *db)
            .await?;
        sqlx::query("select user_id from private.progress_lock_client for share")
            .fetch_all(db)
            .await?;
    }
    Ok(())
}
pub(super) async fn completion_status(db: &mut PgConnection, run: &str) -> Result<Value> {
    status::read(
        db,
        serde_json::from_value(json!({"p_run_id":run})).map_err(|_| INVALID)?,
    )
    .await
}
