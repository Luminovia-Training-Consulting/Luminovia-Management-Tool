//! Confirmed occupancy for operational queues and financial reports.
//! Keep the reader-specific views: finance and job management are distinct grants.
use super::{
    MAX_PAYMENTS, ReadError,
    period::{bounded_rows, stamp},
};
use jiff::Timestamp;
use sqlx::{
    PgConnection, Postgres, Row,
    postgres::{PgArguments, PgRow},
    query::Query,
};
use std::collections::HashMap;

pub(super) const ANALYTICS_TIMES: &str = "select job_id::text as claim_id,starts_at::text from private.analytics_job_times where job_id=any($1::text[]::uuid[])";

pub(super) const CONTROL_TIMES: &str = "select job_id::text as claim_id,starts_at::text from private.control_job_times where job_id=any($1::text[]::uuid[])";

pub(super) struct Offer {
    pub row: PgRow,
    pub start: Timestamp,
    pub free: i64,
}

#[derive(Clone, Copy)]
pub(super) enum Scope {
    Forecast(Timestamp),
    Analytics(Timestamp),
    // A historical staffing queue includes missed deadlines and past starts.
    Control,
}

pub(super) fn before_deadline(raw: Option<&str>, now: Timestamp) -> Result<bool, ReadError> {
    match raw {
        None | Some("infinity") => Ok(true),
        Some("-infinity") => Ok(false),
        Some(at) => Ok(stamp(at)? > now),
    }
}

pub(super) async fn available(
    db: &mut PgConnection,
    query: Query<'_, Postgres, PgArguments>,
    scope: Scope,
    lower: Timestamp,
    upper: Timestamp,
) -> Result<Vec<Offer>, ReadError> {
    // Bound accepted rows after checking the deadline. Old, closed offers
    // must not exhaust the report limit or trigger a schedule lookup.
    let mut candidates = Vec::new();
    let mut rows = query.fetch(&mut *db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        if let Scope::Forecast(now) | Scope::Analytics(now) = scope
            && !before_deadline(row.try_get("claim_deadline")?, now)?
        {
            continue;
        }
        if candidates.len() == MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        candidates.push(row);
    }
    drop(rows);
    // Each query is scoped by the caller's own grant. A later slot in the
    // requested month cannot move an earlier job into this forecast.
    let schedule = match scope {
        Scope::Forecast(_) => {
            "select job_id::text as claim_id,starts_at::text from private.forecast_schedule where job_id=any($1::text[]::uuid[])"
        }
        Scope::Analytics(_) => ANALYTICS_TIMES,
        Scope::Control => CONTROL_TIMES,
    };
    let ids = candidates
        .iter()
        .map(|row| row.try_get::<&str, _>("job_id"))
        .collect::<Result<Vec<_>, _>>()?;
    let starts = super::period::earliest(db, schedule, ids).await?;
    let mut offers = Vec::new();
    let mut index = HashMap::<String, usize>::new();
    for row in candidates {
        let id: &str = row.try_get("job_id")?;
        let Some(&start) = starts.get(id) else {
            continue;
        };
        if start < lower || start >= upper {
            continue;
        }
        if let Scope::Forecast(now) | Scope::Analytics(now) = scope
            && start <= now
        {
            continue;
        }
        let free = row.try_get("capacity")?;
        if index.insert(id.to_owned(), offers.len()).is_some() {
            return Err(ReadError::Invalid);
        }
        offers.push(Offer { row, start, free });
    }
    if offers.is_empty() {
        return Ok(offers);
    }
    let ids = index.keys().map(String::as_str).collect::<Vec<_>>();
    let sql = match scope {
        Scope::Control => {
            "select job_id::text from private.control_taken where job_id=any($1::text[]::uuid[]) limit $2"
        }
        Scope::Forecast(_) => {
            "select job_id::text from private.forecast_positions where job_id=any($1::text[]::uuid[]) limit $2"
        }
        Scope::Analytics(_) => {
            "select job_id::text from private.analytics_taken where job_id=any($1::text[]::uuid[]) limit $2"
        }
    };
    // A confirmed position consumes capacity independently of whether
    // the assignment has a billable slot inside the selected window.
    bounded_rows(db, sqlx::query(sql).bind(ids), |row| {
        let id: &str = row.try_get(0)?;
        let position = *index.get(id).ok_or(ReadError::Invalid)?;
        let offer = &mut offers[position];
        offer.free = offer.free.checked_sub(1).ok_or(ReadError::Invalid)?;
        Ok(())
    })
    .await?;
    offers.retain(|offer| offer.free > 0);
    Ok(offers)
}
