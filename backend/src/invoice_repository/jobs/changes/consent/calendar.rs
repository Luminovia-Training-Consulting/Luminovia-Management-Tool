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
        for (sql, n) in [
            (
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_REPLAN_COURSES,
                1,
            ),
            (
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_REPLAN_OFFERS,
                jobs,
            ),
        ] {
            if sqlx::query(sql)
                .bind(time(t.0)?)
                .bind(time(t.1)?)
                .bind(key)
                .execute(&mut *db)
                .await?
                .rows_affected()
                != n
            {
                return Err(STALE);
            }
        }
    }
    webhooks::finish_one(db, run, Some(webhooks::Notice::Schedule)).await
}

pub(super) async fn plan(db: &mut PgConnection, c: &Case) -> Result<()> {
    let next = spans(&c.proposed["sessions"], true)?;
    let jobs = sqlx::query_scalar::<_, String>(
        "select id::text from private.replan_jobs order by id limit 21",
    )
    .fetch_all(&mut *db)
    .await?;
    if jobs.is_empty() || jobs.len() > 20 {
        return Err(STALE);
    }
    let Some(run) = c.original["course_run_id"].as_str() else {
        if jobs.len() != 1 {
            return Err(STALE);
        }
        sqlx::query(crate::invoice_repository::business_activity::DELETED_REPLAN_OFFERS)
            .bind(&jobs[0])
            .execute(&mut *db)
            .await?;
        let starts = next
            .iter()
            .map(|(start, _)| time(*start))
            .collect::<Result<Vec<_>>>()?;
        let ends = next
            .iter()
            .map(|(_, end)| time(*end))
            .collect::<Result<Vec<_>>>()?;
        let inserted =
            sqlx::query(crate::invoice_repository::business_activity::CREATED_REPLAN_OFFERS)
                .bind(&jobs[0])
                .bind(starts)
                .bind(ends)
                .execute(&mut *db)
                .await?
                .rows_affected();
        if inserted != next.len() as u64 {
            return Err(STALE);
        }
        return Ok(());
    };
    let rows=sqlx::query("select id::text,course_run_id::text,starts_at::text,ends_at::text from private.replan_courses s order by s.starts_at,s.id limit 61").fetch_all(&mut *db).await?;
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
    let offer_rows = bounded(
        sqlx::query(
            "select id::text,job_id::text,course_session_id::text,starts_at::text,ends_at::text
         from private.replan_offers s order by s.id limit 50001",
        )
        .fetch_all(&mut *db)
        .await?,
    )?;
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
        let written=sqlx::query("insert into private.replan_retired(course_session_id,group_id,course_session,offer_sessions)
            select s.id,$2::text::uuid,s.course::jsonb,s.offers::jsonb
            from unnest($1::text[]::uuid[],$3::text[],$4::text[]) s(id,course,offers)")
            .bind(&remove).bind(group).bind(courses).bind(snapshots)
            .execute(&mut *db).await?.rows_affected();
        if written != remove.len() as u64 {
            return Err(STALE);
        }
    }
    webhooks::arm(db, webhooks::Write::Sessions).await?;
    if !remove.is_empty() {
        for (sql, n) in [
            (
                crate::invoice_repository::business_activity::DELETED_REPLAN_OFFERS_2,
                jobs.len(),
            ),
            (
                crate::invoice_repository::business_activity::DELETED_REPLAN_COURSES,
                1,
            ),
        ] {
            if sqlx::query(sql)
                .bind(&remove)
                .execute(&mut *db)
                .await?
                .rows_affected()
                != (n * remove.len()) as u64
            {
                return Err(STALE);
            }
        }
    }
    for t in next.into_iter().filter(|s| !retained.contains(s)) {
        let id = sqlx::query_scalar::<_, String>(
            crate::invoice_repository::business_activity::CREATED_REPLAN_COURSES,
        )
        .bind(run)
        .bind(time(t.0)?)
        .bind(time(t.1)?)
        .fetch_one(&mut *db)
        .await?;
        sqlx::query(crate::invoice_repository::business_activity::CREATED_REPLAN_OFFERS_2)
            .bind(id)
            .bind(time(t.0)?)
            .bind(time(t.1)?)
            .execute(&mut *db)
            .await?;
    }
    webhooks::finish_one(db, run, Some(webhooks::Notice::Schedule)).await
}

pub(super) async fn assign(db: &mut PgConnection, c: &Case, amendment: &str) -> Result<()> {
    let desired = spans(&c.proposed["sessions"], true)?;
    let mut keep = BTreeSet::new();
    let mut release = Vec::new();
    let active=sqlx::query("select id::text,starts_at::text,ends_at::text from private.replan_slots where claim_id=$1::text::uuid and released_at is null order by id limit 61").bind(&c.claim).fetch_all(&mut *db).await?;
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
        let n=sqlx::query("update private.replan_slots set released_at=$1::text::timestamptz where id=any($2::text[]::uuid[]) and released_at is null").bind(utc(Timestamp::now())).bind(&release).execute(&mut *db).await?.rows_affected();
        if n != release.len() as u64 {
            return Err(STALE);
        }
        sqlx::query("insert into private.replan_outdated(session_id,amendment_id) select uid,$1::text::uuid from unnest($2::text[]::uuid[]) as input(uid)").bind(amendment).bind(release).execute(&mut *db).await?;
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
