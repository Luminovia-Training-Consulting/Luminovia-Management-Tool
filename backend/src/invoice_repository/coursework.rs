//! Coursework facts and serialized commands. The same run and viewer apply
//! throughout each request, including review imports and anonymous feedback.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, parse_uuid_bytes,
    period::{bounded, stamp, utc},
    records::instant,
};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet};
mod actions;
mod assignments;
mod moderation;
mod peer;
mod reviews;
mod submissions;
mod teams;

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const BAD: ReadError = ReadError::BadRequest;
const STALE: ReadError = ReadError::Conflict;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

super::api_routes::api_routes! {
 COURSEWORK_ROUTES,CourseworkRequest,coursework;
 Assignments(assignments::Read),"course_assignments",false,assignments::read;
 Action(actions::Input),"course_assignment_action",true,actions::execute;
 Submissions(submissions::Read),"course_submissions",false,submissions::read;
 Withdraw(submissions::Withdraw),"withdraw_course_submission",true,submissions::withdraw;
 Enable(submissions::Settings),"set_course_submissions",true,submissions::set;
 Peer(peer::Read),"course_peer_feedback",false,peer::read;
 Feedback(moderation::Input),"course_peer_feedback_action",true,moderation::execute;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn optional<'a>(r: &'a PgRow, k: &str) -> Result<Option<&'a str>> {
    Ok(r.try_get(k)?)
}
fn n(r: &PgRow, k: &str) -> Result<i32> {
    Ok(r.try_get(k)?)
}
fn flag(r: &PgRow, k: &str) -> Result<bool> {
    Ok(r.try_get::<Option<bool>, _>(k)? == Some(true))
}
fn data(r: &PgRow, k: &str) -> Result<Value> {
    optional(r, k)?
        .map(|s| serde_json::from_str(s).map_err(|_| INVALID))
        .transpose()
        .map(|x| x.unwrap_or(Value::Null))
}
fn fields(v: &Value, keys: &[&str]) -> Result<()> {
    if v.as_object()
        .ok_or(BAD)?
        .keys()
        .all(|k| keys.contains(&k.as_str()))
    {
        Ok(())
    } else {
        Err(BAD)
    }
}
fn value_id(v: &Value, key: &str) -> Result<String> {
    id(v[key].as_str().ok_or(BAD)?)
}
fn string<'a>(v: &'a Value, key: &str, min: usize, max: usize) -> Result<&'a str> {
    let s = v[key].as_str().ok_or(BAD)?.trim_matches(' ');
    if s.contains('\0') || !(min..=max).contains(&s.chars().count()) {
        return Err(BAD);
    }
    Ok(s)
}
fn number(v: &Value, min: i32, max: i32) -> Result<i32> {
    v.as_i64()
        .and_then(|i| i32::try_from(i).ok())
        .filter(|i| (min..=max).contains(i))
        .ok_or(BAD)
}
fn scores(rubric: &Value, scores: &Value) -> Result<()> {
    let criteria = rubric.as_array().ok_or(INVALID)?;
    let scores = scores.as_array().ok_or(BAD)?;
    if criteria.len() != scores.len() {
        return Err(BAD);
    }
    for (criterion, score) in criteria.iter().zip(scores) {
        if !criterion["levels"]
            .as_array()
            .ok_or(INVALID)?
            .iter()
            .any(|l| l["points"] == *score)
        {
            return Err(BAD);
        }
    }
    Ok(())
}
async fn setting(db: &mut PgConnection, k: &str, value: &str) -> Result<()> {
    sqlx::query("select set_config($1,$2,true)")
        .bind(format!("luminovia.work_{k}"))
        .bind(value)
        .execute(db)
        .await?;
    Ok(())
}
async fn require(db: &mut PgConnection, q: &'static str) -> Result<()> {
    sqlx::query(q).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn audit(
    db: &mut PgConnection,
    action: &str,
    key: &str,
    details: Option<Value>,
) -> Result<()> {
    let query = if let Some(d) = details {
        sqlx::query("insert into private.cw_lock_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)")
        .bind(action).bind(key).bind(d.to_string())
    } else {
        sqlx::query("insert into private.cw_lock_audit(actor_id,action,resource_id) values(auth.uid(),$1,$2::text::uuid)").bind(action).bind(key)
    };
    query.execute(db).await?;
    Ok(())
}
async fn now(db: &mut PgConnection) -> Result<Timestamp> {
    stamp(
        &sqlx::query_scalar::<_, String>("select clock_timestamp()::text")
            .fetch_one(db)
            .await?,
    )
}
struct Scope {
    run: String,
    actor: String,
    staff: bool,
    manager: bool,
    client: bool,
    learner: bool,
    editor: bool,
    enrolled: bool,
    intake: bool,
    writable: bool,
}
impl Scope {
    async fn load(db: &mut PgConnection, run: &str, write: bool) -> Result<Self> {
        let run = id(run)?;
        setting(db, "run", &run).await?;
        if write {
            let edition: String = sqlx::query_scalar(
                "select edition::text from private.coursework_scope where writable",
            )
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
            if edition != "internal" {
                require(
                    db,
                    "select singleton from private.cw_lock_installation for share",
                )
                .await?;
            }
            require(db, "select id from private.cw_lock_run for no key update").await?;
            require(db, "select id from private.cw_lock_company for share").await?;
            if edition == "internal" {
                require(db, "select enabled from private.cw_lock_platform for share").await?;
                require(
                    db,
                    "select organisation_id from private.cw_lock_premium for share",
                )
                .await?;
            }
            require(db, "select id from private.cw_lock_account for share").await?;
            require(db, "select id from private.cw_lock_actor for share").await?;
            sqlx::query("select role from private.cw_lock_roles order by role for share")
                .fetch_all(&mut *db)
                .await?;
            sqlx::query("select organisation_id from private.cw_lock_client for share")
                .fetch_all(&mut *db)
                .await?;
            sqlx::query("select id from private.cw_lock_claims order by id for share")
                .fetch_all(&mut *db)
                .await?;
        }
        let r=sqlx::query("select actor::text,staff,manager,client,learner,editor,status,intake,writable from private.coursework_actor")
            .fetch_optional(db).await?.ok_or(DENIED)?;
        Ok(Self {
            run,
            actor: r.try_get("actor")?,
            staff: flag(&r, "staff")?,
            manager: flag(&r, "manager")?,
            client: flag(&r, "client")?,
            learner: flag(&r, "learner")?,
            editor: flag(&r, "editor")?,
            enrolled: optional(&r, "status")? == Some("enrolled"),
            intake: flag(&r, "intake")?,
            writable: flag(&r, "writable")?,
        })
    }
    async fn upload(&self, db: &mut PgConnection) -> Result<()> {
        if !self.enrolled || !self.learner {
            return Err(DENIED);
        }
        require(
            db,
            "select id from private.cw_lock_account where email_confirmed_at is not null for share",
        )
        .await?;
        subject(db, &self.actor).await
    }
}
async fn subject(db: &mut PgConnection, user: &str) -> Result<()> {
    for q in [
        "select id from private.cw_lock_subject where id=$1::text::uuid for share",
        "select user_id from private.cw_lock_participant where user_id=$1::text::uuid for share",
        "select user_id from private.cw_lock_membership where user_id=$1::text::uuid for share",
        "select user_id from private.cw_lock_enrolment where user_id=$1::text::uuid for share",
    ] {
        sqlx::query(q)
            .bind(user)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    Ok(())
}

pub(super) async fn upload_allowed(
    db: &mut PgConnection,
    run: &str,
    assignment: &str,
) -> Result<bool> {
    let scope = Scope::load(db, run, false).await?;
    setting(db, "assignment", assignment).await?;
    Ok(
        assignments::eligibility(db, &scope, assignment, Timestamp::MIN)
            .await?
            .allowed,
    )
}
