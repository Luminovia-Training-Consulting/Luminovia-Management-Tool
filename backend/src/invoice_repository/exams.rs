//! Timed PDF exams. The course and the authenticated actor are pinned for
//! the whole transaction. Publishing and grading use the same roster.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments,
    period::{stamp, utc},
    records::instant,
};
use crate::identifiers::parse_uuid_bytes;
use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod grades;
mod papers;
mod schedule;
mod state;
pub(super) mod window;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
 EXAMS_ROUTES,ExamsRequest,exams;
 State(state::Request),"course_exam_state",false,state::read;
 Results(state::Results),"published_course_exam_results",false,state::results;
 Without(schedule::Without),"confirm_course_without_exam",true,schedule::without;
 Extra(schedule::Extra),"set_course_exam_extra_time",true,schedule::extra;
 Schedule(schedule::Save),"save_course_exam_schedule",true,schedule::save;
 Grades(grades::Save),"save_course_exam_grades",true,grades::save;
 Import(grades::Import),"import_course_exam_grades",true,grades::import;
 Remove(papers::Remove),"remove_course_exam_pdf",true,papers::remove;
 Share(papers::Share),"share_course_exam_pdf",true,papers::share;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
// Missing settings mean no examination obligation and no time allowance.
// Keep permission checks strict when a required scope field is absent.
fn exam_setting(r: &PgRow, key: &str) -> Result<bool> {
    Ok(r.try_get::<Option<bool>, _>(key)?.unwrap_or(false))
}
fn flag(r: &PgRow, k: &str) -> Result<bool> {
    Ok(r.try_get(k)?)
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
pub(super) fn extend(at: Timestamp, minutes: i32) -> Result<Timestamp> {
    at.checked_add(SignedDuration::from_secs(i64::from(minutes) * 60))
        .map_err(|_| INVALID)
}
pub(super) const OWN: &str = "select revision,extra_minutes from private.timed_own_versions";
pub(super) const ROSTER: &str = "select participant_id::text,revision,extra_minutes,manager,enrolled from private.timed_allowance_versions";

// A newer zero-minute allowance revokes the previous extension.
pub(super) async fn current_allowance(
    db: &mut PgConnection,
    query: &'static str,
) -> Result<(i32, i32)> {
    let mut rows = sqlx::query_as::<_, (i32, i32)>(query).fetch(db);
    let mut current = (0, 0);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        current = current.max(row?);
    }
    Ok(current)
}

#[derive(Default)]
struct Allowances {
    visible: std::collections::HashMap<String, (i32, i32)>,
    maximum: i32,
}
async fn allowances(db: &mut PgConnection) -> Result<Allowances> {
    let mut rows = sqlx::query_as::<_, (String, i32, i32, bool, bool)>(ROSTER).fetch(db);
    let mut heads = std::collections::HashMap::new();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (id, revision, minutes, manager, enrolled) = row?;
        let head = heads.entry(id).or_insert((0, 0, false));
        if revision > head.0 {
            *head = (revision, minutes, manager && enrolled);
        }
        if heads.len() > super::MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
    }
    let mut result = Allowances::default();
    for (id, (revision, minutes, visible)) in heads {
        result.maximum = result.maximum.max(minutes);
        if visible {
            result.visible.insert(id, (revision, minutes));
        }
    }
    Ok(result)
}
async fn context(db: &mut PgConnection, run: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.timed_run',$1,true)")
        .bind(run)
        .execute(db)
        .await?;
    Ok(())
}
async fn require(db: &mut PgConnection, query: &'static str) -> Result<()> {
    sqlx::query(query).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn actor_locks(db: &mut PgConnection) -> Result<()> {
    require(db, "select id from private.timed_lock_actor for share").await?;
    sqlx::query("select role from private.timed_lock_roles order by role for share")
        .fetch_all(db)
        .await?;
    Ok(())
}
struct Editor {
    internal: bool,
    manager: bool,
    teacher: bool,
}
impl Editor {
    fn grader(&self) -> bool {
        self.manager || self.teacher
    }
}
async fn lock(db: &mut PgConnection, run: &str, paper: bool) -> Result<Editor> {
    context(db, run).await?;
    let (internal, manager, teacher): (bool, bool, bool) =
        sqlx::query_as("select internal,manager,teacher from private.timed_writer")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if !internal {
        require(
            db,
            "select singleton from private.timed_lock_install for share",
        )
        .await?;
        if paper {
            actor_locks(db).await?
        }
    }
    require(
        db,
        "select id from private.timed_lock_run for no key update",
    )
    .await?;
    if internal {
        require(
            db,
            "select singleton from private.timed_lock_platform for share",
        )
        .await?
    }
    require(db, "select id from private.timed_lock_org for share").await?;
    if internal {
        require(
            db,
            "select organisation_id from private.timed_lock_premium for share",
        )
        .await?
    }
    if !paper {
        require(db, "select id from private.timed_lock_auth for share").await?;
        actor_locks(db).await?;
    }
    if !paper || !internal {
        sqlx::query("select user_id from private.timed_lock_client for share")
            .fetch_all(&mut *db)
            .await?;
    }
    Ok(Editor {
        internal,
        manager,
        teacher,
    })
}
async fn audit(
    db: &mut PgConnection,
    key: &str,
    action: &str,
    details: Option<Value>,
) -> Result<()> {
    if let Some(data) = details {
        sqlx::query(crate::admin_activity::TIMED_LOCK_AUDIT)
            .bind(action)
            .bind(key)
            .bind(data.to_string())
            .execute(db)
            .await?;
    } else {
        sqlx::query(crate::admin_activity::TIMED_LOCK_AUDIT_BRIEF)
            .bind(action)
            .bind(key)
            .execute(db)
            .await?;
    }
    Ok(())
}
