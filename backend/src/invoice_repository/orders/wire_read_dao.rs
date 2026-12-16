use super::Result;
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, JoinType, Query};
use sqlx::PgConnection;

/// Retain the newest contact key using the same timestamp and UUID ordering
/// as ordered_rows::newest_id, including PostgreSQL infinity values.
pub(super) async fn newest_contact(db: &mut PgConnection) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("id").cast_as("text"))
            .expr(Expr::col("created_at").cast_as("text"))
            .from(("private", "order_contacts")),
    );
    crate::invoice_repository::ordered_rows::newest_id(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn accounts(db: &mut PgConnection) -> Result<Vec<sqlx::postgres::PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("a", "user_id")).cast_as("text"), "user_id")
            .expr_as(Expr::col(("a", "created_at")).cast_as("text"), "created_at")
            .expr_as(Expr::col(("e", "email")).cast_as("text"), "email")
            .from_as(("private", "order_accounts"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "order_addresses"),
                "e",
                Expr::col(("e", "id")).equals(("a", "user_id")),
            )
            .limit(50001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
