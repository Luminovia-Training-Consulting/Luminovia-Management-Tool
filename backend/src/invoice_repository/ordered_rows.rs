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
