use super::{BAD, INVALID, PgConnection, Result, TimeZone, stamp};
use crate::invoice_repository::builder::{statement, text};
use sea_query::Query;

pub(super) async fn days(
    db: &mut PgConnection,
) -> Result<(TimeZone, jiff::Timestamp, jiff::Timestamp)> {
    let (sql, args) = statement(
        Query::select()
            .column("time_zone")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("ends_at"), "ends_at")
            .from(("private", "timed_days")),
    );
    let mut days = sqlx::query_as_with::<_, (String, String, String), _>(sql, args).fetch(db);
    let (zone, first, last) = std::future::poll_fn(|cx| days.as_mut().poll_next(cx))
        .await
        .ok_or(BAD)??;
    let mut first = stamp(&first)?;
    let mut last = stamp(&last)?;
    while let Some(row) = std::future::poll_fn(|cx| days.as_mut().poll_next(cx)).await {
        let (name, opens, closes) = row?;
        if name != zone {
            return Err(INVALID);
        }
        first = first.min(stamp(&opens)?);
        last = last.max(stamp(&closes)?);
    }
    Ok((TimeZone::get(&zone).map_err(|_| INVALID)?, first, last))
}
