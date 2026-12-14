use super::{BAD, CONFLICT, DENIED, Empty, Result, context, lock, uuid};
use crate::invoice_repository::records::instant;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::HashMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Set {
    p_enabled: Option<bool>,
    p_expected_version: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Company {
    p_organisation_id: Option<String>,
}

fn state(enabled: bool, version: i32) -> Value {
    json!({"enabled":enabled,"version":version})
}

pub(super) async fn settings(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (enabled, version): (bool, i32) =
        sqlx::query_as("select enabled,version from private.organisation_platform_read")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    Ok(state(enabled, version))
}

pub(super) async fn set(db: &mut PgConnection, input: Set) -> Result<Value> {
    lock(
        db,
        "select id from private.organisation_action_actor where admin",
    )
    .await?;
    let desired = input.p_enabled.ok_or(BAD)?;
    let expected = input.p_expected_version.filter(|v| *v >= 0).ok_or(BAD)?;
    lock(
        db,
        "select id from private.organisation_platform_write_actor for share",
    )
    .await?;
    let roles = sqlx::query_scalar::<_, String>(
        "select role from private.organisation_platform_write_roles order by role for share",
    )
    .fetch_all(&mut *db)
    .await?;
    if !roles.iter().any(|role| role == "admin") {
        return Err(DENIED);
    }
    let (current, version): (bool, i32) = sqlx::query_as(
        "select enabled,version from private.organisation_platform_write_flag for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if version != expected {
        if current == desired && expected.checked_add(1) == Some(version) {
            return Ok(state(current, version));
        }
        return Err(CONFLICT);
    }
    if current == desired {
        return Ok(state(current, version));
    }
    let next = version.checked_add(1).ok_or(CONFLICT)?;
    sqlx::query("update private.organisation_platform_write_flag set enabled=$1,version=$2")
        .bind(desired)
        .bind(next)
        .execute(&mut *db)
        .await?;
    sqlx::query("insert into private.organisation_platform_write_audit(actor_id,action,resource_id,details)
        select id,'platform.lms_changed',installation_id,$1::text::jsonb from private.organisation_action_actor")
        .bind(state(desired,next).to_string()).execute(db).await?;
    Ok(state(desired, next))
}

pub(super) async fn retained(db: &mut PgConnection, input: Company) -> Result<Value> {
    let id = uuid(input.p_organisation_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.organisation_target", &id).await?;
    let source = sqlx::query("select premium_enabled from private.organisation_retained_company")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let premium: bool = source.try_get("premium_enabled")?;
    let courses = sqlx::query(
        "select r.id::text,r.title,r.archived_at::text,r.has_template
        from private.organisation_retained_courses r order by r.title,r.id",
    )
    .fetch_all(&mut *db)
    .await?;
    let course_count = courses.len();
    let mut retained: HashMap<String, [u64; 7]> = HashMap::with_capacity(course_count);
    if course_count > 0 {
        // A single stream of anonymous facts bounds memory by the number
        // of courses, independently of enrolment and message volume.
        let mut rows = sqlx::query_as::<_, (String, i32)>(
            "select run_id::text,kind from private.organisation_retained_facts",
        )
        .fetch(&mut *db);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let (run, kind) = row?;
            let counts = retained.entry(run).or_default();
            *counts.get_mut(kind as usize).ok_or(super::INVALID)? += 1;
        }
    }
    let mut resources: HashMap<String, Vec<Value>> = HashMap::new();
    if !courses.is_empty() {
        let files=sqlx::query(
            "select run_id::text,name,version,audience::text,removed from private.organisation_retained_resources
             order by run_id,name,version",
        ).fetch_all(&mut *db).await?;
        for file in files {
            resources
                .entry(file.try_get("run_id")?)
                .or_default()
                .push(json!({
                    "name":file.try_get::<&str,_>("name")?,
                    "version":file.try_get::<i32,_>("version")?,
                    "audience":file.try_get::<&str,_>("audience")?,
                    "removed":file.try_get::<bool,_>("removed")?,
                }));
        }
    }
    let mut output = Vec::with_capacity(course_count);
    for course in courses {
        if !course.try_get::<bool, _>("has_template")? {
            continue;
        }
        let run = course.try_get::<&str, _>("id")?;
        let [
            sessions,
            enrolments,
            attendance_entries,
            course_group_messages,
            questions,
            quiz_attempts,
            completion_records,
        ] = retained.remove(run).unwrap_or_default();
        output.push(json!({
            "run_id":run,
            "title":course.try_get::<&str,_>("title")?,
            "archived_at":course.try_get::<Option<&str>,_>("archived_at")?.map(instant).transpose()?,
            "sessions":sessions,
            "enrolments":enrolments,
            "resources":resources.remove(run).unwrap_or_default(),
            "attendance_entries":attendance_entries,
            "course_group_messages":course_group_messages,
            "questions":questions,
            "quiz_attempts":quiz_attempts,
            "completion_records":completion_records,
        }));
    }
    sqlx::query(
        "insert into private.organisation_retained_audit(actor_id,action,resource_id,details)
        values(auth.uid(),'company.premium_retained_data_viewed',$1::text::uuid,$2::text::jsonb)",
    )
    .bind(&id)
    .bind(json!({"course_count":course_count,"premium_enabled":premium}).to_string())
    .execute(db)
    .await?;
    Ok(
        json!({"organisation_id":id,"premium_enabled":premium,"course_count":course_count,"courses":output}),
    )
}
