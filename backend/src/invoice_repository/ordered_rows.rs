//! Select one row from each contiguous key group. Queries order by key
//! followed by the domain preference (revision, event time or target ID).
//! Keep only winners in memory and count only those against the page bound.
use super::{MAX_PAYMENTS, ReadError};
use sqlx::{
    PgConnection, Postgres, Row,
    postgres::{PgArguments, PgRow},
    query::Query,
};

pub(super) async fn first(
    db: &mut PgConnection,
    query: Query<'_, Postgres, PgArguments>,
) -> Result<Vec<PgRow>, ReadError> {
    let mut rows = query.fetch(db);
    let mut selected = Vec::<PgRow>::new();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let key: &str = row.try_get(0)?;
        if let Some(last) = selected.last()
            && last.try_get::<&str, _>(0)? == key
        {
            continue;
        }
        if selected.len() == MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        selected.push(row);
    }
    Ok(selected)
}

/// Retain the winning row without materialising all prior versions.
/// Use only for a single scope with a non-null integer revision.
pub(super) async fn latest(
    db: &mut PgConnection,
    query: Query<'_, Postgres, PgArguments>,
    column: &str,
) -> Result<Option<PgRow>, ReadError> {
    let mut rows = query.fetch(db);
    let mut current = None;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let revision: i32 = row.try_get(column)?;
        if current.as_ref().is_none_or(|(best, _)| revision > *best) {
            current = Some((revision, row));
        }
    }
    Ok(current.map(|(_, row)| row))
}

/// For large documents transfer only the numeric identifiers first.
pub(super) async fn number(
    db: &mut PgConnection,
    query: Query<'_, Postgres, PgArguments>,
) -> Result<Option<i32>, ReadError> {
    let mut rows = query.fetch(db);
    let mut result = None;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        result = result.max(Some(row?.try_get(0)?));
    }
    Ok(result)
}

/// Select a key by creation time, breaking ties by UUID. The query
/// supplies only IDs and times. Fetch personal content for the winner.
pub(super) async fn newest_id(
    db: &mut PgConnection,
    query: Query<'_, Postgres, PgArguments>,
) -> Result<Option<String>, ReadError> {
    let mut keys = query.fetch(db);
    let mut latest = None;
    while let Some(row) = std::future::poll_fn(|cx| keys.as_mut().poll_next(cx)).await {
        let row = row?;
        let key: String = row.try_get(0)?;
        let at = match row.try_get::<Option<&str>, _>(1)? {
            None => i128::MAX,
            Some("infinity") => i128::MAX - 1,
            Some("-infinity") => i128::MIN,
            Some(s) => super::period::stamp(s)?.as_nanosecond(),
        };
        latest = latest.max(Some((at, key)));
    }
    Ok(latest.map(|(_, key)| key))
}
