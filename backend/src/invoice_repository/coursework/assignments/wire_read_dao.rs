//! Bound coursework assignment reads.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement};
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

pub(super) fn extension(user: &str) -> SelectStatement {
    Query::select()
        .expr_as(Expr::col("version").cast_as("int"), "version")
        .expr_as(text("due_at"), "due_at")
        .from(("private", "coursework_extensions"))
        .and_where(Expr::col("user_id").eq(uuid(user)))
        .to_owned()
}

pub(super) fn extensions() -> SelectStatement {
    Query::select()
        .expr_as(
            Expr::col(("coursework_extensions", "user_id")).cast_as("text"),
            "user_id",
        )
        .column(("coursework_extensions", "version"))
        .expr_as(
            Expr::col(("coursework_extensions", "due_at")).cast_as("text"),
            "due_at",
        )
        .from(("private", "coursework_extensions"))
        .order_by(("coursework_extensions", "user_id"), Order::Asc)
        .order_by(("coursework_extensions", "version"), Order::Desc)
        .to_owned()
}

pub(super) fn review_versions(ids: &[impl AsRef<str>]) -> SelectStatement {
    Query::select()
        .expr_as(text("attempt_id"), "attempt_id")
        .column("version")
        .from(("private", "coursework_reviews"))
        .and_where(crate::invoice_repository::builder::uuid_set(
            "attempt_id",
            ids,
        ))
        .order_by("attempt_id", Order::Asc)
        .order_by("version", Order::Desc)
        .to_owned()
}
