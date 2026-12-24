//! Reviewed openings, invitations and cancellations. Serialize edits on the
//! job before changing a plan. Replays return the original receipt.
use super::{
    super::{canonical::canonical, exchange::publication, period::stamp},
    *,
};
use crate::invoice_repository::single_capacity::SourceExt as _;
use jiff::Timestamp;
mod dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobPublicationActionInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Action {
    p_job_id: String,
    p_request_id: String,
    p_action: String,
    p_expected_version: i32,
    p_payload: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Schedule {
    audience: String,
    opens_at: Option<String>,
    selection_ends_at: Option<String>,
    lecturer_ids: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    lecturer_id: String,
}
fn time(raw: Option<&str>) -> Result<Option<Timestamp>> {
    raw.map(stamp).transpose()
}
pub(super) fn when(raw: Option<&str>) -> Result<Option<Timestamp>> {
    raw.map(|s| {
        let explicit = s.ends_with('Z')
            || s.as_bytes()
                .iter()
                .rev()
                .nth(5)
                .is_some_and(|c| matches!(c, b'+' | b'-'))
                && s.as_bytes().iter().rev().nth(2) == Some(&b':');
        if !explicit {
            return Err(BAD);
        }
        let ts = s.parse::<Timestamp>().map_err(|_| BAD)?;
        if ts.as_nanosecond() % 1000 != 0 {
            return Err(BAD);
        }
        Ok(ts)
    })
    .transpose()
}
pub(super) async fn read(db: &mut PgConnection, p: Job) -> Result<Value> {
    authorize(db, Scope::Manager, false).await?;
    plan(db, &id(&p.p_job_id)?).await
}
async fn plan(db: &mut PgConnection, key: &str) -> Result<Value> {
    let now = Timestamp::now();
    let row = dao::plan(db, key).await?.ok_or(DENIED)?;
    let state = row.state.as_deref();
    let until = time(row.ends_at.as_deref())?;
    let rows = dao::invitees(db, key).await?;
    if rows.len() > 40 {
        return Err(ReadError::TooLarge);
    }
    let mut guests = Vec::with_capacity(rows.len());
    for (id, name, cancelled, accepted) in rows {
        let status = if accepted {
            "accepted"
        } else if cancelled || matches!(state, Some("cancelled" | "blocked")) {
            "cancelled"
        } else if until.is_some_and(|t| t <= now) {
            "expired"
        } else if state == Some("scheduled") {
            "scheduled"
        } else {
            "available"
        };
        guests.push(json!({"id":id,"name":name,"status":status}));
    }
    Ok(json!({"version":row.version,"time_zone":row.zone,
 "can_schedule":row.status=="draft","state":state,"audience":row.audience,
 "opens_at":time(row.opens_at.as_deref())?.map(|t|t.to_string()),"selection_ends_at":until.map(|t|t.to_string()),"invitees":guests}))
}
async fn bump(db: &mut PgConnection, key: &str, version: i32) -> Result<i32> {
    let next = version.checked_add(1).ok_or(STALE)?;
    let capacity = crate::invoice_repository::single_capacity::Source::Publish
        .capacity(db, key)
        .await?;
    let saved = dao::bump(db, key, next, version, capacity)
        .await?
        .ok_or(STALE)?;
    if saved != next {
        return Err(STALE);
    }
    Ok(next)
}
async fn audit(db: &mut PgConnection, key: &str, action: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::MARKET_WRITE_AUDIT
        .record(db, action, key, &details)
        .await?;
    Ok(())
}

async fn publish_now(
    db: &mut PgConnection,
    key: &str,
    worker: &str,
    version: i32,
    job: &dao::JobLock,
    checked: Option<&crate::invoice_repository::scheduled::OrderedSlots>,
) -> Result<()> {
    let claims = dao::claim_statuses(db, key).await?;
    let count = super::super::period::bounded(claims)?.into_iter();
    let history = count.len() > 0;
    let staffed = count.filter(|s| s == "confirmed").count();
    if history && staffed == 0 {
        return Err(BAD);
    }
    if staffed > 0 {
        if job.course_run_id.is_none() {
            return Err(BAD);
        }
        publication::staffed_start(db, key, checked).await?;
    }
    let status = if staffed >= job.capacity as usize {
        "filled"
    } else {
        "published"
    };
    let next = version.checked_add(1).ok_or(STALE)?;
    crate::invoice_repository::authoring::offer(db, key, status).await?;
    let capacity = crate::invoice_repository::single_capacity::Source::Publish
        .capacity(db, key)
        .await?;
    let updated = dao::update_offer(db, key, status, next, version, capacity).await?;
    crate::invoice_repository::authoring::clear(db).await?;
    if !updated {
        return Err(STALE);
    }
    audit(
        db,
        key,
        "job.lifecycle.published",
        json!({"source_job_id":key,"reason":"","prior_version":version}),
    )
    .await?;
    let payload = json!({"job_id":key,"action":"published","version":version,"values":{}});
    dao::record_action(db, worker, &payload, key).await?;
    Ok(())
}
async fn schedule(
    db: &mut PgConnection,
    key: &str,
    job: &dao::JobLock,
    mut s: Schedule,
    exists: bool,
) -> Result<()> {
    if s.lecturer_ids.len() > 40
        || !matches!(s.audience.as_str(), "marketplace" | "priority" | "selected")
    {
        return Err(BAD);
    }
    for lecturer in &mut s.lecturer_ids {
        *lecturer = id(lecturer)?;
    }
    s.lecturer_ids.sort_unstable();
    s.lecturer_ids.dedup();
    let opens = when(s.opens_at.as_deref())?;
    let cutoff = when(s.selection_ends_at.as_deref())?;
    // A selected audience already requires the entire locked schedule.
    // Keep the index-only lookup for plans without candidate validation.
    let checked = if s.lecturer_ids.is_empty() {
        None
    } else {
        Some(candidates::validate(db, key, &s.lecturer_ids).await?)
    };
    let first = if let Some(slots) = &checked {
        slots.times.first().ok_or(BAD)?.0
    } else {
        dao::first_start(db, key).await?.ok_or(BAD)?
    };
    let deadline = time(job.deadline.as_deref())?.unwrap_or(first);
    let last = deadline.min(first);
    let market = s.audience == "marketplace";
    let now = Timestamp::now();
    let at = opens.unwrap_or(now);
    if opens.is_some_and(|t| t <= now)
        || at >= last
        || deadline > first
        || (market && (cutoff.is_some() || !s.lecturer_ids.is_empty()))
        || (!market && (cutoff.is_none_or(|t| t <= at || t > last) || s.lecturer_ids.is_empty()))
    {
        return Err(BAD);
    }
    let version = bump(db, key, job.version).await?;
    let worker = dao::save_plan(
        db,
        key,
        exists,
        dao::ScheduledPlan {
            version,
            audience: s.audience,
            opens: at.to_string(),
            cutoff: cutoff.map(|t| t.to_string()),
            worker: crate::invoice_repository::request_keys::fresh()?,
        },
    )
    .await?;
    dao::replace_guests(db, key, exists, s.lecturer_ids).await?;
    if opens.is_none() {
        if cutoff.is_some_and(|t| t <= Timestamp::now()) {
            return Err(BAD);
        }
        dao::set_plan_state(db, key, if market { "released" } else { "active" }).await?;
        publish_now(db, key, &worker, version, job, checked.as_ref()).await?;
    }
    Ok(())
}

pub(super) async fn apply(db: &mut PgConnection, p: Action) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    let key = id(&p.p_job_id)?;
    let req = id(&p.p_request_id)?;
    if !p.p_payload.is_object() || canonical(&p.p_payload).len() > 4096 {
        return Err(BAD);
    }
    let input =
        json!({"action":p.p_action,"job":key,"version":p.p_expected_version,"payload":p.p_payload});
    dao::lock_request(db, &req).await?;
    if let Some((old, receipt)) = dao::request(db, &req).await? {
        if serde_json::from_str::<Value>(&old).map_err(|_| INVALID)? != input {
            return Err(BAD);
        }
        return serde_json::from_str(&receipt).map_err(|_| INVALID);
    }
    let job = dao::lock_job(db, &key).await?.ok_or(DENIED)?;
    let version = job.version;
    if version != p.p_expected_version {
        return Err(STALE);
    }
    let draft = job.status == "draft";
    let prior = dao::lock_plan(db, &key).await?;
    let state = prior.as_ref().map(|plan| plan.state.as_str());
    match p.p_action.as_str() {
        "schedule" if draft && !matches!(state, Some("scheduled" | "active")) => {
            schedule(
                db,
                &key,
                &job,
                serde_json::from_value(p.p_payload).map_err(|_| BAD)?,
                prior.is_some(),
            )
            .await?;
        }
        "cancel"
            if p.p_payload == json!({})
                && (state == Some("scheduled") || draft && state == Some("active")) =>
        {
            dao::set_plan_state(db, &key, "cancelled").await?;
            bump(db, &key, version).await?;
        }
        "cancel_invitation" if matches!(state, Some("scheduled" | "active")) => {
            let Target { lecturer_id } = serde_json::from_value(p.p_payload).map_err(|_| BAD)?;
            let target = id(&lecturer_id)?;
            let row = prior.as_ref().ok_or(BAD)?;
            if time(row.ends_at.as_deref())?.is_none_or(|t| t <= Timestamp::now()) {
                return Err(BAD);
            }
            if state == Some("scheduled") && row.version != version {
                return Err(STALE);
            }
            let cancelled_at = jiff::Timestamp::now().to_string();
            if !dao::cancel_guest(db, &key, &target, cancelled_at).await? {
                return Err(BAD);
            }
            let next = bump(db, &key, version).await?;
            dao::update_plan_version(db, &key, next).await?;
        }
        _ => return Err(BAD),
    }
    let result = plan(db, &key).await?;
    audit(
        db,
        &key,
        &format!("job.publication.{}", p.p_action),
        json!({"job_version":result["version"],"state":result["state"]}),
    )
    .await?;
    dao::record_request(db, &req, &key, &input, &result).await?;
    Ok(result)
}
