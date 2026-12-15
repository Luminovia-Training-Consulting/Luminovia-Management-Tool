//! Final admission after the command locked the lecturer and the offer.
//! Also run on directed handovers and recorded assignments, which do not
//! pass through ordinary marketplace eligibility.
use super::{
    ReadError,
    period::{stamp, utc},
};
use jiff::Timestamp;
use sqlx::{PgConnection, Row, postgres::PgRow};
type Result<T> = std::result::Result<T, ReadError>;

fn flag(row: &PgRow, key: &str) -> Result<bool> {
    Ok(row.try_get::<Option<bool>, _>(key)?.unwrap_or(false))
}
fn value<'a>(row: &'a PgRow, key: &str) -> Result<Option<&'a str>> {
    Ok(row.try_get(key)?)
}
fn admission(
    row: &PgRow,
    now: Timestamp,
    first: Option<Timestamp>,
    prior: bool,
) -> Result<Option<Timestamp>> {
    if flag(row, "rejected")? || flag(row, "blocked")? {
        return Err(ReadError::Denied);
    }
    let accepted = flag(row, "accepted")?;
    if !accepted
        && (flag(row, "internal_course")? || flag(row, "own_lecturers_only")?)
        && !flag(row, "direct_staffing")?
        && !flag(row, "roster")?
    {
        return Err(ReadError::Denied);
    }
    let mut until = None;
    if !accepted
        && matches!(
            value(row, "status")?,
            Some("published" | "filled" | "archived")
        )
    {
        let selection = super::audience::Audience::at(
            value(row, "state")?,
            value(row, "audience")?,
            value(row, "selection_ends_at")?,
            now,
        )?;
        if !selection.allows(flag(row, "invited")?) {
            return Err(ReadError::Denied);
        }
        until = selection.expires();
    }
    if !flag(row, "training")? {
        return Ok(until);
    }
    if value(row, "status")? != Some("published")
        || !flag(row, "authorized_publication")?
        || flag(row, "provisional")?
    {
        return Err(ReadError::Denied);
    }
    for deadline in [value(row, "claim_deadline")?.map(stamp).transpose()?, first]
        .into_iter()
        .flatten()
    {
        if deadline <= now {
            return Err(ReadError::Denied);
        }
        until = Some(until.map_or(deadline, |t| t.min(deadline)));
    }
    let completed = match value(row, "qualification")? {
        Some("completed") => true,
        Some("qualified") => false,
        _ => return Err(ReadError::Denied),
    };
    if completed && flag(row, "self_teacher")? {
        return Ok(until);
    }
    if !flag(row, "manager")? || !flag(row, "approved")? || (!completed && prior) {
        return Err(ReadError::Denied);
    }
    Ok(until)
}

pub const CLAIM_WINDOWS:&str = "select occupied,rejected,blocked,accepted,internal_course,own_lecturers_only,direct_staffing,roster,
        status,state,audience,selection_ends_at::text,invited,training,authorized_publication,provisional,
        claim_deadline::text,qualification,self_teacher,manager,approved,
        commissioned,starts_at::text,prior_end::text from private.claim_rule_windows";

pub(super) async fn check(
    db: &mut PgConnection,
    job: &str,
    person: &str,
    request: &str,
    allocation: bool,
) -> Result<()> {
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended($2::text::uuid::text,0)),
        set_config('luminovia.claim_job',$1::text::uuid::text,true),
        set_config('luminovia.claim_person',$2::text::uuid::text,true),
        set_config('luminovia.claim_request',$3::text::uuid::text,true)",
    )
    .bind(job)
    .bind(person)
    .bind(request)
    .execute(&mut *db)
    .await?;
    // Take the job mutex before the membership read, including for recorded
    // courses. A released or cancelled claim does not occupy a position.
    sqlx::query("select id from private.claim_rule_locked_job for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(ReadError::Denied)?;
    let mut windows = sqlx::query(CLAIM_WINDOWS).fetch(&mut *db);
    let mut facts = None;
    let mut first: Option<Timestamp> = None;
    let mut last: Option<Timestamp> = None;
    while let Some(row) = std::future::poll_fn(|cx| windows.as_mut().poll_next(cx)).await {
        let row = row?;
        if let Some(start) = value(&row, "starts_at")?.map(stamp).transpose()? {
            first = Some(first.map_or(start, |old| old.min(start)));
        }
        last = last.max(value(&row, "prior_end")?.map(stamp).transpose()?);
        facts = Some(row);
    }
    drop(windows);
    let row = facts.ok_or(ReadError::Denied)?;
    let checked_at = Timestamp::now();
    if flag(&row, "occupied")? {
        return Err(ReadError::Conflict);
    }
    // The import and recorded-course commands create zero-fee internal
    // assignments. Only allocation computes a commercial quote and ledger.
    if !allocation && flag(&row, "commissioned")? {
        return Err(ReadError::Conflict);
    }
    let deadline = admission(
        &row,
        checked_at,
        first,
        last.is_some_and(|end| end > checked_at),
    )?
    .map(utc)
    .unwrap_or_default();
    sqlx::query(
        "select set_config('luminovia.claim_checked','rust-v2',true),
        set_config('luminovia.claim_until',$1,true),set_config('luminovia.claim_ledger',$2,true)",
    )
    .bind(deadline)
    .bind(if allocation { "rust-v1" } else { "internal" })
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn clear(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select set_config('luminovia.claim_checked','',true),set_config('luminovia.claim_until','',true),
        set_config('luminovia.claim_ledger','',true),set_config('luminovia.claim_job','',true),
        set_config('luminovia.claim_person','',true),set_config('luminovia.claim_request','',true)").execute(db).await?;
    Ok(())
}
