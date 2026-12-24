mod wire_read_dao;
mod write_dao;

use super::*;
use crate::invoice_repository::{exchange::schedule as spans, schedule_webhooks as webhooks};
use std::collections::BTreeMap;
use validation::time;
type Span = (i64, i64);
fn span(r: &PgRow) -> Result<Span> {
    Ok((
        stamp(text(r, "starts_at")?)?.as_microsecond(),
        stamp(text(r, "ends_at")?)?.as_microsecond(),
    ))
}

// Keep the shape and UTC representation of existing amendment evidence.
// Explicit fields prevent future additions to either view from leaking into
// the historical snapshot.
fn session(r: &PgRow) -> Result<Value> {
    use crate::invoice_repository::records::instant;
    Ok(json!({"id":text(r,"id")?,
        "starts_at":instant(text(r,"starts_at")?)?,
        "ends_at":instant(text(r,"ends_at")?)?}))
}

// Reuse linked session identities when moving dates. Choose a free target
// on every step so even a chain of adjacent moves respects exclusion rules.
async fn shift(
    db: &mut PgConnection,
    run: &str,
    rows: &[PgRow],
    next: &[Span],
    jobs: u64,
) -> Result<()> {
    let mut pending = BTreeMap::new();
    for (r, desired) in rows.iter().zip(next) {
        let old = span(r)?;
        if old != *desired {
            pending.insert(text(r, "id")?, (old, *desired));
        }
    }
    if pending.is_empty() {
        return Ok(());
    }
    webhooks::arm(db, webhooks::Write::Sessions).await?;
    while !pending.is_empty() {
        let key = *pending
            .iter()
            .find(|(k, (_, t))| {
                !pending
                    .iter()
                    .any(|(id, (other, _))| k != &id && other.0 < t.1 && other.1 > t.0)
            })
            .ok_or(STALE)?
            .0;
        let (_, t) = pending.remove(key).ok_or(STALE)?;
        if !write_dao::shift(db, key, time(t.0)?, time(t.1)?, jobs).await? {
            return Err(STALE);
        }
    }
    webhooks::finish_one(db, run, Some(webhooks::Notice::Schedule)).await
}

pub(super) async fn plan(db: &mut PgConnection, c: &Case) -> Result<()> {
    let next = spans(&c.proposed["sessions"], true)?;
    let jobs = crate::invoice_repository::projection_dao::replan_jobs_by_id()
        .scalar_all::<String>(&mut *db)
        .await?;
    if jobs.is_empty() || jobs.len() > 20 {
        return Err(STALE);
    }
    let Some(run) = c.original["course_run_id"].as_str() else {
        if jobs.len() != 1 {
            return Err(STALE);
        }
        let starts = next
            .iter()
            .map(|(start, _)| time(*start))
            .collect::<Result<Vec<_>>>()?;
        let ends = next
            .iter()
            .map(|(_, end)| time(*end))
            .collect::<Result<Vec<_>>>()?;
        let inserted = write_dao::replace_offers(db, &jobs[0], starts, ends).await?;
        if inserted != next.len() as u64 {
            return Err(STALE);
        }
        return Ok(());
    };
    let rows = wire_read_dao::courses(&mut *db).await?;
    if rows.is_empty() || rows.len() > 60 {
        return Err(STALE);
    }
    if rows.len() == next.len() {
        return shift(db, run, &rows, &next, jobs.len() as u64).await;
    }
    let group = c.group.as_ref().unwrap_or(&c.key);
    let mut remove = Vec::new();
    let mut retained = BTreeSet::new();
    let mut offer_data = BTreeMap::<String, Vec<Value>>::new();
    let offer_rows = bounded(wire_read_dao::offers(&mut *db).await?)?;
    for row in &offer_rows {
        let course = optional(row, "course_session_id")?.ok_or(STALE)?;
        let mut item = session(row)?;
        item["job_id"] = json!(text(row, "job_id")?);
        item["course_session_id"] = json!(course);
        offer_data.entry(course.to_owned()).or_default().push(item);
    }
    let mut courses = Vec::new();
    let mut snapshots = Vec::new();
    for row in &rows {
        let t = span(row)?;
        if next.contains(&t) {
            retained.insert(t);
            continue;
        }
        let id = text(row, "id")?;
        let offers = offer_data.get(id).ok_or(STALE)?;
        let covered = offers
            .iter()
            .filter_map(|v| v["job_id"].as_str())
            .collect::<BTreeSet<_>>();
        if !text(row, "course_run_id")?.eq_ignore_ascii_case(run)
            || offers.len() != jobs.len()
            || covered.len() != jobs.len()
            || !jobs.iter().all(|j| covered.contains(j.as_str()))
        {
            return Err(STALE);
        }
        let mut course = session(row)?;
        course["course_run_id"] = json!(text(row, "course_run_id")?);
        courses.push(course.to_string());
        snapshots.push(serde_json::to_string(offers).map_err(|_| INVALID)?);
        remove.push(id);
    }
    // One statement for the complete group. All per-row scope checks remain
    // on the same restricted view as the original individual inserts.
    if !remove.is_empty() {
        let written = write_dao::retire(db, &remove, group, courses, snapshots).await?;
        if written != remove.len() as u64 {
            return Err(STALE);
        }
    }
    webhooks::arm(db, webhooks::Write::Sessions).await?;
    if !remove.is_empty() && !write_dao::delete_sessions(db, &remove, jobs.len()).await? {
        return Err(STALE);
    }
    for t in next.into_iter().filter(|s| !retained.contains(s)) {
        if write_dao::append(db, run, time(t.0)?, time(t.1)?).await? != jobs.len() as u64 {
            return Err(STALE);
        }
    }
    webhooks::finish_one(db, run, Some(webhooks::Notice::Schedule)).await
}

pub(super) async fn assign(db: &mut PgConnection, c: &Case, amendment: &str) -> Result<()> {
    let desired = spans(&c.proposed["sessions"], true)?;
    let mut keep = BTreeSet::new();
    let mut release = Vec::new();
    let active = wire_read_dao::active_slots(&mut *db, &c.claim).await?;
    if active.len() > 60 {
        return Err(STALE);
    }
    for r in &active {
        let t = span(r)?;
        if desired.contains(&t) {
            keep.insert(t);
        } else {
            release.push(text(r, "id")?.to_owned());
        }
    }
    if !release.is_empty() {
        let n = wire_read_dao::release_slots(&mut *db, utc(Timestamp::now()), &release).await?;
        if n != release.len() as u64 {
            return Err(STALE);
        }
        if write_dao::supersede(db, amendment, release).await? != n {
            return Err(STALE);
        }
    }
    let slots = desired
        .into_iter()
        .filter(|s| !keep.contains(s))
        .map(|(a, b)| Ok((time(a)?, time(b)?)))
        .collect::<Result<Vec<_>>>()?;
    crate::invoice_repository::slot_write::Target::Consent
        .write(db, &c.claim, &c.teacher, slots)
        .await?;
    Ok(())
}
