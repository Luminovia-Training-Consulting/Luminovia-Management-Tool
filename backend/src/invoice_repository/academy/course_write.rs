//! Course publication, capacity changes and revisioned draft schedules.
use super::{Actor, BAD, CONFLICT, DENIED, INVALID, Result, courses, target, uuid};
use crate::invoice_repository::schedule_webhooks as webhooks;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Publish {
    p_course_id: Option<String>,
    p_capacity: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Capacity {
    p_course_id: Option<String>,
    p_expected_capacity: Option<i32>,
    p_capacity: Option<i32>,
}

fn valid_capacity(value: Option<i32>) -> Result<i32> {
    value.filter(|v| (1..=10_000).contains(v)).ok_or(BAD)
}

pub(super) async fn lock_actor(db: &mut PgConnection) -> Result<Actor> {
    sqlx::query("select installation_id from private.academy_course_lock_installation for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.academy_course_lock_actor for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.academy_course_lock_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    Actor::read(db)
        .await?
        .require(|a| a.active_licence && a.courses)
}

async fn lock_course(db: &mut PgConnection, id: Option<&str>) -> Result<(String, bool)> {
    let id = uuid(id.ok_or(DENIED)?)?;
    target(db, "luminovia.academy_course", &id).await?;
    let published =
        sqlx::query_scalar("select published from private.academy_course_lock_run for update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    sqlx::query("select id from private.academy_course_lock_company for share")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok((id, published))
}

async fn draft(db: &mut PgConnection) -> Result<PgRow> {
    sqlx::query(
        "select learner_capacity,schedule_revision,last_schedule_digest
        from private.academy_course_lock_draft for update",
    )
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)
}

pub(super) async fn publish(db: &mut PgConnection, input: Publish) -> Result<Value> {
    let actor = lock_actor(db).await?;
    let desired = valid_capacity(input.p_capacity)?;
    let (course, published) = lock_course(db, input.p_course_id.as_deref()).await?;
    let current: Option<i32> = draft(db).await?.try_get("learner_capacity")?;
    if published {
        if current == Some(desired) {
            return Ok(publication(desired));
        }
        return Err(CONFLICT);
    }
    let facts =
        sqlx::query("select has_schedule,has_instructor from private.academy_publish_facts")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if !(facts.try_get::<bool, _>("has_schedule")? && facts.try_get::<bool, _>("has_instructor")?) {
        return Err(CONFLICT);
    }
    set_capacity(db, desired).await?;
    webhooks::arm(db, webhooks::Write::Run).await?;
    let saved = sqlx::query(
        crate::invoice_repository::taxonomy::arm(
            db,
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_PUBLISH_RUN,
        )
        .await?,
    )
    .execute(&mut *db)
    .await?;
    crate::invoice_repository::taxonomy::owners(db, &[&course]).await?;
    webhooks::finish_one(
        db,
        &course,
        (saved.rows_affected() == 1).then_some(webhooks::Notice::Publish),
    )
    .await?;
    audit(
        db,
        &actor.id,
        &course,
        "academy.course.published",
        json!({"capacity":desired}),
    )
    .await?;
    Ok(publication(desired))
}

pub(super) async fn capacity(db: &mut PgConnection, input: Capacity) -> Result<Value> {
    let actor = lock_actor(db).await?;
    let desired = valid_capacity(input.p_capacity)?;
    let expected = valid_capacity(input.p_expected_capacity)?;
    let (course, published) = lock_course(db, input.p_course_id.as_deref()).await?;
    if !published {
        return Err(DENIED);
    }
    let current = draft(db)
        .await?
        .try_get::<Option<i32>, _>("learner_capacity")?
        .ok_or(DENIED)?;
    if current == desired {
        return Ok(publication(desired));
    }
    if current != expected {
        return Err(CONFLICT);
    }
    let exceeds =
        sqlx::query("select occupied from private.academy_capacity_rows limit 1 offset $1")
            .bind(i64::from(desired))
            .fetch_optional(&mut *db)
            .await?
            .is_some();
    if exceeds {
        return Err(CONFLICT);
    }
    set_capacity(db, desired).await?;
    audit(
        db,
        &actor.id,
        &course,
        "academy.course.capacity_updated",
        json!({"previous":current,"capacity":desired}),
    )
    .await?;
    Ok(publication(desired))
}

fn publication(capacity: i32) -> Value {
    json!({"published":true,"capacity":capacity})
}

async fn set_capacity(db: &mut PgConnection, capacity: i32) -> Result<()> {
    let updated = sqlx::query("update private.academy_capacity_draft set learner_capacity=$1")
        .bind(capacity)
        .execute(db)
        .await?;
    if updated.rows_affected() != 1 {
        return Err(CONFLICT);
    }
    Ok(())
}

async fn audit(
    db: &mut PgConnection,
    actor: &str,
    course: &str,
    action: &str,
    details: Value,
) -> Result<()> {
    sqlx::query(crate::admin_activity::ACADEMY_COURSE_LOCK_AUDIT)
        .bind(actor)
        .bind(action)
        .bind(course)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Schedule {
    p_course_id: Option<String>,
    p_expected_revision: Option<i32>,
    p_payload: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    time_zone: String,
    delivery_type: String,
    venue: String,
    sessions: Vec<Slot>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    #[serde(deserialize_with = "present_id")]
    id: Option<String>,
    starts_at: String,
    ends_at: String,
}

fn present_id<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(input)
}

struct Appointment {
    id: Option<String>,
    start: Timestamp,
    end: Timestamp,
}

impl Slot {
    fn appointment(&self) -> Result<Appointment> {
        let start = instant(&self.starts_at)?;
        let end = instant(&self.ends_at)?;
        if end <= start {
            return Err(BAD);
        }
        Ok(Appointment {
            id: self.id.as_deref().map(uuid).transpose()?,
            start,
            end,
        })
    }
}

fn instant(value: &str) -> Result<Timestamp> {
    let zoned = value.ends_with('Z')
        || value.as_bytes().last_chunk::<6>().is_some_and(|s| {
            matches!(s[0], b'+' | b'-')
                && s[3] == b':'
                && [s[1], s[2], s[4], s[5]].iter().all(u8::is_ascii_digit)
        });
    if !zoned {
        return Err(BAD);
    }
    let stamp = value.parse::<Timestamp>().map_err(|_| BAD)?;
    // Round at PostgreSQL's timestamp precision before checking ranges and
    // persisting them, so sub-microsecond overlaps cannot change on storage.
    let micros = stamp.as_nanosecond().div_euclid(1_000);
    let tail = stamp.as_nanosecond().rem_euclid(1_000);
    let rounded = micros + i128::from(tail > 500 || (tail == 500 && micros % 2 != 0));
    Timestamp::from_microsecond(i64::try_from(rounded).map_err(|_| BAD)?).map_err(|_| BAD)
}

pub(super) async fn schedule(db: &mut PgConnection, input: Schedule) -> Result<Value> {
    let actor = lock_actor(db).await?;
    let (course, published) = lock_course(db, input.p_course_id.as_deref()).await?;
    let facts = sqlx::query(
        "select has_jobs,has_enrolments,has_attendance from private.academy_target_draft",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(CONFLICT)?;
    if published
        || facts.try_get::<bool, _>("has_jobs")?
        || facts.try_get::<bool, _>("has_enrolments")?
        || facts.try_get::<bool, _>("has_attendance")?
    {
        return Err(CONFLICT);
    }
    let expected = input.p_expected_revision.filter(|v| *v >= 1).ok_or(BAD)?;
    // Keep retries compatible with the original jsonb text digest. The
    // validated shape contains strings, nullable IDs and arrays only.
    let canonical =
        crate::invoice_repository::canonical::jsonb(&input.p_payload, usize::MAX).ok_or(BAD)?;
    let plan: Plan = serde_json::from_value(input.p_payload).map_err(|_| BAD)?;
    if !(1..=60).contains(&plan.sessions.len())
        || !matches!(plan.delivery_type.as_str(), "online" | "onsite")
        || plan.venue.chars().count() > 500
        || !crate::invoice_repository::period::known_zone(&plan.time_zone)
    {
        return Err(BAD);
    }
    let mut appointments = plan
        .sessions
        .iter()
        .map(Slot::appointment)
        .collect::<Result<Vec<_>>>()?;
    let digest = Sha256::digest(canonical.as_bytes()).to_vec();
    let record = draft(db).await?;
    let current: i32 = record.try_get("schedule_revision")?;
    if current != expected {
        let previous: Option<Vec<u8>> = record.try_get("last_schedule_digest")?;
        if expected.checked_add(1) == Some(current) && previous.as_ref() == Some(&digest) {
            return courses::schedule_response(db).await;
        }
        return Err(CONFLICT);
    }
    // Slot::appointment has already canonicalised each UUID. Read only the
    // referenced slots from the locked course. New schedules need no lookup.
    let requested: Vec<_> = appointments
        .iter()
        .filter_map(|s| s.id.as_deref())
        .collect();
    if !requested.is_empty() {
        let mut missing: HashSet<_> = requested.iter().copied().collect();
        if missing.len() != requested.len() {
            return Err(BAD);
        }
        let existing = sqlx::query_scalar::<_, String>(
            "select id::text from private.academy_schedule_slots where id=any($1::text[]::uuid[])",
        )
        .bind(&requested)
        .fetch_all(&mut *db)
        .await?;
        for slot in existing {
            missing.remove(slot.as_str());
        }
        if !missing.is_empty() {
            return Err(BAD);
        }
    }
    appointments.sort_unstable_by_key(|s| s.start);
    if appointments.windows(2).any(|s| s[0].end > s[1].start) {
        return Err(BAD);
    }
    crate::invoice_repository::period::arm_stored_zone(db, &plan.time_zone).await?;
    write_slots(db, &course, appointments).await?;
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_SCHEDULE_RUN,
    )
    .bind(plan.time_zone)
    .bind(plan.delivery_type)
    .bind(plan.venue)
    .execute(&mut *db)
    .await?;
    let revision = current.checked_add(1).ok_or(INVALID)?;
    let updated = sqlx::query(
        "update private.academy_schedule_draft set schedule_revision=$1,last_schedule_digest=$2
         where schedule_revision=$3",
    )
    .bind(revision)
    .bind(digest)
    .bind(current)
    .execute(&mut *db)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(CONFLICT);
    }
    audit(
        db,
        &actor.id,
        &course,
        "academy.course.schedule_updated",
        json!({"revision":revision}),
    )
    .await?;
    courses::schedule_response(db).await
}

async fn write_slots(
    db: &mut PgConnection,
    course: &str,
    appointments: Vec<Appointment>,
) -> Result<()> {
    let mut retained = Vec::new();
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    let mut new_starts = Vec::new();
    let mut new_ends = Vec::new();
    for appointment in appointments {
        let start = appointment.start.to_string();
        let end = appointment.end.to_string();
        if let Some(id) = appointment.id {
            retained.push(id);
            starts.push(start);
            ends.push(end);
        } else {
            new_starts.push(start);
            new_ends.push(end);
        }
    }
    sqlx::query(crate::invoice_repository::business_activity::DELETED_ACADEMY_SCHEDULE_SLOTS)
        .bind(&retained)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_SCHEDULE_SLOTS,
    )
    .bind(retained)
    .bind(starts)
    .bind(ends)
    .execute(&mut *db)
    .await?;
    sqlx::query(crate::invoice_repository::business_activity::CREATED_ACADEMY_SCHEDULE_SLOTS)
        .bind(course)
        .bind(new_starts)
        .bind(new_ends)
        .execute(db)
        .await?;
    Ok(())
}
