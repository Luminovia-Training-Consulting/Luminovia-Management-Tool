//! Scoped comment reads and row locks.
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, LockType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn resource(db: &mut PgConnection) -> Result<Option<(bool, bool)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("archived").not())
            .column("moderator")
            .from(("private", "comment_resource_scope")),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn events(db: &mut PgConnection) -> Result<Vec<Option<String>>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("c", "created_at")).cast_as("text"))
            .from_as(("private", "comment_author_times"), "c")
            .order_by(("c", "created_at"), Order::Desc)
            .limit(100),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

pub(super) async fn current(
    db: &mut PgConnection,
    moderating: bool,
) -> Result<Option<PgRow>, sqlx::Error> {
    let table = if moderating {
        "comment_moderate_row"
    } else {
        "comment_edit_row"
    };
    let (sql, args) = statement(
        Query::select()
            .columns(["version", "body", "hidden", "moderation_reason"])
            .expr_as(Expr::col("deleted_at").is_not_null(), "withdrawn")
            .from(("private", table))
            .lock(LockType::Update),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
