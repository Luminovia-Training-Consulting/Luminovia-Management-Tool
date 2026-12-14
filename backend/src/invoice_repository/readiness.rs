//! Course readiness, teacher confirmations and start coordination.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments,
    canonical::canonical,
    links::{reachable, secure_url},
    parse_uuid_bytes,
    period::{bounded, date, midnight, stamp, utc},
    records::instant,
    training::receipts::{epoch, fingerprint},
};
use jiff::{Timestamp, tz::TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet, HashMap};
// Only internal Rust callers can choose a background projection. Both
// query sets are compile-time literals with independent database grants.
#[derive(Clone, Copy)]
enum Facts {
    Account,
    Alerts,
}
macro_rules! facts_query {
    ($scope:expr, $prefix:literal, $($part:literal),+) => {
        match $scope {
            Facts::Account => concat!($prefix, $("private.", $part),+),
            Facts::Alerts => concat!($prefix, $("portal_alerts.", $part),+),
        }
    };
}
mod checklist;
mod confirmations;
mod meeting;
mod planning;
mod schedule;
mod tasks;
mod teaching;
mod work_edit;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;
super::api_routes::api_routes! {
 READINESS_ROUTES,ReadinessRequest,readiness;
 Instructions(tasks::Instructions),"acknowledge_course_instructions",true,tasks::acknowledge;
 Issue(tasks::Issue),"acknowledge_training_issue",true,tasks::issue;
 Escalate(tasks::Escalate),"escalate_training_issue",true,tasks::escalate;
 SaveTask(work_edit::Save),"save_work_task",true,work_edit::save;
 Readiness(Course),"course_readiness",false,planning::read;
 Planning(Course),"course_start_planning",false,planning::planning;
 Responsibility(planning::Assign),"set_course_start_responsibility",true,planning::assign;
 Platform(meeting::Platform),"set_course_company_platform",true,meeting::platform;
 Link(meeting::Link),"set_course_meeting_link",true,meeting::link;
 Access(confirmations::Access),"set_course_access_prepared",true,confirmations::access;
 Day(confirmations::Day),"mark_course_day_prepared",true,confirmations::day;
 Complete(tasks::Complete),"complete_readiness_task",true,tasks::complete;
 Task(tasks::Task),"save_readiness_task",true,tasks::save;
 Settings(tasks::Settings),"save_readiness_settings",true,tasks::settings;
 Teaching(Empty),"teaching_day",false,teaching::day;
 Preparation(teaching::Preparation),"save_teaching_preparation",true,teaching::prepare;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Course {
    p_course_run_id: Option<String>,
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn decode(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn time(v: &Value) -> Result<Option<Timestamp>> {
    if v.is_null() || v == "" {
        return Ok(None);
    }
    Ok(Some(v.as_str().ok_or(BAD)?.parse().map_err(|_| BAD)?))
}
struct Actor {
    key: String,
    name: String,
    manager: bool,
    lecturer: bool,
    now: Timestamp,
    zone: String,
}
async fn actor(db: &mut PgConnection) -> Result<Actor> {
    let row=sqlx::query("select id::text,display_name,manager,lecturer,now()::text,time_zone from private.start_actor").fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(Actor {
        key: row.try_get(0)?,
        name: row.try_get(1)?,
        manager: row.try_get(2)?,
        lecturer: row.try_get(3)?,
        now: stamp(row.try_get(4)?)?,
        zone: row.try_get(5)?,
    })
}
/// Only the maintenance login can read the single locked background run.
/// Neither its raw facts nor its checklist leave this module.
pub async fn course_start_ready(db: &mut PgConnection, key: &str, now: Timestamp) -> Result<bool> {
    let row=sqlx::query("select organisation_id::text,starts_at::text,ends_at::text,preparation_deadline::text from portal_alerts.target where id=$1::text::uuid")
        .bind(key).fetch_one(&mut *db).await?;
    let course = json!({"id":key,"organisation_id":row.try_get::<Option<&str>,_>(0)?,
        "starts_at":stamp(row.try_get(1)?)?.to_string(),"ends_at":stamp(row.try_get(2)?)?.to_string(),
        "preparation_deadline":row.try_get::<Option<&str>,_>(3)?.map(stamp).transpose()?.map(|t|t.to_string())});
    let background = Actor {
        key: String::new(),
        name: String::new(),
        manager: false,
        lecturer: false,
        now,
        zone: String::new(),
    };
    let view = checklist::snapshot_with(db, &background, &course, true, Facts::Alerts).await?;
    Ok(matches!(
        view["status"].as_str(),
        Some("ready" | "completed")
    ))
}
async fn account(db: &mut PgConnection) -> Result<Actor> {
    sqlx::query("select id from private.start_lock_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    actor(db).await
}
async fn target(db: &mut PgConnection, key: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.start_run',$1,true)")
        .bind(key)
        .execute(db)
        .await?;
    Ok(())
}
async fn audit(db: &mut PgConnection, key: &str, action: &str, details: Value) -> Result<()> {
    sqlx::query("insert into private.start_lock_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)").bind(action).bind(key).bind(details.to_string()).execute(db).await?;
    Ok(())
}
async fn rows(db: &mut PgConnection, sql: &'static str, run: &str) -> Result<Vec<PgRow>> {
    bounded(sqlx::query(sql).bind(run).fetch_all(db).await?)
}
async fn values(db: &mut PgConnection, sql: &'static str, run: &str) -> Result<Vec<Value>> {
    rows(db, sql, run)
        .await?
        .iter()
        .map(|r| decode(r.try_get(0)?))
        .collect()
}
pub(super) async fn save_task_in_transaction(db: &mut PgConnection, args: Value) -> Result<Value> {
    work_edit::save(db, serde_json::from_value(args).map_err(|_| BAD)?).await
}
