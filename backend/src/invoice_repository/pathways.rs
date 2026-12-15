//! Learning programmes share one authenticated snapshot and one progression rule.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, HashMap, HashSet};
mod assessments;
mod competency;
mod directory;
mod edit;
mod enrol;
mod frameworks;
mod portfolio;
mod portfolio_write;
mod progress;
mod reports;
mod rules;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
 PATHWAYS_ROUTES,PathwaysRequest,pathways;
 Enrol(enrol::Enrol),"enrol_learning_program",true,enrol::enrol;
 Start(enrol::Start),"start_learning_program_course",true,enrol::start;
 Portfolio(portfolio::Query),"learning_portfolio",false,portfolio::read;
 PortfolioCommand(portfolio_write::Command),"learning_portfolio_command",true,portfolio_write::command;
 Competencies(competency::Query),"course_competencies",false,competency::read;
 CompetencyAction(competency::Command),"course_competency_action",true,competency::write;
 Directory(directory::Query),"learning_programs",false,directory::read;
 Classes(reports::Key),"learning_program_class_progress",false,reports::classes;
 Report(reports::Target),"learning_program_grade_report",false,reports::report;
 Cohort(reports::Page),"learning_program_cohort_grades",false,reports::cohort;
 Save(edit::Save),"save_learning_program",true,edit::save;
 Curriculum(rules::Curriculum),"configure_learning_program_curriculum",true,rules::configure;
 Rule(rules::Rule),"set_learning_program_prerequisite",true,rules::rule;
 Exception(rules::Exception),"set_learning_program_path_exception",true,rules::exception;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text(row: &PgRow, key: &str) -> Result<String> {
    Ok(row.try_get(key)?)
}
fn flag(row: &PgRow, key: &str) -> Result<bool> {
    Ok(row.try_get(key)?)
}
fn optional(row: &PgRow, key: &str) -> Result<Option<String>> {
    Ok(row.try_get(key)?)
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn search(s: &str) -> Result<String> {
    let term = s.trim_matches(' ').to_lowercase();
    if term.chars().count() > 120 {
        return Err(BAD);
    }
    Ok(term)
}
async fn scope(db: &mut PgConnection, program: &str, org: &str, person: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.path_program',$1,true),set_config('luminovia.path_org',$2,true),set_config('luminovia.path_person',$3,true)")
 .bind(program).bind(org).bind(person).execute(db).await?;
    Ok(())
}
async fn actor(db: &mut PgConnection) -> Result<PgRow> {
    sqlx::query("select id::text,display_name,edition,staff,writable from private.paths_actor")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
async fn selected(db: &mut PgConnection) -> Result<PgRow> {
    sqlx::query("select id::text,organisation_id::text,title,description,sequential,version::int,archived_at is not null archived,path_rules::text,name,manager,learner,grades from private.paths_selected").fetch_optional(db).await?.ok_or(DENIED)
}
pub(super) async fn curriculum_snapshot(
    db: &mut PgConnection,
) -> Result<Option<(i32, Option<String>)>> {
    let Some(revision) = super::ordered_rows::number(
        db,
        sqlx::query("select revision::int from private.paths_curricula"),
    )
    .await?
    else {
        return Ok(None);
    };
    let body = sqlx::query_scalar(
        "select curriculum::text from private.paths_curricula where revision=$1",
    )
    .bind(revision)
    .fetch_one(db)
    .await?;
    Ok(Some((revision, body)))
}
async fn curriculum(db: &mut PgConnection) -> Result<Value> {
    let row = curriculum_snapshot(db).await?;
    if let Some((revision, Some(body))) = row {
        let mut value = parse(&body)?;
        value
            .as_object_mut()
            .ok_or(INVALID)?
            .insert("revision".into(), json!(revision));
        return Ok(value);
    }
    Ok(Value::Null)
}
async fn has_members(db: &mut PgConnection) -> Result<bool> {
    Ok(
        sqlx::query_scalar("select exists(select from private.paths_members)")
            .fetch_one(db)
            .await?,
    )
}

fn fields(value: &Value, allowed: &[&str]) -> Result<()> {
    if value
        .as_object()
        .is_none_or(|obj| obj.keys().any(|key| !allowed.contains(&key.as_str())))
    {
        return Err(BAD);
    }
    Ok(())
}
fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key].as_str().ok_or(BAD)
}
fn number(value: &Value, key: &str, min: i32) -> Result<i32> {
    let n = value[key].as_i64().ok_or(BAD)?;
    if !(i64::from(min)..=999999999).contains(&n) {
        return Err(BAD);
    }
    Ok(n as i32)
}
