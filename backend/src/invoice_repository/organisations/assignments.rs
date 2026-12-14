//! List the company's own linked positions with the same change prerequisites
//! as the request desk. Confirmed staff identities and prices stay private.
use super::{DENIED, Result, context, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Course {
    p_course_run_id: Option<String>,
}

fn flag(row: &PgRow, key: &str) -> Result<bool> {
    Ok(row.try_get(key)?)
}

fn optional_flag(row: &PgRow, key: &str) -> Result<bool> {
    Ok(row.try_get::<Option<bool>, _>(key)?.unwrap_or(false))
}

async fn editable(db: &mut PgConnection) -> Result<bool> {
    let source=sqlx::query("select archived,job_count,max_capacity::integer,total_capacity::bigint,staffed,started,upcoming,foreign_offer,
        restricted_enrolment,completion,quizzes,exam_documents,exam_required,ready from private.organisation_schedule_course")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if source.try_get::<i64, _>("job_count")? <= 1 && source.try_get::<i32, _>("max_capacity")? <= 1
    {
        return Ok(true);
    }
    if !(2..=20).contains(&source.try_get::<i64, _>("total_capacity")?)
        || !flag(&source, "staffed")?
        || !flag(&source, "upcoming")?
    {
        return Ok(false);
    }
    for blocked in [
        "archived",
        "foreign_offer",
        "restricted_enrolment",
        "completion",
        "quizzes",
        "exam_documents",
        "exam_required",
        "ready",
    ] {
        if flag(&source, blocked)? {
            return Ok(false);
        }
    }
    let started = flag(&source, "started")?;
    let jobs=sqlx::query("select status::text,capacity::integer,staffed,external_request,offer_slots,course_slots,mismatched_slots
        from private.organisation_schedule_jobs")
        .fetch_all(db).await?;
    for job in &jobs {
        let staffed = job.try_get::<i64, _>("staffed")?;
        let capacity = i64::from(job.try_get::<i32, _>("capacity")?);
        let status = job.try_get::<&str, _>("status")?;
        if staffed > capacity
            || (staffed == capacity && status != "filled")
            || (staffed < capacity && (status != "published" || started))
            || flag(job, "external_request")?
            || flag(job, "mismatched_slots")?
            || job.try_get::<i64, _>("offer_slots")? != job.try_get::<i64, _>("course_slots")?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) async fn read(db: &mut PgConnection, input: Course) -> Result<Value> {
    let key = uuid(input.p_course_run_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.organisation_target", &key).await?;
    let archived: bool =
        sqlx::query_scalar("select archived from private.organisation_company_course")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let rows = sqlx::query(
        "select j.id::text,j.title,j.status::text,j.capacity::integer,j.confirmed,j.actor_jobs,
        j.company_match,j.actor_claim,j.slots,j.started from private.organisation_course_jobs j
        order by j.created_at desc,j.id",
    )
    .fetch_all(&mut *db)
    .await?;
    let mut visible = rows
        .iter()
        .map(|row| {
            let status = row.try_get::<&str, _>("status")?;
            let allowed = !archived
                && matches!(status, "published" | "filled")
                && row.try_get::<i32, _>("capacity")? == 1
                && row.try_get::<i64, _>("confirmed")? == 1
                && !flag(row, "actor_jobs")?
                && !optional_flag(row, "actor_claim")?
                && optional_flag(row, "company_match")?
                && optional_flag(row, "slots")?
                && !optional_flag(row, "started")?;
            Ok((row, allowed))
        })
        .collect::<Result<Vec<_>>>()?;
    let course_editable = if visible.iter().any(|(_, allowed)| *allowed) {
        editable(db).await?
    } else {
        false
    };
    let jobs = visible
        .drain(..)
        .map(|(row, allowed)| {
            Ok(json!({
                "id":row.try_get::<&str,_>("id")?,"title":row.try_get::<&str,_>("title")?,
                "can_request_change":allowed && course_editable,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Value::Array(jobs))
}
