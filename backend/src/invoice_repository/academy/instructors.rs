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
    // Read the locked course's first slot and eligibility facts in one
    // snapshot. An empty schedule, a started course and a missing profile
    // must all refuse assignment. Keep the existing status precedence.
    let schedule = sqlx::query(
        "select p.teacher,p.blocked,t.time_zone,
            (select starts_at::text from private.academy_staff_slots s
             order by s.starts_at limit 1) first_start,
            exists(select from private.academy_staff_link where released_at is null) assigned,
            exists(select from private.academy_assignment_other_request) prior_claim
         from private.academy_staff_target t cross join private.academy_staff_profile p",
    )
    .fetch_optional(&mut *db)
    .await?;
    let Some(schedule) = schedule else {
        return Ok(status("not_eligible"));
    };
    if !schedule.try_get::<bool, _>("teacher")? || schedule.try_get::<bool, _>("blocked")? {
        return Ok(status("not_eligible"));
    }
    if schedule.try_get::<bool, _>("assigned")? {
        return Ok(status("already_assigned"));
    }
    let stamp = crate::invoice_repository::period::stamp;
    let first = schedule
        .try_get::<Option<&str>, _>("first_start")?
        .map(stamp)
        .transpose()?;
    let observed = jiff::Timestamp::now();
    if first.is_none_or(|start| start <= observed) {
        return Ok(status("schedule_required"));
    }
    if schedule.try_get::<bool, _>("prior_claim")? {
        return Ok(status("idempotency_conflict"));
    }
    if crate::invoice_repository::slot_write::academy_conflict(db).await? {
        return Ok(status("conflict"));
    }
    crate::invoice_repository::period::arm_stored_zone(db, schedule.try_get("time_zone")?).await?;
    let position = crate::invoice_repository::request_keys::fresh()?;
    let claim = crate::invoice_repository::request_keys::fresh()?;
    target(db, "luminovia.academy_position", &position).await?;
    target(db, "luminovia.academy_claim", &claim).await?;

    let mut savepoint = db.begin().await?;
    match create_position(&mut savepoint, &position, &claim).await {
        Ok(()) => {
            crate::invoice_repository::assignment_snapshot::capture(&mut savepoint, &claim).await?;
            let slots=sqlx::query_as("select s.starts_at::text,s.ends_at::text from private.academy_staff_target t join private.academy_assign_job_sessions s on s.job_id=t.position_id limit 50001").fetch_all(&mut *savepoint).await?;
            match crate::invoice_repository::slot_write::Target::Academy
                .write(&mut savepoint, &claim, &teacher, slots)
                .await
            {
                Err(CONFLICT) => {
                    savepoint.rollback().await?;
                    return Ok(status("conflict"));
                }
                result => {
                    result?;
                    savepoint.commit().await?;
                }
            }
        }
        Err(error)
            if error.as_database_error().and_then(|e| e.code()).as_deref() == Some("23P01") =>
        {
            savepoint.rollback().await?;
            return Ok(status("conflict"));
        }
        Err(error) => return Err(error.into()),
    }

    sqlx::query(crate::invoice_repository::business_activity::CREATED_ACADEMY_STAFF_ALLOCATION)
        .execute(&mut *db)
        .await?;
    let action_at = observed.to_string();
    if let Some(room) = participant_room(db).await? {
        grant_chat(db, &room, &teacher, &action_at).await?;
    }
    audit(db, "academy.instructor.assigned", &course_id, &teacher).await?;
    Ok(response("confirmed", &claim))
}

async fn create_position(
    db: &mut PgConnection,
    position: &str,
    claim: &str,
) -> std::result::Result<(), sqlx::Error> {
    sqlx::query(crate::invoice_repository::business_activity::CREATED_ACADEMY_STAFF_POSITION)
        .bind(position)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_CREATED_ACADEMY_ASSIGN_JOB_SESSIONS,
    )
    .bind(position)
    .execute(&mut *db)
    .await?;
    sqlx::query(crate::invoice_repository::business_activity::CREATED_ACADEMY_STAFF_CLAIM)
        .bind(claim)
        .execute(&mut *db)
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
    let position: String =
        sqlx::query_scalar("select id::text from private.academy_staff_position for update")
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
    let released = jiff::Timestamp::now();
    let first:String=sqlx::query_scalar(
        "select starts_at::text from private.academy_staff_sessions s where starts_at is not null order by s.starts_at limit 1",
    ).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    let stamp = super::super::period::stamp;
    if stamp(&first)? <= released {
        return Err(BAD);
    }
    let released = released.to_string();
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_STAFF_CLAIM)
        .execute(&mut *db)
        .await?;
    sqlx::query("update private.academy_staff_sessions set released_at=$1::text::timestamptz where released_at is null")
        .bind(&released).execute(&mut *db).await?;
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_STAFF_POSITION,
    )
    .bind(
        crate::invoice_repository::single_capacity::Source::Academy
            .capacity(db, &position)
            .await?,
    )
    .execute(&mut *db)
    .await?;
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_STAFF_ALLOCATION,
    )
    .bind(&released)
    .execute(&mut *db)
    .await?;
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
        release_chat(db, &room, teacher, &released).await?;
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

async fn grant_chat(
    db: &mut PgConnection,
    room: &str,
    teacher: &str,
    action_at: &str,
) -> Result<()> {
    let member = chat_member(db, room).await?;
    // Preserve independent origins only while the previous membership is live.
    let update = if member == Some(true) {
        "update private.academy_staff_chat_origins set assignment=true where room_id=$1::text::uuid"
    } else {
        "update private.academy_staff_chat_origins set assignment=true,manual=false,unknown=false where room_id=$1::text::uuid"
    };
    let updated = sqlx::query(update).bind(room).execute(&mut *db).await?;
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
            sqlx::query("update private.academy_staff_chat_members set removed_at=null,joined_at=$2::text::timestamptz
                where room_id=$1::text::uuid and removed_at is not null")
                .bind(room).bind(action_at).execute(db).await?;
        }
        Some(true) => {}
    }
    Ok(())
}

async fn release_chat(
    db: &mut PgConnection,
    room: &str,
    teacher: &str,
    action_at: &str,
) -> Result<()> {
    if chat_member(db, room).await? != Some(true) {
        return Ok(());
    }
    let origin = sqlx::query(
        "select manual,assignment,unknown from private.academy_staff_chat_origins where room_id=$1::text::uuid for update",
    ).bind(room).fetch_optional(&mut *db).await?;
    let [assignment, enrolment] = super::related_rows(
        db,
        "select kind from private.academy_staff_chat_facts",
        ["assignment", "enrolment"],
    )
    .await?;
    if assignment || enrolment {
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
        "update private.academy_staff_chat_members set removed_at=$2::text::timestamptz
        where room_id=$1::text::uuid and removed_at is null",
    )
    .bind(room)
    .bind(action_at)
    .execute(&mut *db)
    .await?;
    sqlx::query("update private.academy_staff_chat_origins set assignment=false where room_id=$1::text::uuid")
        .bind(room).execute(db).await?;
    Ok(())
}

async fn audit(db: &mut PgConnection, action: &str, course: &str, instructor: &str) -> Result<()> {
    sqlx::query(crate::admin_activity::ACADEMY_STAFF_AUDIT)
        .bind(action)
        .bind(json!({"course_id":course,"instructor_id":instructor}).to_string())
        .execute(db)
        .await?;
    Ok(())
}
