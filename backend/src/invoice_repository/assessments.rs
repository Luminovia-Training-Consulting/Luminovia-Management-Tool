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
pub(super) mod exam;
mod grade;
pub(super) mod layout;
mod quiz;
mod written;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

pub(super) const OWN_TIME: &str =
    "select revision,extra_minutes from private.assessment_own_allowances";
// Reserve, poll and submit use the same half-open interval. A missing
// schedule stays invisible to polling and is denied for writes.
pub(super) async fn submission_window(
    db: &mut PgConnection,
) -> Result<Option<std::ops::Range<Timestamp>>> {
    let times:Option<(String,String,bool,bool)>=sqlx::query_as(
        "select starts_at::text,ends_at::text,required,published_at is not null from private.assessment_clock")
        .fetch_optional(&mut *db).await?;
    let Some((start, end, true, false)) = times else {
        return Ok(None);
    };
    let minutes = super::exams::current_allowance(db, OWN_TIME).await?.1;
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
    sqlx::query("select set_config('luminovia.quiz_draft_effect',$1,true),
     set_config('luminovia.quiz_effect_run',$2,true),set_config('luminovia.quiz_effect_version',$3,true),
     set_config('luminovia.quiz_effect_request',$4,true)")
        .bind(if request.is_some() { "accepted-v1" } else { "superseded-v1" })
        .bind(run).bind(version.to_string()).bind(request.unwrap_or_default())
        .execute(db).await?;
    Ok(())
}

pub(super) async fn clear_superseded_quiz_drafts(db: &mut PgConnection) -> Result<()> {
    sqlx::query("delete from private.learning_effect_superseded_quiz_drafts")
        .execute(db)
        .await?;
    Ok(())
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
    sqlx::query("select set_config('luminovia.materials_run',$1,true)")
        .bind(&run)
        .execute(&mut *db)
        .await?;
    let r=sqlx::query("select auth.uid()::text as actor,edition,staff,manager,learner,writable from private.assessment_course")
 .fetch_optional(db).await?.ok_or(DENIED)?;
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
        sqlx::query("select singleton from private.assess_lock_installation for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    } else if staff {
        sqlx::query("select id from private.assess_lock_jobs order by id for share")
            .execute(&mut *db)
            .await?;
    }
    sqlx::query("select id from private.assess_lock_run for no key update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if a.internal {
        sqlx::query("select enabled from private.assess_lock_platform for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.assess_lock_company for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if a.internal {
        sqlx::query("select organisation_id from private.assess_lock_premium for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.assess_lock_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select user_id from private.assess_lock_roles order by role for share")
        .execute(&mut *db)
        .await?;
    if staff {
        if !a.internal {
            sqlx::query("select id from private.assess_lock_jobs order by id for share")
                .execute(&mut *db)
                .await?;
        }
        let claims = sqlx::query("select id from private.assess_lock_claims order by id for share")
            .fetch_all(&mut *db)
            .await?;
        if !a.manager && claims.is_empty() {
            return Err(DENIED);
        }
    } else {
        sqlx::query("select user_id from private.assess_lock_learners for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select user_id from private.assess_lock_enrolled for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    access(db, run).await
}
async fn audit(db: &mut PgConnection, resource: &str, action: &str, details: Value) -> Result<()> {
    sqlx::query(crate::admin_activity::ASSESS_LOCK_AUDIT)
        .bind(action)
        .bind(resource)
        .bind(details.to_string())
        .execute(db)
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
    let rows=sqlx::query("select id::text,created_at::text,body,answer,version::int from private.assessment_questions q
 where ($1::text is null or q.id=$1::text::uuid) and ($2::text is null or (q.created_at,q.id)<($2::text::timestamptz,$3::text::uuid))
 order by q.created_at desc,q.id desc limit 51").bind(p.p_question_id.as_deref().map(id).transpose()?).bind(at)
 .bind(p.p_after_id.as_deref().map(id).transpose()?).fetch_all(db).await?;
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
#[serde(deny_unknown_fields)]
struct Submission {
    p_run_id: String,
    p_version_id: String,
}
async fn submit(db: &mut PgConnection, p: Submission) -> Result<Value> {
    let a = lock(db, &p.p_run_id, false).await?;
    let key = id(&p.p_version_id)?;
    let saved:Option<(String,String)>=sqlx::query_as("select submitted_version_id::text,submitted_at::text from private.assess_exam_results where submitted_at is not null")
 .fetch_optional(&mut *db).await?;
    if let Some((version, at)) = saved {
        if version != key {
            return Err(CONFLICT);
        }
        return Ok(json!(instant(&at)?));
    }
    sqlx::query("select id from private.assess_lock_account for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query(
        "select user_id from private.assess_lock_enrolled where status='enrolled' for share",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let window = submission_window(db).await?.ok_or(DENIED)?;
    if !window.contains(&Timestamp::now())
        || !super::exam_papers::Scope::Submission
            .available(db, &a.run)
            .await?
    {
        return Err(DENIED);
    }
    sqlx::query("select id from private.assess_exam_doc where id in(select document_id from private.assessment_upload where id=$1::text::uuid) for share")
 .bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    sqlx::query("select id from private.assess_exam_file where id=$1::text::uuid for share")
        .bind(&key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let at = jiff::Timestamp::now();
    if !window.contains(&at) {
        return Err(DENIED);
    }
    sqlx::query("insert into private.assess_exam_results(run_id,participant_id,submitted_version_id,submitted_at)
 values($1::text::uuid,auth.uid(),$2::text::uuid,$3::text::timestamptz)").bind(&a.run).bind(key).bind(utc(at)).execute(&mut *db).await?;
    audit(db, &a.run, "course_exam.submitted", json!({})).await?;
    Ok(json!(utc(at)))
}
