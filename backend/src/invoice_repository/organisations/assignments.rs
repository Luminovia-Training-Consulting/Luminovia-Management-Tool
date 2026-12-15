//! List the company's own linked positions with the same change prerequisites
//! as the request desk. Confirmed staff identities and prices stay private.
use super::{DENIED, Result, context, uuid};
use crate::invoice_repository::period::stamp;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::HashMap;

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

// One extra job and one extra assignment detect over-capacity. Read only
// the scoped tokens, so the same query supplies both staffing checks
// without another round trip. At most 21 × 21 rows reach this stream.
type Staffing = HashMap<String, usize>;
fn confirmations(counts: &Staffing, row: &PgRow) -> Result<usize> {
    Ok(counts
        .get(row.try_get::<&str, _>("id")?)
        .copied()
        .unwrap_or_default())
}
async fn editable(db: &mut PgConnection, observed: Timestamp) -> Result<Option<Staffing>> {
    let mut counts = Staffing::new();
    let mut jobs = Vec::new();
    {
        let mut stream = sqlx::query(
            "select j.id::text,j.status::text,j.capacity::integer,j.external_request,
             c.job_id::text confirmation
             from (select id,status,capacity,external_request
                   from private.organisation_schedule_jobs limit 21) j
             left join private.organisation_confirmed_slots c on c.job_id=j.id",
        )
        .fetch(&mut *db);
        while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            let row = row?;
            let id = row.try_get::<String, _>("id")?;
            let filled = usize::from(row.try_get::<Option<&str>, _>("confirmation")?.is_some());
            match counts.entry(id) {
                std::collections::hash_map::Entry::Occupied(mut n) => *n.get_mut() += filled,
                std::collections::hash_map::Entry::Vacant(n) => {
                    n.insert(filled);
                    jobs.push(row);
                }
            }
        }
    }
    if jobs.len() > 20 {
        return Ok(None);
    }
    let mut total = 0_i64;
    let mut occupied = false;
    for job in &jobs {
        total += i64::from(job.try_get::<i32, _>("capacity")?);
        occupied |= confirmations(&counts, job)? != 0;
    }
    if jobs.len() <= 1 && total <= 1 {
        return Ok(Some(counts));
    }
    if !(2..=20).contains(&total) || !occupied {
        return Ok(None);
    }
    let source = sqlx::query(
        "select archived,first_start::text,last_start::text,
         foreign_offer,completed,active,premium,certificates,attempts,documents,exam,ready
         from private.organisation_schedule_facts",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let Some(last) = source.try_get::<Option<&str>, _>("last_start")? else {
        return Ok(None);
    };
    if stamp(last)? <= observed {
        return Ok(None);
    }
    if flag(&source, "archived")?
        || flag(&source, "foreign_offer")?
        || flag(&source, "certificates")?
        || flag(&source, "ready")?
        || crate::invoice_repository::jobs::changes::restricted(&source)?
    {
        return Ok(None);
    }
    let started = stamp(source.try_get("first_start")?)? <= observed;
    for job in &jobs {
        let staffed = confirmations(&counts, job)?;
        let capacity =
            usize::try_from(job.try_get::<i32, _>("capacity")?).map_err(|_| super::INVALID)?;
        let status = job.try_get::<&str, _>("status")?;
        if staffed > capacity
            || (staffed == capacity && status != "filled")
            || (staffed < capacity && (status != "published" || started))
            || flag(job, "external_request")?
        {
            return Ok(None);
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
        let Some(slot) = slot else { return Ok(None) };
        match key {
            Some(job) => {
                let Some(ids) = offers.get_mut(job.as_str()) else {
                    return Ok(None);
                };
                if !ids.insert(slot) {
                    return Ok(None);
                }
            }
            None => {
                course.insert(slot);
            }
        }
    }
    Ok(offers.values().all(|ids| ids == &course).then_some(counts))
}

pub(super) async fn read(db: &mut PgConnection, input: Course) -> Result<Value> {
    let key = uuid(input.p_course_run_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.organisation_target", &key).await?;
    // Refresh the reader after rolling out the API. Detect the installed
    // projection in the existing membership read, without an extra round trip.
    let archived: bool =
        sqlx::query_scalar("select archived from private.organisation_company_course")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let rows = sqlx::query(
        "select j.id::text,j.title,j.status::text,j.capacity::integer,j.actor_jobs,
         j.company_match,j.actor_claim,j.first_active_start::text
         from private.organisation_course_jobs j order by j.created_at desc,j.id",
    )
    .fetch_all(&mut *db)
    .await?;
    let observed = Timestamp::now();
    let visible = rows
        .iter()
        .map(|row| {
            let status = row.try_get::<&str, _>("status")?;
            let allowed = !archived
                && matches!(status, "published" | "filled")
                && row.try_get::<i32, _>("capacity")? == 1
                && !flag(row, "actor_jobs")?
                && !optional_flag(row, "actor_claim")?
                && optional_flag(row, "company_match")?
                && row
                    .try_get::<Option<&str>, _>("first_active_start")?
                    .map(stamp)
                    .transpose()?
                    .is_some_and(|start| start > observed);
            Ok((row, allowed))
        })
        .collect::<Result<Vec<_>>>()?;
    let counts = if visible.iter().any(|(_, allowed)| *allowed) {
        editable(db, observed).await?
    } else {
        None
    };
    let jobs = visible
        .into_iter()
        .map(|(row, allowed)| {
            let id = row.try_get::<&str, _>("id")?;
            let exactly_one = counts.as_ref().and_then(|counts| counts.get(id)) == Some(&1);
            Ok(json!({
                "id":id,"title":row.try_get::<&str,_>("title")?,
                "can_request_change":allowed && exactly_one,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Value::Array(jobs))
}
