//! Published marks and versioned weighted reviews. Course permissions and the
//! grading inputs are read from one authenticated transaction.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{HashMap, HashSet};
mod command;
mod evidence;
mod exams;
mod marks;
pub(super) mod quiz;
pub(super) mod score;
mod snapshot;
mod weighted;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;
super::api_routes::api_routes! {
 GRADING_ROUTES,GradingRequest,grading;
 Marks(marks::Page),"course_gradebook",false,marks::page;
 History(marks::History),"course_gradebook_history",false,marks::history;
 Export(marks::Course),"course_gradebook_export",false,marks::export;
 Exam(exams::Page),"course_text_exam_grade_export",false,exams::export;
 Weighted(weighted::Page),"course_weighted_gradebook",false,weighted::page;
 Command(command::Request),"course_weighted_gradebook_command",true,command::execute;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text(r: &PgRow, key: &str) -> Result<String> {
    Ok(r.try_get(key)?)
}
fn optional(r: &PgRow, key: &str) -> Result<Option<String>> {
    Ok(r.try_get(key)?)
}
fn int(r: &PgRow, key: &str) -> Result<i32> {
    Ok(r.try_get(key)?)
}
fn flag(r: &PgRow, key: &str) -> Result<bool> {
    Ok(r.try_get(key)?)
}
fn time(r: &PgRow, key: &str) -> Result<String> {
    instant(&text(r, key)?)
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn array(value: &Value) -> Result<&[Value]> {
    value.as_array().map(Vec::as_slice).ok_or(INVALID)
}
struct Context {
    run: String,
    actor: String,
    staff: bool,
    manage: bool,
    internal: bool,
}
impl Context {
    async fn load(db: &mut PgConnection, run: &str) -> Result<Self> {
        let run = id(run)?;
        sqlx::query("select set_config('luminovia.path_course',$1,true)")
            .bind(&run)
            .execute(&mut *db)
            .await?;
        let (actor, staff, writable, edition): (String, bool, bool, String) = sqlx::query_as(
            "select auth.uid()::text,assessor,writable,edition from private.paths_skills",
        )
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
        Ok(Self {
            run,
            actor,
            staff,
            manage: staff && writable,
            internal: edition == "internal",
        })
    }
    async fn subject(&self, db: &mut PgConnection, user: &str) -> Result<()> {
        if !self.staff && user != self.actor {
            return Err(DENIED);
        }
        sqlx::query("select set_config('luminovia.path_person',$1,true)")
            .bind(user)
            .execute(&mut *db)
            .await?;
        sqlx::query("select user_id from private.grading_subject")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
        Ok(())
    }
}
