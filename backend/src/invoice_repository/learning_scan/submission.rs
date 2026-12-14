//! The files worker owns admission policy. Every subsequent lease, write
//! and audit statement rechecks the exact bound source facts and the live
//! deadline. A changed extension or review therefore invalidates admission.
use super::{DENIED, PgConnection, Result, Row};
use crate::invoice_repository::{
    exams::extend,
    period::{stamp, utc},
    submission_policy::{assignment_due, may_attempt},
};
use jiff::Timestamp;
use sqlx::postgres::PgRow;

fn time(row: &PgRow, key: &str) -> Result<Option<Timestamp>> {
    row.try_get::<Option<&str>, _>(key)?.map(stamp).transpose()
}
fn assignment(row: &PgRow) -> Result<Timestamp> {
    let limit = row
        .try_get::<Option<i32>, _>("team_limit")?
        .or(row.try_get("base_limit")?)
        .ok_or(DENIED)?;
    if !may_attempt(
        row.try_get("attempt_no")?,
        row.try_get("review_state")?,
        limit,
    ) {
        return Err(DENIED);
    }
    Ok(assignment_due(
        time(row, "base_due")?.ok_or(DENIED)?,
        time(row, "team_due")?,
        time(row, "extension")?,
    ))
}
pub(super) async fn admit(db: &mut PgConnection) -> Result<()> {
    let row=sqlx::query("select w::text as snapshot,w.assignment_id is not null as graded,w.is_exam,
 w.base_due::text,w.team_due::text,w.extension::text,w.base_limit,w.team_limit,w.attempt_no,w.review_state,
 w.starts_at::text,w.ends_at::text,w.extra_minutes,w.required,w.published_at is not null as published,
 w.submitted,w.enabled,clock_timestamp()::text as observed from private.learning_worker_window w")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let now = stamp(row.try_get("observed")?)?;
    let (start, end) = if row.try_get::<bool, _>("graded")? {
        (None, Some(assignment(&row)?))
    } else if row.try_get::<bool, _>("is_exam")? {
        if row.try_get::<Option<bool>, _>("required")? != Some(true)
            || row.try_get::<bool, _>("published")?
            || row.try_get::<bool, _>("submitted")?
        {
            return Err(DENIED);
        }
        let allowance = row.try_get::<Option<i32>, _>("extra_minutes")?.unwrap_or(0);
        if !(0..=480).contains(&allowance) {
            return Err(DENIED);
        }
        let start = time(&row, "starts_at")?.ok_or(DENIED)?;
        let end = extend(time(&row, "ends_at")?.ok_or(DENIED)?, allowance)?;
        (Some(start), Some(end))
    } else {
        if row.try_get::<Option<bool>, _>("enabled")? != Some(true) {
            return Err(DENIED);
        }
        (None, None)
    };
    if start.is_some_and(|at| now < at) || end.is_some_and(|at| now >= at) {
        return Err(DENIED);
    }
    sqlx::query(
        "select set_config('luminovia.scan_window_key',$1,true),
        set_config('luminovia.scan_opens',$2,true),set_config('luminovia.scan_closes',$3,true)",
    )
    .bind(row.try_get::<&str, _>("snapshot")?)
    .bind(start.map(utc).as_deref().unwrap_or("-infinity"))
    .bind(end.map(utc).as_deref().unwrap_or("infinity"))
    .execute(db)
    .await?;
    Ok(())
}
