use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn slots(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("starts_at").cast_as("text"))
            .expr(Expr::col("ends_at").cast_as("text"))
            .expr(Expr::col("config").cast_as("text"))
            .from(("private", "copy_slots"))
            .order_by_expr(Expr::col("starts_at").cast_as("timestamptz"), Order::Asc)
            .order_by("id", Order::Asc)
            .limit(61),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
