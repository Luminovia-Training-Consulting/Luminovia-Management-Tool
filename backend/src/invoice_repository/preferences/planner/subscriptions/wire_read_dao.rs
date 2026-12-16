//! Read projection for planner subscriptions.
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn list(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut query = Query::select();
    query
        .expr_as(Expr::col(("s", "id")).cast_as("text"), "id")
        .columns([("s", "label"), ("s", "include_private")])
        .expr_as(Expr::col(("s", "expires_at")).cast_as("text"), "expires_at")
        .expr_as(Expr::col(("s", "revoked_at")).cast_as("text"), "revoked_at")
        .column(("s", "version"))
        .expr_as(Expr::col(("s", "created_at")).cast_as("text"), "created_at")
        .from_as(("private", "planner_links"), "s")
        .order_by(("s", "created_at"), Order::Desc)
        .order_by(("s", "id"), Order::Asc);
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch_all(db).await
}
