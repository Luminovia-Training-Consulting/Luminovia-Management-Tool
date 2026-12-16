use super::{DENIED, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, Query};

pub(super) async fn schedule(db: &mut PgConnection) -> Result<(String, i32, bool)> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("ends_at"), "ends_at")
            .columns(["version", "published"])
            .from(("private", "timed_schedule_base"))
            .and_where(Expr::col("required")),
    );
    sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}

pub(super) async fn roster(
    db: &mut PgConnection,
    keys: &[String],
) -> Result<Vec<(String, Option<i32>)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("participant_id"), "participant_id")
            .expr_as(Expr::col("score").cast_as("integer"), "score")
            .from(("private", "timed_roster_base"))
            .and_where(uuid_set("participant_id", keys)),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
