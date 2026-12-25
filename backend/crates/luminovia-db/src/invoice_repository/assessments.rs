use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments,
    canonical::canonical,
    parse_uuid_bytes,
    period::{bounded, stamp, utc},
    records::instant,
};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeSet;
pub(super) mod bank;
mod dao;
pub(crate) mod exam;
mod grade;
pub(super) mod layout {
    //! The assessment reader only sees redacted one-based ordinals. The same
    //! persisted zero-based draw governs display, draft validation and scoring.
    use super::{INVALID, Result};

    pub(in crate::invoice_repository) const MAX_QUESTIONS: usize = 20;
    pub(super) const MAX_OPTIONS: usize = 6;

    pub(super) fn counts(shape: impl IntoIterator<Item = (i64, Option<i64>)>) -> Result<Vec<i32>> {
        let mut result = Vec::new();
        for (question, choice) in shape {
            let current = result.len() as i64;
            if question == current + 1 && result.len() < MAX_QUESTIONS {
                result.push(0_i32);
            } else if question != current {
                return Err(INVALID);
            }
            let count = result.last_mut().ok_or(INVALID)?;
            if choice != Some(i64::from(*count) + 1) || *count >= MAX_OPTIONS as i32 {
                return Err(INVALID);
            }
            *count += 1;
        }
        if result.is_empty() || result.iter().any(|n| *n < 2) {
            return Err(INVALID);
        }
        Ok(result)
    }

    pub(in crate::invoice_repository) fn selection(
        positions: &[i32],
        expected: i32,
        available: usize,
    ) -> Result<Vec<usize>> {
        if !(1..=MAX_QUESTIONS).contains(&available)
            || positions.is_empty()
            || positions.len() >= available
            || usize::try_from(expected).ok() != Some(positions.len())
        {
            return Err(INVALID);
        }
        let mut seen = [false; MAX_QUESTIONS];
        positions
            .iter()
            .map(|n| {
                let i = usize::try_from(*n).map_err(|_| INVALID)?;
                if i >= available || std::mem::replace(&mut seen[i], true) {
                    return Err(INVALID);
                }
                Ok(i)
            })
            .collect()
    }
}
pub(crate) mod quiz;
pub(super) use quiz::quiz_slot_signatures;
mod wire_read_dao;
pub(crate) mod written;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

// Reserve, poll and submit use the same half-open interval. A missing
// schedule stays invisible to polling and is denied for writes.
pub(super) async fn submission_window(
    db: &mut PgConnection,
) -> Result<Option<std::ops::Range<Timestamp>>> {
    let times: Option<(String, String, bool, bool)> =
        crate::invoice_repository::projection_dao::assessment_clock()
            .record_optional(&mut *db)
            .await?;
    let Some((start, end, true, false)) = times else {
        return Ok(None);
    };
    let minutes = super::exams::current_allowance(db, super::exams::dao::Allowance::Text)
        .await?
        .1;
    if !(0..=480).contains(&minutes) {
        return Err(DENIED);
    }
    Ok(Some(
        stamp(&start)?..super::exams::extend(stamp(&end)?, minutes)?,
    ))
}

super::api_routes::api_routes! {
 ASSESSMENTS_ROUTES,AssessmentsRequest,assessments;
 Questions(Questions),"course_questions",false,questions;
 Bank(bank::Search),"course_question_bank",false,bank::search;
 Change(bank::Change),"course_question_bank_action",true,bank::apply;
 Draw(quiz::Draw),"start_course_quiz_pool",true,quiz::start;
 Draft(quiz::Draft),"save_course_quiz_draft",true,quiz::draft;
 Submit(Submission),"submit_course_exam",true,submit;
 Read(exam::Read),"course_text_exam",false,exam::read;
 Write(written::Change),"course_text_exam_action",true,written::apply;
}
// Arm only the immediately following, already-authorized revision or attempt
// insert. The offline trigger guard also matches the route and inserted row.
pub(super) async fn arm_quiz_draft_cleanup(
    db: &mut PgConnection,
    run: &str,
    version: i32,
    request: Option<&str>,
) -> Result<()> {
    local_context!(db,
        "quiz_draft_effect" => if request.is_some() { "accepted-v1" } else { "superseded-v1" },
        "quiz_effect_run" => run,
        "quiz_effect_version" => version.to_string(),
        "quiz_effect_request" => request.unwrap_or_default(),
    )
    .await?;
    Ok(())
}

pub(super) async fn clear_superseded_quiz_drafts(db: &mut PgConnection) -> Result<()> {
    dao::clear(db).await
}

fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn decode(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn check(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(BAD)
}
fn keys(v: &Value, allowed: &[&str]) -> Result<()> {
    check(
        v.as_object()
            .is_some_and(|o| o.keys().all(|k| allowed.contains(&k.as_str()))),
    )
}
fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().filter(|s| !s.contains('\0')).ok_or(BAD)
}
fn trim(s: &str, max: usize) -> Result<&str> {
    let s = s.trim_matches(' ');
    check(!s.contains('\0') && (1..=max).contains(&s.chars().count()))?;
    Ok(s)
}
fn number(v: &Value, min: i32, max: i32) -> Result<i32> {
    v.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| (min..=max).contains(n))
        .ok_or(BAD)
}
fn deadline(base: Timestamp, minutes: i32) -> Result<Timestamp> {
    Timestamp::from_microsecond(base.as_microsecond() + i64::from(minutes) * 60000000)
        .map_err(|_| INVALID)
}
pub(super) struct Access {
    run: String,
    actor: String,
    internal: bool,
    staff: bool,
    manager: bool,
    learner: bool,
    writable: bool,
}
async fn access(db: &mut PgConnection, run: &str) -> Result<Access> {
    let run = id(run)?;
    local_context!(&mut *db, "materials_run" => &run).await?;
    let r = dao::course(db).await?.ok_or(DENIED)?;
    Ok(Access {
        run,
        actor: r.try_get("actor")?,
        internal: r.try_get::<&str, _>("edition")? == "internal",
        staff: r.try_get("staff")?,
        manager: r.try_get("manager")?,
        learner: r.try_get("learner")?,
        writable: r.try_get("writable")?,
    })
}
pub(super) async fn lock(db: &mut PgConnection, run: &str, staff: bool) -> Result<Access> {
    let a = access(db, run).await?;
    if !a.writable || if staff { !a.staff } else { !a.learner } {
        return Err(DENIED);
    }
    if !a.internal {
        crate::invoice_repository::row_dao::assess_lock_installation()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    } else if staff {
        crate::invoice_repository::row_dao::assess_lock_jobs()
            .drain(&mut *db)
            .await?;
    }
    crate::invoice_repository::row_dao::assess_lock_run()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if a.internal {
        crate::invoice_repository::row_dao::assess_lock_platform()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    crate::invoice_repository::row_dao::assess_lock_company()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if a.internal {
        crate::invoice_repository::row_dao::assess_lock_premium()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    crate::invoice_repository::row_dao::assess_lock_profile()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::assess_lock_roles()
        .drain(&mut *db)
        .await?;
    if staff {
        if !a.internal {
            crate::invoice_repository::row_dao::assess_lock_jobs()
                .drain(&mut *db)
                .await?;
        }
        let claims = crate::invoice_repository::row_dao::assess_lock_claims()
            .all(&mut *db)
            .await?;
        if !a.manager && claims.is_empty() {
            return Err(DENIED);
        }
    } else {
        crate::invoice_repository::row_dao::assess_lock_learners()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        crate::invoice_repository::row_dao::assess_lock_enrolled()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    access(db, run).await
}
async fn audit(db: &mut PgConnection, resource: &str, action: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::ASSESS_LOCK_AUDIT
        .record(db, action, resource, &details)
        .await?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Questions {
    p_run_id: String,
    p_after_at: Option<String>,
    p_after_id: Option<String>,
    p_question_id: Option<String>,
}
async fn questions(db: &mut PgConnection, p: Questions) -> Result<Value> {
    let a = access(db, &p.p_run_id).await?;
    if !a.internal {
        return Err(DENIED);
    }
    check(
        p.p_after_at.is_some() == p.p_after_id.is_some()
            && (p.p_after_at.is_none() || p.p_question_id.is_none()),
    )?;
    let at = p
        .p_after_at
        .map(|s| s.parse::<Timestamp>().map(utc).map_err(|_| BAD))
        .transpose()?;
    let rows = dao::questions(
        db,
        p.p_question_id.as_deref().map(id).transpose()?,
        at.zip(p.p_after_id.as_deref().map(id).transpose()?),
    )
    .await?;
    let mut items = Vec::new();
    for r in rows.iter().take(50) {
        items.push(json!({"id":r.try_get::<&str,_>("id")?,"created_at":instant(r.try_get("created_at")?)?,"body":r.try_get::<&str,_>("body")?,
 "answer":r.try_get::<Option<&str>,_>("answer")?,"version":r.try_get::<i32,_>("version")?}));
    }
    let next =
        (rows.len() > 50).then(|| json!({"at":items[49]["created_at"],"id":items[49]["id"]}));
    Ok(json!({"can_answer":a.staff,"items":items,"next_cursor":next}))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SubmitCourseExamInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Submission {
    p_run_id: String,
    p_version_id: String,
}
async fn submit(db: &mut PgConnection, p: Submission) -> Result<Value> {
    let a = lock(db, &p.p_run_id, false).await?;
    let key = id(&p.p_version_id)?;
    let saved = wire_read_dao::submitted(db).await?;
    if let Some((version, at)) = saved {
        if version != key {
            return Err(CONFLICT);
        }
        return Ok(json!(instant(&at)?));
    }
    crate::invoice_repository::row_dao::assess_lock_account()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    wire_read_dao::enrolled(db).await?.ok_or(DENIED)?;
    let window = submission_window(db).await?.ok_or(DENIED)?;
    if !window.contains(&Timestamp::now())
        || !super::exam_papers::Scope::Submission
            .available(db, &a.run)
            .await?
    {
        return Err(DENIED);
    }
    if !dao::document(db, &key).await? {
        return Err(DENIED);
    }
    crate::invoice_repository::row_dao::assess_exam_file(&key)
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let at = jiff::Timestamp::now();
    if !window.contains(&at) {
        return Err(DENIED);
    }
    crate::invoice_repository::insert_dao::assess_exam_results(&mut *db, &a.run, &key, &utc(at))
        .await?;
    audit(db, &a.run, "course_exam.submitted", json!({})).await?;
    Ok(json!(utc(at)))
}
