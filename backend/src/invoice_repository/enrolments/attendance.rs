use super::*;
use crate::invoice_repository::enrolment_pins;
use crate::invoice_repository::learning_notices::Notice;
use jiff::{SignedDuration, Timestamp};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    p_course_run_id: String,
    p_search: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    p_course_run_id: String,
    p_user_id: String,
    p_status: String,
}

pub(super) async fn candidates(db: &mut PgConnection, q: Search) -> Result<Value> {
    let c = Context::load(db, &q.p_course_run_id).await?;
    c.management()?;
    if !c.writable {
        return Err(DENIED);
    }
    let term = q
        .p_search
        .unwrap_or_default()
        .trim_matches(' ')
        .to_lowercase();
    if term.chars().count() > 120 {
        return Err(BAD);
    }
    let mut rows = Vec::new();
    for r in sqlx::query("select p.id::text,p.display_name,p.luminovia_user_id::text from private.enrol_people p
 where (strpos(lower(p.display_name),$1)>0 or strpos(lower(p.luminovia_user_id),$1)>0)
 and not exists(select from private.enrol_roster e where e.user_id=p.id and e.status in ('enrolled','completed'))
 order by p.display_name,p.luminovia_user_id limit 100").bind(term).fetch_all(db).await?{
 rows.push(json!({"user_id":text(&r,"id")?,"display_name":text(&r,"display_name")?,"luminovia_user_id":r.try_get::<Option<String>,_>("luminovia_user_id")?}));
 }
    Ok(Value::Array(rows))
}
pub(super) async fn roster(db: &mut PgConnection, q: Course) -> Result<Value> {
    Context::load(db, &q.p_course_run_id).await?.management()?;
    let mut rows = Vec::new();
    for r in sqlx::query("select user_id::text,display_name,status::text,updated_at::text from private.enrol_roster order by display_name").fetch_all(db).await?{
 rows.push(json!({"user_id":text(&r,"user_id")?,"display_name":text(&r,"display_name")?,"status":text(&r,"status")?,"updated_at":instant(&text(&r,"updated_at")?)?}));
 }
    Ok(Value::Array(rows))
}
async fn deadline(db: &mut PgConnection) -> Result<Option<Timestamp>> {
    let first:Option<String>=sqlx::query_scalar("select starts_at::text from private.enrol_slots s where starts_at is not null order by s.starts_at limit 1")
 .fetch_optional(db).await?;
    first
        .map(|s| {
            stamp(&s)?
                .checked_sub(SignedDuration::from_hours(7 * 24))
                .map_err(|_| INVALID)
        })
        .transpose()
}
pub(super) async fn window(db: &mut PgConnection, q: Course) -> Result<Value> {
    let ctx = Context::load(db, &q.p_course_run_id).await?;
    if !ctx.learner || !ctx.confirmed {
        return Err(DENIED);
    }
    let end = if ctx.status.as_deref() == Some("enrolled") {
        deadline(db).await?
    } else {
        None
    };
    let now: String = sqlx::query_scalar("select statement_timestamp()::text")
        .fetch_one(db)
        .await?;
    let now = stamp(&now)?;
    Ok(
        json!({"deadline_at":end.map(super::super::period::utc),"can_withdraw":ctx.writable&&end.is_some_and(|t|t>=now)}),
    )
}

async fn lock(
    db: &mut PgConnection,
    c: &Context,
    person: &str,
    cancel: bool,
) -> Result<Option<(String, Option<i32>)>> {
    sqlx::query("select set_config('luminovia.path_person',$1,true)")
        .bind(person)
        .execute(&mut *db)
        .await?;
    c.lock_access(db).await?;
    if cancel && !c.internal {
        sqlx::query("select id from private.enrol_lock_profile for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select user_id from private.path_lock_role where user_id=auth.uid() order by role for share").fetch_all(&mut *db).await?;
    }
    sqlx::query("select id from private.enrol_lock_course for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if c.internal {
        sqlx::query("select singleton from private.path_lock_platform for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.enrol_lock_company for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if !cancel {
        sqlx::query("select id from private.enrol_lock_profile for key share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select user_id from private.enrol_lock_member for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if cancel {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(person)
            .execute(&mut *db)
            .await?;
    }
    Ok(
        sqlx::query_as("select status::text,course_content_version from private.enrol_write_registration for update")
            .fetch_optional(db)
            .await?,
    )
}
async fn audit(db: &mut PgConnection, run: &str, details: Value) -> Result<Value> {
    sqlx::query("insert into private.enrol_write_audit(actor_id,action,resource_id,details) values(auth.uid(),'course.enrolment.changed',$1::text::uuid,$2::text::jsonb)")
 .bind(run).bind(details.to_string()).execute(db).await?;
    Ok(Value::Null)
}
pub(super) async fn manage(db: &mut PgConnection, q: Change) -> Result<Value> {
    let c = Context::load(db, &q.p_course_run_id).await?;
    c.management()?;
    let person = id(&q.p_user_id)?;
    let status = q.p_status.as_str();
    if !matches!(status, "enrolled" | "completed" | "removed") {
        return Err(DENIED);
    }
    let previous = lock(db, &c, &person, false).await?;
    if status == "completed" {
        let row=sqlx::query("select ends_at::text,now()::text as current_time_utc from private.enrol_slots s where ends_at is not null order by s.ends_at desc limit 1")
 .fetch_optional(&mut *db).await?.ok_or(BAD)?;
        if stamp(&text(&row, "ends_at")?)? > stamp(&text(&row, "current_time_utc")?)? {
            return Err(BAD);
        }
    }
    let milestone = crate::invoice_repository::course_hooks::Milestone::Enrolment
        .arm(
            db,
            previous.as_ref().is_none_or(|(prior, _)| prior != status),
        )
        .await?;
    let notice = (!c.internal
        && status == "enrolled"
        && previous
            .as_ref()
            .is_none_or(|(status, _)| status != "enrolled"))
    .then_some(Notice::Enrolment(&person));
    if let Some(notice) = notice {
        notice.arm(db, &c.run).await?;
    }
    if let Some((_, pinned)) = previous.as_ref() {
        let content = enrolment_pins::on_update(db, &c.run, &person, status, *pinned).await?;
        sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION,
        )
        .bind(status)
        .bind(content)
        .execute(&mut *db)
        .await?;
    } else {
        let (content, policy) = enrolment_pins::on_insert(db, &c.run, &person, status).await?;
        sqlx::query(crate::invoice_repository::business_activity::CREATED_ENROL_WRITE_REGISTRATION)
            .bind(&c.run)
            .bind(&person)
            .bind(status)
            .bind(content)
            .bind(policy)
            .execute(&mut *db)
            .await?;
    }
    if let Some(notice) = notice {
        notice.emit(db, &c.run).await?;
    }
    milestone.finish(db, &c.run).await?;
    audit(
        db,
        &c.run,
        json!({"user_id":person,"previous":previous.as_ref().map(|(status,_)|status),"status":status}),
    )
    .await?;
    chat::sync(
        db,
        &person,
        if status == "removed" {
            chat::Mode::Removed
        } else {
            chat::Mode::Active
        },
    )
    .await?;
    Ok(Value::Null)
}
pub(super) async fn cancel(db: &mut PgConnection, q: Course) -> Result<Value> {
    let c = Context::load(db, &q.p_course_run_id).await?;
    if !c.learner || !c.confirmed {
        return Err(DENIED);
    }
    let previous = lock(db, &c, &c.actor, true).await?;
    if previous
        .as_ref()
        .is_none_or(|(status, _)| status != "enrolled")
    {
        return Err(DENIED);
    }
    let last = deadline(db).await?.ok_or(BAD)?;
    let now: String = sqlx::query_scalar("select clock_timestamp()::text")
        .fetch_one(&mut *db)
        .await?;
    if last < stamp(&now)? {
        return Err(BAD);
    }
    let milestone = crate::invoice_repository::course_hooks::Milestone::Enrolment
        .arm(db, true)
        .await?;
    let changed = sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION_2,
    )
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(DENIED);
    }
    milestone.finish(db, &c.run).await?;
    chat::sync(
        db,
        &c.actor,
        if c.internal {
            chat::Mode::WithdrawInternal
        } else {
            chat::Mode::WithdrawAcademy
        },
    )
    .await?;
    audit(
        db,
        &c.run,
        json!({"user_id":c.actor,"previous":"enrolled","status":"removed","self_cancelled":true}),
    )
    .await
}
