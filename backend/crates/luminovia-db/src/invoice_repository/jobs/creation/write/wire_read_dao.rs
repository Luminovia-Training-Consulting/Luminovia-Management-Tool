use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) async fn save_preset(db: &mut PgConnection, key: &str, origin: String) -> Result<u64> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "create_job_sources"))
            .value(
                "training_creation_preset",
                Expr::val(origin).cast_as("text").cast_as("jsonb"),
            )
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

/// Only test existence of the last allowed row. Actor scope is imposed by
/// the requests projection, as for the original quota query.
pub(super) async fn quota_reached(
    db: &mut PgConnection,
    since: String,
    limit: u64,
) -> Result<bool> {
    let Some(offset) = limit.checked_sub(1) else {
        return Ok(true);
    };
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::val(true))
            .from(("private", "create_job_requests"))
            .and_where(
                Expr::col("created_at").gt(Expr::val(since).cast_as("text").cast_as("timestamptz")),
            )
            .limit(1)
            .offset(offset),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
