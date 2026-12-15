//! Call inside the writer's existing lock scope. Each query selects one
//! anonymous row with the offset as its final parameter. All matching rows
//! are interchangeable, so no ordering, counts or ID transfer are required.
use sqlx::{PgConnection, Postgres, postgres::PgArguments, query::Query};

pub(super) async fn reached(
    db: &mut PgConnection,
    probe: Query<'_, Postgres, PgArguments>,
    limit: i64,
) -> Result<bool, sqlx::Error> {
    if limit <= 0 {
        return Ok(true);
    }
    Ok(probe.bind(limit - 1).fetch_optional(db).await?.is_some())
}
