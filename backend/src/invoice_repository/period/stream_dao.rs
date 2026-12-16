//! Execute scoped streams supplied by the owning DAO. Session boundaries
//! and distinct claims have different limits than ordinary report rows.
use super::{MAX_PAYMENTS, ReadError, stamp};
use jiff::Timestamp;
use sqlx::{
    Postgres, Row,
    postgres::{PgArguments, PgRow},
    query::Query,
};

pub(in crate::invoice_repository) async fn future_session_start(
    db: &mut sqlx::PgConnection,
    query: Query<'_, Postgres, PgArguments>,
) -> Result<Timestamp, ReadError> {
    let start = first_session_start(db, query)
        .await?
        .ok_or(ReadError::BadRequest)?;
    if start <= Timestamp::now() {
        return Err(ReadError::BadRequest);
    }
    Ok(start)
}

pub(in crate::invoice_repository) async fn visit_limited<A: sqlx::IntoArguments<Postgres>>(
    db: &mut sqlx::PgConnection,
    query: Query<'_, Postgres, A>,
    mut visit: impl FnMut(PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let mut rows = query.fetch(db);
    let mut count = 0;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        if count == MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        visit(row)?;
        count += 1;
    }
    Ok(())
}

/// Merge bounded ranges from a single snapshot. Each range must supply
/// at least the requested limit when available, newest first with UUID
/// tie breaks. SQL UNION ALL makes no guarantee about result order.
pub(in crate::invoice_repository) fn priority_page(
    rows: Vec<PgRow>,
    limit: usize,
    rank: impl Fn(&PgRow) -> Result<(bool, Timestamp), ReadError>,
) -> Result<Vec<PgRow>, ReadError> {
    use std::cmp::Reverse;
    let mut ranked = Vec::with_capacity(rows.len());
    for row in rows {
        let id = row.try_get::<String, _>("id")?;
        ranked.push(((Reverse(rank(&row)?), id), row));
    }
    ranked.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(ranked.into_iter().take(limit).map(|(_, row)| row).collect())
}

/// Reduce authorized timestamps without materializing a schedule. The caller
/// decides what an empty schedule means and whether equality closes a window.
async fn session_boundary<A: sqlx::IntoArguments<Postgres>>(
    db: &mut sqlx::PgConnection,
    query: Query<'_, Postgres, A>,
    pick: fn(Timestamp, Timestamp) -> Timestamp,
) -> Result<Option<Timestamp>, ReadError> {
    let mut rows = query.fetch(db);
    let mut boundary = None;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let at = stamp(row?.try_get(0)?)?;
        boundary = Some(boundary.map_or(at, |prior| pick(prior, at)));
    }
    Ok(boundary)
}

pub(in crate::invoice_repository) async fn first_session_start<A: sqlx::IntoArguments<Postgres>>(
    db: &mut sqlx::PgConnection,
    query: Query<'_, Postgres, A>,
) -> Result<Option<Timestamp>, ReadError> {
    session_boundary(db, query, Timestamp::min).await
}

pub(in crate::invoice_repository) async fn final_end<A: sqlx::IntoArguments<Postgres>>(
    db: &mut sqlx::PgConnection,
    query: Query<'_, Postgres, A>,
) -> Result<Option<Timestamp>, ReadError> {
    session_boundary(db, query, Timestamp::max).await
}

/// Keep a single start per claim, independent of the order and timezone
/// in which PostgreSQL returns scoped session facts.
pub(in crate::invoice_repository) async fn claim_starts<A: sqlx::IntoArguments<Postgres>>(
    db: &mut sqlx::PgConnection,
    query: Query<'_, Postgres, A>,
) -> Result<std::collections::HashMap<String, Timestamp>, ReadError> {
    let mut starts = std::collections::HashMap::<String, Timestamp>::new();
    let mut rows = query.fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let Some(raw) = row.try_get::<Option<&str>, _>("starts_at")? else {
            continue;
        };
        let start = stamp(raw)?;
        let claim: &str = row.try_get("claim_id")?;
        if let Some(first) = starts.get_mut(claim) {
            *first = (*first).min(start);
        } else {
            // Bound distinct keys without charging each day of a long
            // assignment against the number of reportable claims.
            if starts.len() == MAX_PAYMENTS {
                return Err(ReadError::TooLarge);
            }
            starts.insert(claim.to_owned(), start);
        }
    }
    Ok(starts)
}
