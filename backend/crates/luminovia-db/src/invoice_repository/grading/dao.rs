use super::{DENIED, PgConnection, PgRow, Result, quiz::Source};
use crate::invoice_repository::{
    builder::{statement, text, uuid, uuid_set},
    ordered_rows,
};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, SelectStatement};
pub(super) async fn access(db: &mut PgConnection) -> Result<(String, bool, bool, String)> {
    let (sql, args) = statement(
        Query::select()
            .expr(crate::invoice_repository::builder::auth_uid().cast_as("text"))
            .columns(["assessor", "writable", "edition"])
            .from(("private", "paths_skills")),
    );
    sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn writable(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "paths_skills"))
            .and_where(Expr::col("writable"))
            .and_where(Expr::col("assessor")),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn exam(db: &mut PgConnection, revision: i32) -> Result<(String, i32)> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("questions"))
            .expr(Expr::col("pass_percent").cast_as("integer"))
            .from(("private", "grading_exams"))
            .and_where(Expr::col("revision").eq(revision)),
    );
    sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) fn attempts(
    db: &mut PgConnection,
    source: Source,
) -> std::pin::Pin<Box<dyn futures_core::Stream<Item = sqlx::Result<PgRow>> + Send + '_>> {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .column("score")
        .expr_as(text("created_at"), "created_at");
    match source {
        Source::Publication => q
            .columns(["quiz_version", "passed"])
            .from(("private", "ws_grade_attempts")),
        Source::Competency => q.from(("private", "paths_quiz")),
    };
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch(db)
}
pub(super) async fn policy(db: &mut PgConnection) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("version").cast_as("integer"))
            .from(("private", "grading_policies")),
    );
    ordered_rows::number(db, sqlx::query_with(sql, args)).await
}
pub(super) async fn people(
    db: &mut PgConnection,
    limit: i32,
    offset: i32,
) -> Result<Vec<(String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("user_id"))
            .column("display_name")
            .expr(text("status"))
            .from_as(("private", "grading_people"), "p")
            .order_by("display_name", Order::Asc)
            .order_by(("p", "user_id"), Order::Asc)
            .limit(limit as u64)
            .offset(offset as u64),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
fn fields(q: &mut SelectStatement) {
    for field in [
        "revision",
        "quiz_version",
        "source_score",
        "policy_version",
        "grade_percent",
    ] {
        q.expr_as(Expr::col(("g", field)).cast_as("integer"), field);
    }
    q.expr_as(Expr::col(("g", "attempt_id")).cast_as("text"), "attempt_id")
        .expr_as(Expr::col(("g", "created_at")).cast_as("text"), "created_at")
        .columns([
            ("g", "source_passed"),
            ("g", "grade_label"),
            ("g", "corrected"),
        ]);
}
pub(super) async fn latest(db: &mut PgConnection, users: &[String]) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr_as(text("user_id"), "user_id")
        .column("reason")
        .from_as(("private", "grading_revisions"), "g")
        .and_where(uuid_set("user_id", users));
    fields(&mut q);
    let (sql, args) = statement(
        q.order_by(("g", "user_id"), Order::Asc)
            .order_by(("g", "revision"), Order::Desc),
    );
    ordered_rows::first(db, sqlx::query_with(sql, args)).await
}
pub(super) async fn history(
    db: &mut PgConnection,
    user: &str,
    before: Option<i32>,
    limit: i32,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    fields(&mut q);
    q.column("reason")
        .from_as(("private", "grading_revisions"), "g")
        .and_where(Expr::col("user_id").eq(uuid(user)));
    if let Some(rev) = before {
        q.and_where(Expr::col("revision").lt(rev));
    }
    let (sql, args) = statement(
        q.order_by(("g", "revision"), Order::Desc)
            .limit(limit as u64),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn export(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let graded = Query::select()
        .column(("g", "user_id"))
        .from_as(("private", "grading_revisions"), "g")
        .and_where(Expr::col(("g", "user_id")).equals(("p", "user_id")))
        .take();
    let people = Query::select()
        .columns(["user_id", "display_name"])
        .from_as(("private", "grading_people"), "p")
        .and_where(Expr::exists(graded))
        .order_by("display_name", Order::Asc)
        .order_by("user_id", Order::Asc)
        .limit(5001)
        .take();
    let mut q = Query::select();
    q.expr_as(Expr::col(("p", "user_id")).cast_as("text"), "user_id")
        .column(("p", "display_name"))
        .from_subquery(people, "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "grading_revisions"),
            "g",
            Expr::col(("g", "user_id")).equals(("p", "user_id")),
        );
    fields(&mut q);
    let (sql, args) = statement(
        q.order_by(("p", "display_name"), Order::Asc)
            .order_by(("p", "user_id"), Order::Asc)
            .order_by(("g", "revision"), Order::Desc),
    );
    ordered_rows::first(db, sqlx::query_with(sql, args)).await
}
