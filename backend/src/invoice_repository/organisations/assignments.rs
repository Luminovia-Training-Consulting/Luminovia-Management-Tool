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

fn confirmations(row: &PgRow) -> Result<usize> {
    Ok(row.try_get::<Vec<String>, _>("confirmations")?.len())
}
async fn editable(db: &mut PgConnection) -> Result<bool> {
    // Every position has positive capacity. One extra row distinguishes an
    // overfull course without loading an unbounded list of related jobs.
    let jobs=sqlx::query("select id::text,status::text,capacity::integer,confirmations,external_request from private.organisation_schedule_jobs limit 21")
        .fetch_all(&mut *db).await?;
    if jobs.len() > 20 {
        return Ok(false);
    }
    let mut total = 0_i64;
    let mut occupied = false;
    for job in &jobs {
        total += i64::from(job.try_get::<i32, _>("capacity")?);
        occupied |= confirmations(job)? != 0;
    }
    if jobs.len() <= 1 && total <= 1 {
        return Ok(true);
    }
    if !(2..=20).contains(&total) || !occupied {
        return Ok(false);
    }
    let source=sqlx::query("select archived,started,upcoming,foreign_offer,
        restricted_enrolment,completion,quizzes,exam_documents,exam_required,ready from private.organisation_schedule_course")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if !flag(&source, "upcoming")? {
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
    for job in &jobs {
        let staffed = confirmations(job)?;
        let capacity =
            usize::try_from(job.try_get::<i32, _>("capacity")?).map_err(|_| super::INVALID)?;
        let status = job.try_get::<&str, _>("status")?;
        if staffed > capacity
            || (staffed == capacity && status != "filled")
            || (staffed < capacity && (status != "published" || started))
            || flag(job, "external_request")?
        {
            return Ok(false);
        }
    }
    // A one-to-one schedule requires one matching token per course slot
    // for every job. Reject duplicates, missing rows and foreign references.
    let mut course = std::collections::HashSet::new();
    let mut offers = std::collections::HashMap::new();
    for job in &jobs {
        offers.insert(
            job.try_get::<&str, _>("id")?,
            std::collections::HashSet::new(),
        );
    }
    let mut slots = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "select job_id::text,slot::text from private.organisation_schedule_slots",
    )
    .fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| slots.as_mut().poll_next(cx)).await {
        let (key, slot) = row?;
        let Some(slot) = slot else { return Ok(false) };
        match key {
            Some(job) => {
                let Some(ids) = offers.get_mut(job.as_str()) else {
                    return Ok(false);
                };
                if !ids.insert(slot) {
                    return Ok(false);
                }
            }
            None => {
                course.insert(slot);
            }
        }
    }
    Ok(offers.values().all(|ids| ids == &course))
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
        "select j.id::text,j.title,j.status::text,j.capacity::integer,j.confirmations,j.actor_jobs,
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
                && confirmations(row)? == 1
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
