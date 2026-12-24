use super::{Offer, Scope, before_deadline};
use crate::invoice_repository::{
    MAX_PAYMENTS, ReadError,
    builder::{statement, text, uuid_set},
    period::visit_limited,
};
use jiff::Timestamp;
use sea_query::Query;
use sqlx::{PgConnection, Row, postgres::PgRow};
pub(super) async fn occupied(
    db: &mut PgConnection,
    scope: Scope,
    ids: &[&str],
    visit: impl FnMut(PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let table = match scope {
        Scope::Control => "control_taken",
        Scope::Forecast(_) => "forecast_positions",
        Scope::Analytics(_) => "analytics_taken",
    };
    let (sql, args) = statement(
        Query::select()
            .expr(text("job_id"))
            .from(("private", table))
            .and_where(uuid_set("job_id", ids))
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    visit_limited(db, sqlx::query_with(sql, args), visit).await
}

pub(in crate::invoice_repository) async fn available(
    db: &mut PgConnection,
    query: sqlx::query::Query<'_, sqlx::Postgres, sqlx::postgres::PgArguments>,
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
    super::offers(db, candidates, scope, lower, upper).await
}
