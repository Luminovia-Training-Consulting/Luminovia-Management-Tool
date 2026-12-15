//! Shared booking cutoff and capacity for the two financial reports.
//! Keep the reader-specific views: finance and job management are distinct grants.
use super::{MAX_PAYMENTS, ReadError, period::stamp};
use jiff::Timestamp;
use sqlx::{
    PgConnection, Postgres, Row,
    postgres::{PgArguments, PgRow},
    query::Query,
};
use std::collections::HashMap;

pub(super) enum Scope {
    Forecast,
    Analytics,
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
    now: Timestamp,
) -> Result<Vec<(PgRow, i64)>, ReadError> {
    // Bound accepted rows after checking the deadline. Old, closed offers
    // must not exhaust the report limit or trigger a schedule lookup.
    let mut offers = Vec::new();
    let mut rows = query.fetch(&mut *db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        if !before_deadline(row.try_get("claim_deadline")?, now)?
            || stamp(row.try_get("starts_at")?)? <= now
        {
            continue;
        }
        if offers.len() == MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        offers.push(row);
    }
    drop(rows);
    if offers.is_empty() {
        return Ok(Vec::new());
    }
    let ids = offers
        .iter()
        .map(|r| r.try_get::<&str, _>("job_id"))
        .collect::<Result<Vec<_>, _>>()?;
    let sql = match scope {
        Scope::Forecast => {
            "select job_id::text from private.forecast_positions where job_id=any($1::text[]::uuid[]) limit $2"
        }
        Scope::Analytics => {
            "select job_id::text from private.analytics_taken where job_id=any($1::text[]::uuid[]) limit $2"
        }
    };
    let mut positions = sqlx::query_scalar::<_, String>(sql)
        .bind(ids)
        .bind(MAX_PAYMENTS as i64 + 1)
        .fetch(db);
    let mut taken = HashMap::<String, i64>::new();
    let mut count = 0usize;
    while let Some(id) = std::future::poll_fn(|cx| positions.as_mut().poll_next(cx)).await {
        count += 1;
        if count > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        *taken.entry(id?).or_default() += 1;
    }
    drop(positions);
    let mut remaining = Vec::with_capacity(offers.len());
    for row in offers {
        let id: &str = row.try_get("job_id")?;
        let capacity: i64 = row.try_get("capacity")?;
        let free = capacity
            .checked_sub(taken.get(id).copied().unwrap_or_default())
            .ok_or(ReadError::Invalid)?;
        if free > 0 {
            remaining.push((row, free));
        }
    }
    Ok(remaining)
}
