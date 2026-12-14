//! Course content and interactive learning packages share a course-scoped
//! actor. A standard licence permits practice and static lessons only.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments,
    canonical::canonical,
    parse_uuid_bytes,
    period::{bounded, stamp, utc},
    records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
mod catalogue;
mod curriculum;
mod packages;
mod runtime;
mod studio;
pub(super) mod validate;

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

super::api_routes::api_routes! {
 MATERIALS_ROUTES,MaterialsRequest,materials;
 Studio(Run),"course_content_studio",false,studio::read;
 Content(curriculum::Change),"course_content_action",true,curriculum::apply;
 Catalogue(catalogue::Search),"course_curriculum_catalogue",false,catalogue::catalogue;
 H5p(Run),"course_h5p_packages",false,packages::h5p;
 Scorm(Run),"course_scorm_packages",false,packages::scorm;
 H5pAction(packages::ActionInput),"course_h5p_action",true,packages::h5p_action;
 ScormAction(packages::ActionInput),"course_scorm_action",true,packages::scorm_action;
 Read(runtime::Target),"read_course_scorm_runtime",false,runtime::read;
 Save(runtime::Save),"save_course_scorm_runtime",true,runtime::save;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    p_run_id: String,
}

fn id(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}
fn decode(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn str_key<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().filter(|s| !s.contains('\0')).ok_or(BAD)
}
fn keys(v: &Value, allowed: &[&str]) -> Result<()> {
    if v.as_object()
        .is_some_and(|o| o.keys().all(|s| allowed.contains(&s.as_str())))
    {
        Ok(())
    } else {
        Err(BAD)
    }
}
fn check(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(BAD)
}

struct Access {
    run: String,
    actor: String,
    internal: bool,
    staff: bool,
    manager: bool,
    learner: bool,
    premium: bool,
    writable: bool,
}
async fn access(db: &mut PgConnection, run: &str) -> Result<Access> {
    let run = id(run)?;
    sqlx::query("select set_config('luminovia.materials_run',$1,true)")
        .bind(&run)
        .execute(&mut *db)
        .await?;
    let r=sqlx::query("select auth.uid()::text as actor,edition,staff,manager,learner,premium,writable from private.materials_course")
 .fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(Access {
        run,
        actor: r.try_get("actor")?,
        internal: r.try_get::<&str, _>("edition")? == "internal",
        staff: r.try_get("staff")?,
        manager: r.try_get("manager")?,
        learner: r.try_get("learner")?,
        premium: r.try_get("premium")?,
        writable: r.try_get("writable")?,
    })
}
async fn lock(db: &mut PgConnection, run: &str, runtime: bool) -> Result<Access> {
    let a = access(db, run).await?;
    if !a.writable || (runtime && !a.premium) {
        return Err(DENIED);
    }
    if !a.internal {
        sqlx::query("select singleton from private.materials_lock_installation for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.materials_lock_run for no key update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if a.internal {
        sqlx::query("select enabled from private.materials_lock_platform for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.materials_lock_company for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if runtime && a.internal {
        sqlx::query("select organisation_id from private.materials_lock_premium for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.materials_lock_account for share")
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.materials_lock_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select user_id from private.materials_lock_roles order by role for share")
        .execute(&mut *db)
        .await?;
    sqlx::query("select user_id from private.materials_lock_client for share")
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.materials_lock_claims order by id for share")
        .execute(&mut *db)
        .await?;
    let a = access(db, run).await?;
    if !a.writable || (runtime && !a.premium) {
        return Err(DENIED);
    }
    Ok(a)
}
async fn learner(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select user_id from private.materials_lock_learner for share")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
async fn audit(db: &mut PgConnection, run: &str, action: &str, details: Value) -> Result<()> {
    sqlx::query("insert into private.materials_lock_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)")
 .bind(action).bind(run).bind(details.to_string()).execute(db).await?;
    Ok(())
}
