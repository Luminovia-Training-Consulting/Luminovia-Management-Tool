//! Course administration and self-service withdrawal within a single run.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, period::stamp,
    records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{HashMap, HashSet};
mod activity;
mod attendance;
mod chat;
mod welcome;

type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const STALE: ReadError = ReadError::Conflict;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 ENROLMENTS_ROUTES,EnrolmentsRequest,enrolments;
 Candidates(attendance::Search),"course_enrolment_candidates",false,attendance::candidates;
 Roster(Course),"course_enrolments",false,attendance::roster;
 Manage(attendance::Change),"manage_course_enrolment",true,attendance::manage;
 Withdraw(Course),"cancel_own_course_enrolment",true,attendance::cancel;
 Window(Course),"course_withdrawal_window",false,attendance::window;
 Welcome(Run),"course_welcome_content",false,welcome::read;
 Publish(welcome::Publish),"publish_course_welcome_content",true,welcome::publish;
 Timeline(Run),"course_timeline",false,activity::timeline;
 Destinations(Run),"course_operation_destinations",false,activity::destinations;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    p_run_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Course {
    p_course_run_id: String,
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
struct Context {
    run: String,
    actor: String,
    internal: bool,
    writable: bool,
    staff: bool,
    manager: bool,
    client: bool,
    learner: bool,
    confirmed: bool,
    premium: bool,
    status: Option<String>,
}
impl Context {
    async fn load(db: &mut PgConnection, run: &str) -> Result<Self> {
        let run = id(run)?;
        sqlx::query("select set_config('luminovia.path_course',$1,true)")
            .bind(&run)
            .execute(&mut *db)
            .await?;
        let r=sqlx::query("select auth.uid()::text as actor,edition,writable,staff,manager,client,learner,confirmed,premium,own_status::text from private.enrol_course")
 .fetch_optional(db).await?.ok_or(DENIED)?;
        Ok(Self {
            run,
            actor: text(&r, "actor")?,
            internal: text(&r, "edition")? == "internal",
            writable: flag(&r, "writable")?,
            staff: flag(&r, "staff")?,
            manager: flag(&r, "manager")?,
            client: flag(&r, "client")?,
            learner: flag(&r, "learner")?,
            confirmed: flag(&r, "confirmed")?,
            premium: flag(&r, "premium")?,
            status: r.try_get("own_status")?,
        })
    }
    fn management(&self) -> Result<()> {
        if self.manager || self.client {
            Ok(())
        } else {
            Err(DENIED)
        }
    }
    fn content(&self) -> Result<()> {
        if self.premium && (self.staff || self.client || self.learner) {
            Ok(())
        } else {
            Err(DENIED)
        }
    }
    async fn lock_access(&self, db: &mut PgConnection) -> Result<()> {
        if !self.writable {
            return Err(DENIED);
        }
        if !self.internal {
            sqlx::query("select singleton from private.path_lock_identity for share")
                .fetch_optional(db)
                .await?
                .ok_or(DENIED)?;
        }
        Ok(())
    }
}
pub(super) async fn import_learner(db: &mut PgConnection, run: &str, number: &str) -> Result<()> {
    let list = attendance::candidates(
        db,
        serde_json::from_value(json!({"p_course_run_id":run,"p_search":number}))
            .map_err(|_| BAD)?,
    )
    .await?;
    let user = list
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .find(|row| row["luminovia_user_id"] == number)
        .and_then(|row| row["user_id"].as_str())
        .ok_or(BAD)?;
    attendance::manage(
        db,
        serde_json::from_value(
            json!({"p_course_run_id":run,"p_user_id":user,"p_status":"enrolled"}),
        )
        .map_err(|_| BAD)?,
    )
    .await?;
    Ok(())
}
