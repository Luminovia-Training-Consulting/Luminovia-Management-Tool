use super::Scope;
use crate::invoice_repository::{
    MAX_PAYMENTS, ReadError,
    builder::{statement, text, uuid_set},
    period::visit_limited,
};
use sea_query::Query;
use sqlx::{PgConnection, postgres::PgRow};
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
