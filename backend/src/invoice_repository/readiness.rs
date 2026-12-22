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
// query sets use fixed schemas with independent database grants.
#[derive(Clone, Copy, Hash, Eq, PartialEq)]
enum Facts {
    Account,
    Alerts,
}
use super::activity_dao;
mod read_dao;
use read_dao::Source;
mod batch;
use batch::Batch;
mod checklist;
mod confirmations;
mod facts;
pub(crate) mod meeting;
pub(crate) mod planning;
mod schedule;

pub(super) async fn confirmation_receipt(
    db: &mut PgConnection,
    run: &str,
) -> Result<(String, String)> {
    let receipt = schedule::receipt(&mut Batch::single(db), run, Facts::Account)
        .await?
        .ok_or(BAD)?;
    Ok((receipt.schedule, receipt.staffing))
}

pub(crate) mod tasks;
pub(crate) mod teaching;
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
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ReadinessEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ReadinessCourseInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Course {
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
    let (key, name, manager, lecturer, zone) = read_dao::actor(db).await?;
    Ok(Actor {
        key,
        name,
        manager,
        lecturer,
        zone,
        now: Timestamp::now(),
    })
}
/// One decision for the dashboard, the editable checklist and the alert worker.
pub(super) struct ExamDecision {
    state: &'static str,
    version: i32,
}
impl ExamDecision {
    pub(super) fn read(row: &PgRow, paper: bool) -> Result<Self> {
        let required: Option<bool> = row.try_get("required")?;
        let decision: Option<i32> = row.try_get("without_exam_version")?;
        let version: Option<i32> = row.try_get("version")?;
        let state = if crate::invoice_repository::exam_papers::prepared(row, paper)? {
            "prepared"
        } else if required == Some(true) {
            "required"
        } else if decision.is_some() && decision == version {
            "none"
        } else {
            "undecided"
        };
        Ok(Self {
            state,
            version: version.unwrap_or_default(),
        })
    }

    pub(super) fn ready(&self) -> bool {
        matches!(self.state, "prepared" | "none")
    }

    fn view(&self, can_confirm: bool) -> Value {
        json!({"state":self.state,"version":self.version,"can_confirm_none":can_confirm && self.state=="undecided"})
    }
}

/// Only the maintenance login can read the single locked background run.
/// Neither its raw facts nor its checklist leave this module.
pub async fn course_start_ready(db: &mut PgConnection, key: &str, now: Timestamp) -> Result<bool> {
    // All three projections are scoped to the same locked target. Missing
    // fingerprints cannot match a schedule, so skip the expensive team reads.
    let row = read_dao::alert(db, key).await?;
    let paper = super::exam_papers::Scope::Alert.available(db, key).await?;
    let exam = ExamDecision::read(&row, paper)?;
    let settings = facts::settings(&row, Facts::Alerts)?;
    if !exam.ready()
        || settings["confirmed_schedule"].is_null()
        || settings["confirmed_staffing"].is_null()
    {
        return Ok(false);
    }
    let end = read_dao::end(db, key).await?.ok_or(INVALID)?;
    let course = json!({"id":key,"organisation_id":row.try_get::<Option<&str>,_>(0)?,
        "starts_at":stamp(row.try_get(1)?)?.to_string(),"ends_at":end.to_string(),
        "preparation_deadline":row.try_get::<Option<&str>,_>(2)?.map(stamp).transpose()?.map(|t|t.to_string())});
    let background = Actor {
        key: String::new(),
        name: String::new(),
        manager: false,
        lecturer: false,
        now,
        zone: String::new(),
    };
    let view = checklist::snapshot_with(
        &mut Batch::single(db),
        &background,
        &course,
        true,
        Some((settings, exam)),
    )
    .await?;
    Ok(matches!(
        view["status"].as_str(),
        Some("ready" | "completed")
    ))
}
async fn account(db: &mut PgConnection) -> Result<Actor> {
    read_dao::lock(db).await?;
    actor(db).await
}
use read_dao::{audit, target};
pub(super) async fn save_task_in_transaction(db: &mut PgConnection, args: Value) -> Result<Value> {
    work_edit::save(db, serde_json::from_value(args).map_err(|_| BAD)?).await
}

type BusinessHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn readiness_business_hooks() -> &'static [BusinessHook] {
    static HOOKS: std::sync::LazyLock<[BusinessHook; 3]> = std::sync::LazyLock::new(|| {
        [
            (
                "private.course_readiness_tasks",
                "id",
                "all",
                tasks::task_signatures(),
            ),
            (
                "private.course_meeting_links",
                "course_run_id",
                "all",
                meeting::signatures(),
            ),
            (
                "private.work_tasks",
                "id",
                "operations_task",
                work_edit::signatures(),
            ),
        ]
    });
    &*HOOKS
}

pub fn readiness_state_statements(table: &str) -> &'static [&'static str] {
    match table {
        "course_start_policies" => planning::signatures(),
        "course_readiness_settings" => tasks::settings_signatures(),
        _ => &[],
    }
}
