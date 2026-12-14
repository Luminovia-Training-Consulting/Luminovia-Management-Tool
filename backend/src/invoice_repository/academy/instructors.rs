//! Instructor allocations share the scheduler's locks, overlap constraint and
//! participant-room membership rules.
use super::{Actor, BAD, CONFLICT, DENIED, Result, course_write, target, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Assign {
    p_course_id: Option<String>,
    p_instructor_id: Option<String>,
    p_request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Release {
    p_course_id: Option<String>,
    p_claim_id: Option<String>,
    p_reason: Option<String>,
    p_request_id: Option<String>,
}

fn status(name: &str) -> Value {
    json!({"status":name})
}

fn response(name: &str, claim: &str) -> Value {
    json!({"status":name,"claim_id":claim})
}

async fn advisory(db: &mut PgConnection, key: &str) -> Result<()> {
    sqlx::query("select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
        .bind(key)
        .execute(db)
        .await?;
    Ok(())
}

async fn course(db: &mut PgConnection, key: &str) -> Result<Actor> {
    target(db, "luminovia.academy_course", key).await?;
    let actor = course_write::lock_actor(db).await?.require(|a| a.jobs)?;
    sqlx::query("select id from private.academy_staff_target")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(actor)
}

async fn lock_course(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select id from private.academy_course_lock_run for no key update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.academy_staff_target")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn assign(db: &mut PgConnection, input: Assign) -> Result<Value> {
    let course_id = uuid(input.p_course_id.as_deref().ok_or(BAD)?)?;
    let teacher = uuid(input.p_instructor_id.as_deref().ok_or(BAD)?)?;
    let request = uuid(input.p_request_id.as_deref().ok_or(BAD)?)?;
    let actor = course(db, &course_id).await?;
    target(db, "luminovia.academy_member", &teacher).await?;
    target(db, "luminovia.academy_request", &request).await?;

    if sqlx::query("select id from private.academy_staff_teacher_lock where active for share")
        .fetch_optional(&mut *db)
        .await?
        .is_none()
    {
        return Ok(status("not_eligible"));
    }
    let teacher_role: bool =
        sqlx::query_scalar("select teacher from private.academy_staff_profile")
            .fetch_optional(&mut *db)
            .await?
            .unwrap_or(false);
    if !teacher_role {
        return Ok(status("not_eligible"));
    }
    advisory(db, &teacher).await?;
    advisory(db, &format!("academy-assignment:{}:{request}", actor.id)).await?;
    lock_course(db).await?;
    let prior = sqlx::query("select course_id::text,instructor_id::text,claim_id::text,status from private.academy_assignment_previous")
        .fetch_optional(&mut *db).await?;
    if let Some(prior) = prior {
        if prior.try_get::<&str, _>("course_id")? != course_id
            || prior.try_get::<&str, _>("instructor_id")? != teacher
        {
            return Ok(status("idempotency_conflict"));
        }
        return Ok(response(
            prior.try_get("status")?,
            prior.try_get("claim_id")?,
        ));
    }
    let blocked: bool = sqlx::query_scalar("select blocked from private.academy_staff_profile")
        .fetch_one(&mut *db)
        .await?;
    if blocked {
        return Ok(status("not_eligible"));
    }
    let schedule = sqlx::query(
        "select exists(select from private.academy_staff_slots) has_slots,
         exists(select from private.academy_staff_slots where starts_at<=clock_timestamp()) started,
         exists(select from private.academy_staff_link where released_at is null) assigned",
    )
    .fetch_one(&mut *db)
    .await?;
    if schedule.try_get::<bool, _>("assigned")? {
        return Ok(status("already_assigned"));
    }
    if !schedule.try_get::<bool, _>("has_slots")? || schedule.try_get::<bool, _>("started")? {
        return Ok(status("schedule_required"));
    }
    let prior_claim: bool =
        sqlx::query_scalar("select exists(select from private.academy_assignment_other_request)")
            .fetch_one(&mut *db)
            .await?;
    if prior_claim {
        return Ok(status("idempotency_conflict"));
    }
    let conflicts: bool =
        sqlx::query_scalar("select exists(select from private.academy_staff_conflicts)")
            .fetch_one(&mut *db)
            .await?;
    if conflicts {
        return Ok(status("conflict"));
    }
    let (position, claim): (String, String) =
        sqlx::query_as("select gen_random_uuid()::text,gen_random_uuid()::text")
            .fetch_one(&mut *db)
            .await?;
    target(db, "luminovia.academy_position", &position).await?;
    target(db, "luminovia.academy_claim", &claim).await?;

    let mut savepoint = db.begin().await?;
    match create_position(&mut savepoint, &position, &claim).await {
        Ok(()) => savepoint.commit().await?,
        Err(error)
            if error.as_database_error().and_then(|e| e.code()).as_deref() == Some("23P01") =>
        {
            savepoint.rollback().await?;
            return Ok(status("conflict"));
        }
        Err(error) => return Err(error.into()),
    }

    sqlx::query("insert into private.academy_staff_allocation(course_id,instructor_id,claim_id,assigned_by,request_id)
        select id,instructor_id,claim_id,actor_id,request_id from private.academy_staff_target")
        .execute(&mut *db).await?;
    if let Some(room) = participant_room(db).await? {
        grant_chat(db, &room, &teacher).await?;
    }
    audit(db, "academy.instructor.assigned", &course_id, &teacher).await?;
    Ok(response("confirmed", &claim))
}

async fn create_position(
    db: &mut PgConnection,
    position: &str,
    claim: &str,
) -> std::result::Result<(), sqlx::Error> {
    sqlx::query("insert into private.academy_staff_position(id,course_run_id,title,customer_name,delivery_type,
        location,time_zone,status,capacity,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by)
        select $1::text::uuid,id,title,company_name,delivery_type,venue,time_zone,
            'filled',1,0,'EUR','fixed_total',0,'Academy course allocation',false,actor_id
        from private.academy_staff_target")
        .bind(position)
        .execute(&mut *db)
        .await?;
    sqlx::query("insert into private.academy_assign_job_sessions(job_id,starts_at,ends_at)
        select $1::text::uuid,starts_at,ends_at from private.academy_staff_slots order by starts_at,id")
        .bind(position)
        .execute(&mut *db)
        .await?;
    sqlx::query("insert into private.academy_staff_claim(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,
        rate_unit,terms,terms_version)
        select $1::text::uuid,position_id,instructor_id,request_id,0,0,'EUR','fixed_total','Academy course allocation',1
        from private.academy_staff_target")
        .bind(claim)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        "insert into private.academy_staff_sessions(claim_id,lecturer_id,starts_at,ends_at)
        select t.claim_id,t.instructor_id,s.starts_at,s.ends_at from private.academy_staff_target t
        join private.academy_assign_job_sessions s on s.job_id=t.position_id order by s.starts_at",
    )
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn release(db: &mut PgConnection, input: Release) -> Result<Value> {
    let claim = uuid(input.p_claim_id.as_deref().ok_or(BAD)?)?;
    let request = uuid(input.p_request_id.as_deref().ok_or(BAD)?)?;
    let course_id = uuid(input.p_course_id.as_deref().ok_or(DENIED)?)?;
    let actor = course(db, &course_id).await?;
    target(db, "luminovia.academy_claim", &claim).await?;
    target(db, "luminovia.academy_request", &request).await?;
    let allocation =
        sqlx::query("select instructor_id::text,job_id::text from private.academy_staff_link")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let teacher: &str = allocation.try_get("instructor_id")?;
    let position: &str = allocation.try_get("job_id")?;
    target(db, "luminovia.academy_member", teacher).await?;
    target(db, "luminovia.academy_position", position).await?;
    sqlx::query("select id from private.academy_staff_teacher_lock for share")
        .fetch_optional(&mut *db)
        .await?;
    advisory(db, &format!("academy-release:{}:{request}", actor.id)).await?;
    advisory(db, teacher).await?;
    lock_course(db).await?;
    let reason = input.p_reason.as_deref().unwrap_or("").trim_matches(' ');
    if !(5..=1000).contains(&reason.chars().count()) {
        return Err(BAD);
    }
    let previous =
        sqlx::query("select claim_id::text,reason from private.academy_release_requests")
            .fetch_optional(&mut *db)
            .await?;
    if let Some(previous) = previous {
        if previous.try_get::<&str, _>("claim_id")? != claim
            || previous.try_get::<&str, _>("reason")? != reason
        {
            return Err(BAD);
        }
        return Ok(response("cancelled", &claim));
    }
    sqlx::query("select id from private.academy_staff_position for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let current: String =
        sqlx::query_scalar("select status from private.academy_staff_claim for update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if current != "confirmed" {
        return Err(BAD);
    }
    let released: String = sqlx::query_scalar("select clock_timestamp()::text")
        .fetch_one(&mut *db)
        .await?;
    let first:String=sqlx::query_scalar(
        "select starts_at::text from private.academy_staff_sessions s where starts_at is not null order by s.starts_at limit 1",
    ).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    let stamp = super::super::period::stamp;
    if stamp(&first)? <= stamp(&released)? {
        return Err(BAD);
    }
    sqlx::query("update private.academy_staff_claim set status='cancelled'")
        .execute(&mut *db)
        .await?;
    sqlx::query("update private.academy_staff_sessions set released_at=$1::text::timestamptz where released_at is null")
        .bind(&released).execute(&mut *db).await?;
    sqlx::query("update private.academy_staff_position set status='archived'")
        .execute(&mut *db)
        .await?;
    sqlx::query("update private.academy_staff_allocation set released_at=$1::text::timestamptz where released_at is null")
        .bind(&released).execute(&mut *db).await?;
    let legacy: Option<String> = sqlx::query_scalar(
        "select id::text from private.academy_staff_room where kind='lecturer_course' for update",
    )
    .fetch_optional(&mut *db)
    .await?;
    if let Some(room) = legacy {
        sqlx::query(
            "update private.academy_staff_chat_members set removed_at=$1::text::timestamptz
            where room_id=$2::text::uuid and removed_at is null",
        )
        .bind(&released)
        .bind(&room)
        .execute(&mut *db)
        .await?;
        sqlx::query("update private.academy_staff_room set owner_id=null where id=$1::text::uuid and owner_id=$2::text::uuid")
            .bind(&room).bind(teacher).execute(&mut *db).await?;
    }
    if let Some(room) = participant_room(db).await? {
        release_chat(db, &room, teacher).await?;
    }
    sqlx::query(
        "insert into private.academy_release_requests(actor_id,request_id,claim_id,reason)
        select actor_id,request_id,claim_id,$1 from private.academy_staff_target",
    )
    .bind(reason)
    .execute(&mut *db)
    .await?;
    audit(db, "academy.instructor.released", &course_id, teacher).await?;
    Ok(response("cancelled", &claim))
}

async fn participant_room(db: &mut PgConnection) -> Result<Option<String>> {
    Ok(sqlx::query_scalar("select id::text from private.academy_staff_room where kind='participant_course' for update")
        .fetch_optional(db).await?)
}

async fn chat_member(db: &mut PgConnection, room: &str) -> Result<Option<bool>> {
    Ok(sqlx::query_scalar("select removed_at is null from private.academy_staff_chat_members where room_id=$1::text::uuid")
        .bind(room).fetch_optional(db).await?)
}

async fn grant_chat(db: &mut PgConnection, room: &str, teacher: &str) -> Result<()> {
    let member = chat_member(db, room).await?;
    let updated = sqlx::query(
        "update private.academy_staff_chat_origins set assignment=true,manual=manual and $2,unknown=unknown and $2
         where room_id=$1::text::uuid",
    ).bind(room).bind(member == Some(true)).execute(&mut *db).await?;
    if updated.rows_affected() == 0 {
        sqlx::query(
            "insert into private.academy_staff_chat_origins(room_id,user_id,assignment,unknown)
            values($1::text::uuid,$2::text::uuid,true,$3)",
        )
        .bind(room)
        .bind(teacher)
        .bind(member == Some(true))
        .execute(&mut *db)
        .await?;
    }
    match member {
        None => {
            sqlx::query("insert into private.academy_staff_chat_members(room_id,user_id) values($1::text::uuid,$2::text::uuid)")
                .bind(room).bind(teacher).execute(db).await?;
        }
        Some(false) => {
            sqlx::query("update private.academy_staff_chat_members set removed_at=null,joined_at=clock_timestamp()
                where room_id=$1::text::uuid and removed_at is not null")
                .bind(room).execute(db).await?;
        }
        Some(true) => {}
    }
    Ok(())
}

async fn release_chat(db: &mut PgConnection, room: &str, teacher: &str) -> Result<()> {
    if chat_member(db, room).await? != Some(true) {
        return Ok(());
    }
    let origin = sqlx::query(
        "select manual,assignment,unknown from private.academy_staff_chat_origins where room_id=$1::text::uuid for update",
    ).bind(room).fetch_optional(&mut *db).await?;
    let facts =
        sqlx::query("select other_assignment,enrolment from private.academy_staff_chat_references")
            .fetch_one(&mut *db)
            .await?;
    if facts.try_get::<bool, _>("other_assignment")? || facts.try_get::<bool, _>("enrolment")? {
        return Ok(());
    }
    let origin = origin.ok_or(CONFLICT)?;
    if origin.try_get::<bool, _>("manual")? {
        return Ok(());
    }
    let owner: Option<String> = sqlx::query_scalar(
        "select owner_id::text from private.academy_staff_room where id=$1::text::uuid",
    )
    .bind(room)
    .fetch_one(&mut *db)
    .await?;
    if origin.try_get::<bool, _>("unknown")?
        || !origin.try_get::<bool, _>("assignment")?
        || owner.as_deref() == Some(teacher)
    {
        return Err(CONFLICT);
    }
    sqlx::query(
        "update private.academy_staff_chat_members set removed_at=clock_timestamp()
        where room_id=$1::text::uuid and removed_at is null",
    )
    .bind(room)
    .execute(&mut *db)
    .await?;
    sqlx::query("update private.academy_staff_chat_origins set assignment=false where room_id=$1::text::uuid")
        .bind(room).execute(db).await?;
    Ok(())
}

async fn audit(db: &mut PgConnection, action: &str, course: &str, instructor: &str) -> Result<()> {
    sqlx::query(
        "insert into private.academy_staff_audit(actor_id,action,resource_id,details)
        select actor_id,$1,claim_id,$2::text::jsonb from private.academy_staff_target",
    )
    .bind(action)
    .bind(json!({"course_id":course,"instructor_id":instructor}).to_string())
    .execute(db)
    .await?;
    Ok(())
}
