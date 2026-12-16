use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Condition, Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn clear_actor(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "oversight_actor"))
            .and_where(Expr::col("can_clear")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<(bool, bool)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns(["legacy", "can_clear"])
            .from(("private", "oversight_actor"))
            .cond_where(
                Condition::any()
                    .add(Expr::col("legacy"))
                    .add(Expr::col("activity")),
            ),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn clear_activity(
    db: &mut PgConnection,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "oversight_write_activity"))
            .and_where(Expr::col("id").is_not_null()),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn payments(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<(String, String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("amount"))
            .expr(text("currency"))
            .from(("private", "oversight_payments"))
            .and_where(uuid_set("id", ids))
            .and_where(Expr::col("amount").is_not_null())
            .and_where(Expr::col("currency").is_not_null()),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
