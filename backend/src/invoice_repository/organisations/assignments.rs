//! List the company's own linked positions with the same change prerequisites
//! as the request desk. Confirmed staff identities and prices stay private.
use super::{DENIED, Result, context, uuid};
use crate::invoice_repository::{jobs::changes, period::stamp};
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
            "select j.id::text,j.status::text,j.capacity::integer,j.requested,j.request_kind_matches,j.request_run_matches,
             c.job_id::text confirmation
             from (select id,status,capacity,requested,request_kind_matches,request_run_matches
                   from private.organisation_offer_facts limit $1) j
             left join private.organisation_confirmed_slots c on c.job_id=j.id",
        )
        .bind((changes::MAX_GROUP + 1) as i64)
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
    if jobs.len() > changes::MAX_GROUP {
        return Ok(None);
    }
    let mut group = changes::GroupCapacity::default();
    for job in &jobs {
        group.include(job.try_get("capacity")?, confirmations(&counts, job)?);
    }
    if group.single() {
        return Ok(Some(counts));
    }
    if !group.editable() {
        return Ok(None);
    }
    let source = sqlx::query(
        "select archived,
         foreign_offer,completed,active,premium,certificates,attempts,documents,exam,ready
         from private.organisation_schedule_state",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if flag(&source, "archived")?
        || flag(&source, "foreign_offer")?
        || flag(&source, "certificates")?
        || flag(&source, "ready")?
        || changes::restricted(&source)?
    {
        return Ok(None);
    }
    for job in &jobs {
        if changes::external_request(job)? {
            return Ok(None);
        }
    }
    let mut phase = changes::SchedulePhase::default();
    // Each distinct session needs the course bit and exactly one bit for
    // every offer. Keep one map independent of database row order.
    const COURSE: u32 = 1;
    const _: () = assert!(changes::MAX_GROUP < u32::BITS as usize);
    let mut expected = COURSE;
    let mut offers = HashMap::with_capacity(jobs.len());
    for (index, job) in jobs.iter().enumerate() {
        let bit = 1_u32 << (index + 1);
        expected |= bit;
        offers.insert(job.try_get::<&str, _>("id")?, bit);
    }
    let mut coverage = HashMap::<[u8; 16], u32>::new();
    let mut slots = sqlx::query(
        "select job_id::text,slot::text,starts_at::text from private.organisation_schedule_slots",
    )
    .fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| slots.as_mut().poll_next(cx)).await {
        let row = row?;
        let Some(slot) = row.try_get::<Option<&str>, _>("slot")? else {
            return Ok(None);
        };
        let slot = crate::invoice_repository::parse_uuid_bytes(slot).map_err(|_| DENIED)?;
        let bit = match row.try_get::<Option<&str>, _>("job_id")? {
            Some(job) => {
                let Some(&bit) = offers.get(job) else {
                    return Ok(None);
                };
                bit
            }
            None => {
                phase.observe(stamp(row.try_get("starts_at")?)?, observed);
                COURSE
            }
        };
        let seen = coverage.entry(slot).or_default();
        if *seen & bit != 0 {
            return Ok(None);
        }
        *seen |= bit;
        if coverage.len() > crate::invoice_repository::MAX_PAYMENTS {
            return Ok(None);
        }
    }
    if !phase.upcoming || coverage.values().any(|bits| *bits != expected) {
        return Ok(None);
    }
    for job in &jobs {
        if !changes::staffing_allows_change(
            job.try_get("capacity")?,
            confirmations(&counts, job)?,
            job.try_get("status")?,
            phase.started,
        ) {
            return Ok(None);
        }
    }
    Ok(Some(counts))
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
        "select j.id::text,j.title,j.status::text,j.capacity::integer,j.actor_jobs
         from private.organisation_course_jobs_v2 j order by j.created_at desc,j.id",
    )
    .fetch_all(&mut *db)
    .await?;
    use crate::invoice_repository::{amendments, period};
    let mut selected = HashMap::<String, (bool, bool, String)>::new();
    period::bounded_rows(db, sqlx::query(amendments::ORG_CLAIMS), |row| {
        let job: &str = row.try_get("job_id")?;
        let id: &str = row.try_get("claim_id")?;
        if selected
            .get(job)
            .is_none_or(|(_, _, old)| id < old.as_str())
        {
            selected.insert(
                job.to_owned(),
                (
                    optional_flag(&row, "company_match")?,
                    optional_flag(&row, "actor_claim")?,
                    id.to_owned(),
                ),
            );
        }
        Ok(())
    })
    .await?;
    let claim_ids = selected.values().map(|(_, _, id)| id.as_str()).collect();
    let first_active = period::earliest(db, amendments::ORG_STARTS, claim_ids).await?;
    let observed = Timestamp::now();
    let visible = rows
        .iter()
        .map(|row| {
            let status = row.try_get::<&str, _>("status")?;
            let id: &str = row.try_get("id")?;
            let choice = selected.get(id);
            let allowed = !archived
                && matches!(status, "published" | "filled")
                && row.try_get::<i32, _>("capacity")? == 1
                && !flag(row, "actor_jobs")?
                && choice.is_some_and(|(company, actor, _)| *company && !*actor)
                && choice
                    .and_then(|(_, _, claim)| first_active.get(claim))
                    .is_some_and(|start| *start > observed);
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
