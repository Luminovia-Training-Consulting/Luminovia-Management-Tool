//! Bound coursework assignment reads.
use crate::invoice_repository::builder::{statement, text, uuid};
use crate::invoice_repository::{ReadError, ordered_rows};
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

fn extension(user: &str) -> SelectStatement {
    Query::select()
        .expr_as(Expr::col("version").cast_as("int"), "version")
        .expr_as(text("due_at"), "due_at")
        .from(("private", "coursework_extensions"))
        .and_where(Expr::col("user_id").eq(uuid(user)))
        .to_owned()
}

fn extensions() -> SelectStatement {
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

fn review_versions(ids: &[impl AsRef<str>]) -> SelectStatement {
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

pub(super) async fn latest_extension(
    db: &mut PgConnection,
    user: &str,
) -> Result<Option<PgRow>, ReadError> {
    let (sql, args) = statement(&extension(user));
    ordered_rows::latest(db, sqlx::query_with(sql, args), "version").await
}
pub(super) async fn current_extensions(db: &mut PgConnection) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(&extensions());
    ordered_rows::first(db, sqlx::query_with(sql, args)).await
}
pub(super) async fn latest_reviews(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(&review_versions(ids));
    ordered_rows::first(db, sqlx::query_with(sql, args)).await
}
#[test]
fn latest_reads_preserve_group_order_and_bind_scope() {
    let (sql, args) = statement(&review_versions(&["first", "second"]));
    assert!(
        sql.0
            .ends_with(r#"ORDER BY "attempt_id" ASC, "version" DESC"#)
    );
    assert_eq!(args.0.0.len(), 1);
    let (sql, _) = statement(&extensions());
    assert!(sql.0.ends_with(
        r#"ORDER BY "coursework_extensions"."user_id" ASC, "coursework_extensions"."version" DESC"#
    ));
    assert_eq!(
        statement(&extension("a")).0.0,
        statement(&extension("b")).0.0
    );
}
