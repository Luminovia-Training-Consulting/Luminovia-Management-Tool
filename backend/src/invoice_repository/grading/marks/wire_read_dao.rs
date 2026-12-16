use super::{PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, Query, Value};

pub(super) async fn policy(db: &mut PgConnection, version: i32) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("version").cast_as("int"), "version")
            .column("scheme")
            .expr_as(text("bands"), "bands")
            .expr_as(text("created_at"), "created_at")
            .from(("private", "grading_policies"))
            .and_where(Expr::col("version").eq(version)),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn people_count(db: &mut PgConnection) -> Result<i64> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(Value::Int(Some(1))))
            .from(("private", "grading_people")),
    );
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    let mut total = 0i64;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        row?;
        total += 1;
    }
    Ok(total)
}

pub(super) async fn attempts(
    db: &mut PgConnection,
    users: &[String],
    mut visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("user_id"), "user_id")
            .expr_as(text("id"), "id")
            .expr_as(Expr::col("quiz_version").cast_as("int"), "quiz_version")
            .expr_as(Expr::col("score").cast_as("int"), "score")
            .column("passed")
            .expr_as(text("created_at"), "created_at")
            .from(("private", "grading_attempts"))
            .and_where(uuid_set("user_id", users)),
    );
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        visit(row?)?;
    }
    Ok(())
}
