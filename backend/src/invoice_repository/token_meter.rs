//! Fixed-window charging shared by account tokens and company keys.
//! The caller owns the row lock and samples time after acquiring it.
//! A backwards clock adjustment must never grant a second request budget.
use super::{
    ReadError,
    period::{stamp, utc},
};
use jiff::Timestamp;
use sqlx::{Row, postgres::PgRow};

pub(super) fn charge(row: &PgRow, now: Timestamp) -> Result<Option<(String, i32)>, ReadError> {
    let start = row
        .try_get::<Option<&str>, _>("window_started_at")?
        .map(stamp)
        .transpose()?;
    let Some(start) = start.filter(|t| now.as_microsecond() - t.as_microsecond() < 60_000_000)
    else {
        return Ok(Some((utc(now), 1)));
    };
    match row.try_get::<i32, _>("window_requests")? {
        ..0 => Err(ReadError::Invalid),
        60.. => Ok(None),
        count => Ok(Some((utc(start), count + 1))),
    }
}
