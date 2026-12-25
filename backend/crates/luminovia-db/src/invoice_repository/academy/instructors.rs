//! Instructor allocations share the scheduler's locks, overlap constraint and
//! participant-room membership rules.
use super::{Actor, BAD, CONFLICT, DENIED, Result, course_write, target, uuid};
use crate::invoice_repository::single_capacity::SourceExt as _;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

mod assignment_dao;
mod chat_dao;
mod dao;
mod release_dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "AcademyAssignCourseInstructorInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Assign {
    p_course_id: Option<String>,
    p_instructor_id: Option<String>,
    p_request_id: Option<String>,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "AcademyReleaseCourseInstructorInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Release {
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
    assignment_dao::advisory(db, key).await?;
    Ok(())
}

async fn course(db: &mut PgConnection, key: &str) -> Result<Actor> {
    target(db, "luminovia.academy_course", key).await?;
    let actor = course_write::lock_actor(db).await?.require(|a| a.jobs)?;
    assignment_dao::staff_target(db).await?;
    Ok(actor)
}

async fn lock_course(db: &mut PgConnection) -> Result<()> {
    assignment_dao::lock_course(db).await?;
    Ok(())
}

pub(super) async fn assign(db: &mut PgConnection, input: Assign) -> Result<Value> {
    let course_id = uuid(input.p_course_id.as_deref().ok_or(BAD)?)?;
    let teacher = uuid(input.p_instructor_id.as_deref().ok_or(BAD)?)?;
    let request = uuid(input.p_request_id.as_deref().ok_or(BAD)?)?;
    let actor = course(db, &course_id).await?;
    target(db, "luminovia.academy_member", &teacher).await?;
    target(db, "luminovia.academy_request", &request).await?;

    if !dao::teacher_eligible(db).await? {
        return Ok(status("not_eligible"));
    }
    advisory(db, &teacher).await?;
    advisory(db, &format!("academy-assignment:{}:{request}", actor.id)).await?;
    lock_course(db).await?;
    if let Some(prior) = dao::previous_assignment(db).await? {
        if prior.course_id != course_id || prior.instructor_id != teacher {
            return Ok(status("idempotency_conflict"));
        }
        return Ok(response(&prior.status, &prior.claim_id));
    }
    // One snapshot covers staffing and the calendar sweep. Preserve the
    // status precedence even when there are no scheduled meetings.
    let Some(check) = crate::invoice_repository::slot_write::academy_check(db).await? else {
        return Ok(status("not_eligible"));
    };
    if !check.teacher || check.blocked {
        return Ok(status("not_eligible"));
    }
    if check.assigned {
        return Ok(status("already_assigned"));
    }
    let observed = jiff::Timestamp::now();
    if check.first.is_none_or(|start| start <= observed) {
        return Ok(status("schedule_required"));
    }
    if check.prior_claim {
        return Ok(status("idempotency_conflict"));
    }
    if check.conflict {
        return Ok(status("conflict"));
    }
    crate::invoice_repository::period::arm_stored_zone(db, &check.zone).await?;
    let position = crate::invoice_repository::request_keys::fresh()?;
    let claim = crate::invoice_repository::request_keys::fresh()?;
    target(db, "luminovia.academy_position", &position).await?;
    target(db, "luminovia.academy_claim", &claim).await?;

    let mut savepoint = db.begin().await?;
    match create_position(&mut savepoint, &position, &claim).await {
        Ok(()) => {
            crate::invoice_repository::assignment_snapshot::capture(&mut savepoint, &claim).await?;
            let slots = assignment_dao::slots(&mut savepoint).await?;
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

    assignment_dao::create_allocation(db).await?;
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
    assignment_dao::create_position(db, position, claim).await?;
    Ok(())
}

pub(super) async fn release(db: &mut PgConnection, input: Release) -> Result<Value> {
    let claim = uuid(input.p_claim_id.as_deref().ok_or(BAD)?)?;
    let request = uuid(input.p_request_id.as_deref().ok_or(BAD)?)?;
    let course_id = uuid(input.p_course_id.as_deref().ok_or(DENIED)?)?;
    let actor = course(db, &course_id).await?;
    target(db, "luminovia.academy_claim", &claim).await?;
    target(db, "luminovia.academy_request", &request).await?;
    let (teacher, position) = release_dao::allocation(db).await?.ok_or(DENIED)?;
    target(db, "luminovia.academy_member", &teacher).await?;
    target(db, "luminovia.academy_position", &position).await?;
    release_dao::lock_teacher(db).await?;
    advisory(db, &format!("academy-release:{}:{request}", actor.id)).await?;
    advisory(db, &teacher).await?;
    lock_course(db).await?;
    let reason = input.p_reason.as_deref().unwrap_or("").trim_matches(' ');
    if !(5..=1000).contains(&reason.chars().count()) {
        return Err(BAD);
    }
    if let Some((prior_claim, prior_reason)) = release_dao::previous(db).await? {
        if prior_claim != claim || prior_reason != reason {
            return Err(BAD);
        }
        return Ok(response("cancelled", &claim));
    }
    let position = release_dao::position(db).await?.ok_or(DENIED)?;
    let current = release_dao::claim_status(db).await?.ok_or(DENIED)?;
    if current != "confirmed" {
        return Err(BAD);
    }
    let released = jiff::Timestamp::now();
    release_dao::check_future(db).await?;
    let released = released.to_string();
    release_dao::release_claim(db).await?;
    release_dao::release_sessions(db, &released).await?;
    let capacity = crate::invoice_repository::single_capacity::Source::Academy
        .capacity(db, &position)
        .await?;
    release_dao::release_position(db, capacity).await?;
    release_dao::release_allocation(db, &released).await?;
    if let Some(room) = chat_dao::room(db, "lecturer_course").await? {
        let removed = chat_dao::remove_member(db, &room, &released).await?;
        release_dao::clear_legacy_owner(db, &room, &teacher).await?;
        if removed {
            emit_chat_revoked(db, &room, &teacher).await?;
        }
    }
    if let Some(room) = participant_room(db).await? {
        release_chat(db, &room, &teacher, &released).await?;
    }
    release_dao::record_request(db, reason).await?;
    audit(db, "academy.instructor.released", &course_id, &teacher).await?;
    Ok(response("cancelled", &claim))
}

async fn emit_chat_member(db: &mut PgConnection, room: &str) -> Result<()> {
    if let Ok(room_id) = luminovia_domain::identifiers::uuid_lower(room) {
        let payload = json!({"kind":"chat_member","room_id":room_id}).to_string();
        crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &payload).await?;
    }
    Ok(())
}

async fn emit_chat_revoked(db: &mut PgConnection, room: &str, user: &str) -> Result<()> {
    if let Ok(room_id) = luminovia_domain::identifiers::uuid_lower(room)
        && let Ok(user_id) = luminovia_domain::identifiers::uuid_lower(user)
    {
        let member = json!({"kind":"chat_member","room_id":room_id}).to_string();
        crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &member).await?;
        let revoked =
            json!({"kind":"chat_revoked","room_id":room_id,"user_id":user_id}).to_string();
        crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &revoked).await?;
    }
    Ok(())
}

async fn participant_room(db: &mut PgConnection) -> Result<Option<String>> {
    chat_dao::room(db, "participant_course").await
}

async fn grant_chat(
    db: &mut PgConnection,
    room: &str,
    teacher: &str,
    action_at: &str,
) -> Result<()> {
    let member = chat_dao::active_member(db, room).await?;
    // Preserve independent origins only while the previous membership is live.
    chat_dao::assign_origin(db, room, teacher, member == Some(true)).await?;
    match member {
        None => {
            chat_dao::add_member(db, room, teacher).await?;
            emit_chat_member(db, room).await?;
        }
        Some(false) => {
            chat_dao::restore_member(db, room, action_at).await?;
            emit_chat_member(db, room).await?;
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
    if chat_dao::active_member(db, room).await? != Some(true) {
        return Ok(());
    }
    let origin = chat_dao::lock_origin(db, room).await?;
    let [assignment, enrolment] = super::related_rows(db, super::Relation::StaffChat).await?;
    if assignment || enrolment {
        return Ok(());
    }
    let (manual, origin_assignment, unknown) = origin.ok_or(CONFLICT)?;
    if manual {
        return Ok(());
    }
    let owner = chat_dao::owner(db, room).await?;
    if unknown || !origin_assignment || owner.as_deref() == Some(teacher) {
        return Err(CONFLICT);
    }
    let removed = chat_dao::remove_member(db, room, action_at).await?;
    chat_dao::clear_origin(db, room).await?;
    if removed {
        emit_chat_revoked(db, room, teacher).await?;
    }
    Ok(())
}

async fn audit(db: &mut PgConnection, action: &str, course: &str, instructor: &str) -> Result<()> {
    chat_dao::audit(
        db,
        action,
        json!({"course_id":course,"instructor_id":instructor}).to_string(),
    )
    .await
}
