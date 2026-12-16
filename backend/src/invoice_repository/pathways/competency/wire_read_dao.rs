use crate::invoice_repository::{builder, ordered_rows};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn pin_revision(
    db: &mut PgConnection,
) -> Result<Option<i32>, super::super::super::ReadError> {
    let (sql, args) = builder::statement(
        Query::select()
            .expr(Expr::col("revision").cast_as("int"))
            .from(("private", "paths_pins")),
    );
    ordered_rows::number(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn current_revisions(
    db: &mut PgConnection,
    revision: i32,
) -> Result<Vec<sqlx::postgres::PgRow>, super::super::super::ReadError> {
    use sea_query::{ExprTrait, Order};
    let (sql, args) = builder::statement(
        Query::select()
            .expr(Expr::col(("d", "competency_id")).cast_as("text"))
            .expr(Expr::col(("d", "revision")).cast_as("int"))
            .from_as(("private", "paths_decisions"), "d")
            .and_where(Expr::col(("d", "pin_revision")).eq(revision))
            .order_by(("d", "competency_id"), Order::Asc)
            .order_by(("d", "revision"), Order::Desc),
    );
    ordered_rows::first(db, sqlx::query_with(sql, args)).await
}
