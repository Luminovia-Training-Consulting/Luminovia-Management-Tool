use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn delete_future(
    db: &mut PgConnection,
    series: &str,
    at: &str,
) -> Result<u64, sqlx::Error> {
    let cutoff = Expr::val(at.to_owned())
        .cast_as("text")
        .cast_as("timestamptz");
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "planner_write_events"))
            .and_where(Expr::col("recurrence_series_id").eq(uuid(series)))
            .and_where(Expr::col("starts_at").gt(cutoff)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
