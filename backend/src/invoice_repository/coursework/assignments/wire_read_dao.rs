//! Bound coursework assignment reads.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn definitions(
    db: &mut PgConnection,
    manage: bool,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let visible = if manage {
        Expr::col("latest").eq(Expr::Constant(true.into()))
    } else {
        Expr::col("version").equals(("coursework_definitions", "published_version"))
    };
    let q = Query::select()
        .expr_as(text("id"), "id")
        .column("title")
        .expr_as(text("due_at"), "due_at")
        .column("published_version")
        .expr_as(text("definition"), "definition")
        .from(("private", "coursework_definitions"))
        .and_where(visible)
        .order_by("title", Order::Asc)
        .order_by(("coursework_definitions", "id"), Order::Asc)
        .limit(100)
        .to_owned();
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn mine(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let q = Query::select()
        .expr_as(text("id"), "id")
        .expr_as(text("due_at"), "due_at")
        .expr_as(Expr::col("max_attempts").cast_as("int"), "max_attempts")
        .expr_as(text("rubric"), "rubric")
        .from(("private", "coursework_teams"))
        .and_where(Expr::col("mine"))
        .to_owned();
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn published(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let q = Query::select()
        .expr_as(text("due_at"), "due_at")
        .expr_as(Expr::col("max_attempts").cast_as("int"), "max_attempts")
        .from(("private", "coursework_definitions"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("version").equals(("coursework_definitions", "published_version")))
        .to_owned();
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}
