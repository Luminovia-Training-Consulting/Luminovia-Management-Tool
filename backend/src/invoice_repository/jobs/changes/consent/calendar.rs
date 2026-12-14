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
        for (start, end) in next {
            sqlx::query(crate::invoice_repository::business_activity::CREATED_REPLAN_OFFERS)
                .bind(&jobs[0])
                .bind(time(start)?)
                .bind(time(end)?)
                .execute(&mut *db)
                .await?;
        }
        return Ok(());
    };
    let rows=sqlx::query("select id::text,starts_at::text,ends_at::text,to_jsonb(s)::text as slot from private.replan_courses s order by s.starts_at,s.id limit 61").fetch_all(&mut *db).await?;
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
    for row in bounded(sqlx::query("select course_session_id::text,to_jsonb(s)::text as slot from private.replan_offers s order by s.id limit 50001").fetch_all(&mut *db).await?)?{
 offer_data.entry(text(&row,"course_session_id")?.to_owned()).or_default().push(serde_json::from_str(text(&row,"slot")?).map_err(|_|INVALID)?);
 }
    for row in &rows {
        let t = span(row)?;
        if next.contains(&t) {
            retained.insert(t);
            continue;
        }
        let id = text(row, "id")?;
        let offers = offer_data.get(id).ok_or(STALE)?;
        if offers.len() != jobs.len() {
            return Err(STALE);
        }
        sqlx::query("insert into private.replan_retired(course_session_id,group_id,course_session,offer_sessions) values($1::text::uuid,$2::text::uuid,$3::text::jsonb,$4::text::jsonb)")
 .bind(id).bind(group).bind(text(row,"slot")?).bind(json!(offers).to_string()).execute(&mut *db).await?;
        remove.push(id);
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
    for r in sqlx::query("select id::text,starts_at::text,ends_at::text from private.replan_slots where claim_id=$1::text::uuid and released_at is null order by id limit 61").bind(&c.claim).fetch_all(&mut *db).await?{
 let t=span(&r)?;
 if desired.contains(&t){keep.insert(t);}else{release.push(text(&r,"id")?.to_owned());}
 }
    if !release.is_empty() {
        let n=sqlx::query("update private.replan_slots set released_at=$1::text::timestamptz where id=any($2::text[]::uuid[]) and released_at is null").bind(utc(Timestamp::now())).bind(&release).execute(&mut *db).await?.rows_affected();
        if n != release.len() as u64 {
            return Err(STALE);
        }
        sqlx::query("insert into private.replan_outdated(session_id,amendment_id) select uid,$1::text::uuid from unnest($2::text[]::uuid[]) as input(uid)").bind(amendment).bind(release).execute(&mut *db).await?;
    }
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    for t in desired.into_iter().filter(|s| !keep.contains(s)) {
        starts.push(time(t.0)?);
        ends.push(time(t.1)?);
    }
    if !starts.is_empty() {
        sqlx::query("insert into private.replan_slots(claim_id,lecturer_id,starts_at,ends_at) select $1::text::uuid,$2::text::uuid,a::timestamptz,b::timestamptz from unnest($3::text[],$4::text[]) as x(a,b)").bind(&c.claim).bind(&c.teacher).bind(starts).bind(ends).execute(&mut *db).await?;
    }
    Ok(())
}
