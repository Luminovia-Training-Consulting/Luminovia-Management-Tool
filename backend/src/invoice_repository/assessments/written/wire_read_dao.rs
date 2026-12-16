use super::Result;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, Query};
use sqlx::PgConnection;
fn timestamp(value: impl Into<sea_query::Value>) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
fn json(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("jsonb")
}
pub(super) async fn publish(
    db: &mut PgConnection,
    revision: i32,
    now: String,
) -> Result<Option<sqlx::postgres::PgRow>> {
    let (s, a) = statement(
        Query::update()
            .table(("private", "assess_text_papers"))
            .value("published_at", timestamp(now))
            .and_where(Expr::col("revision").eq(revision))
            .returning_col("revision"),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
#[allow(clippy::too_many_arguments)]
pub(super) async fn paper(
    db: &mut PgConnection,
    run: &str,
    revision: i32,
    title: &str,
    opens: String,
    closes: String,
    threshold: i32,
    questions: String,
    second: bool,
) -> Result<()> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "assess_text_papers"))
            .columns([
                "run_id",
                "revision",
                "title",
                "opens_at",
                "closes_at",
                "pass_percent",
                "questions",
                "second_reviewer_required",
            ])
            .values_panic([
                uuid(run),
                Expr::val(revision),
                Expr::val(title),
                timestamp(opens),
                timestamp(closes),
                Expr::val(threshold),
                json(questions),
                Expr::val(second),
            ]),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn attempt(
    db: &mut PgConnection,
    revision: i32,
) -> Result<Option<(i32, String, bool)>> {
    let (s, a) = statement(
        Query::select()
            .column("revision")
            .expr(Expr::col("answers").cast_as("text"))
            .expr(Expr::col("submitted_at").is_not_null())
            .from(("private", "assess_text_attempt"))
            .and_where(Expr::col("exam_revision").eq(revision))
            .lock(LockType::Update),
    );
    Ok(sqlx::query_as_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn update_attempt(
    db: &mut PgConnection,
    revision: i32,
    next: i32,
    answers: String,
    submitted: Option<String>,
) -> Result<Option<sqlx::postgres::PgRow>> {
    let (s, a) = statement(
        Query::update()
            .table(("private", "assess_text_attempt"))
            .value("revision", next)
            .value("answers", json(answers))
            .value("submitted_at", timestamp(submitted))
            .and_where(Expr::col("exam_revision").eq(revision))
            .and_where(Expr::col("submitted_at").is_null())
            .returning_col("revision"),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn insert_attempt(
    db: &mut PgConnection,
    run: &str,
    revision: i32,
    next: i32,
    answers: String,
    submitted: Option<String>,
) -> Result<()> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "assess_text_attempt"))
            .columns([
                "run_id",
                "exam_revision",
                "learner_id",
                "revision",
                "answers",
                "submitted_at",
            ])
            .values_panic([
                uuid(run),
                Expr::val(revision),
                Func::cust("auth.uid").into(),
                Expr::val(next),
                json(answers),
                timestamp(submitted),
            ]),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn course(
    db: &mut PgConnection,
    target: &str,
    enrolled: bool,
) -> Result<Option<sqlx::postgres::PgRow>> {
    let (s, a) = statement(
        Query::select()
            .column("user_id")
            .from(("private", "assess_text_course"))
            .and_where(Expr::col("user_id").eq(uuid(target)))
            .and_where(
                Expr::val(!enrolled).or(Expr::col("status").eq(Expr::Constant("enrolled".into()))),
            )
            .lock_shared(),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn extra(
    db: &mut PgConnection,
    run: &str,
    revision: i32,
    target: &str,
    next: i32,
    minutes: i32,
) -> Result<()> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "assess_text_time"))
            .columns([
                "run_id",
                "exam_revision",
                "learner_id",
                "revision",
                "extra_minutes",
            ])
            .values_panic([
                uuid(run),
                Expr::val(revision),
                uuid(target),
                Expr::val(next),
                Expr::val(minutes),
            ]),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
