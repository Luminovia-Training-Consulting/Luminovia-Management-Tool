use super::Result;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};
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
pub(super) struct PaperRow<'a> {
    pub(super) run: &'a str,
    pub(super) revision: i32,
    pub(super) title: &'a str,
    pub(super) opens: String,
    pub(super) closes: String,
    pub(super) threshold: i32,
    pub(super) questions: String,
    pub(super) second: bool,
}
pub(super) async fn paper(db: &mut PgConnection, row: PaperRow<'_>) -> Result<()> {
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
                uuid(row.run),
                Expr::val(row.revision),
                Expr::val(row.title),
                timestamp(row.opens),
                timestamp(row.closes),
                Expr::val(row.threshold),
                json(row.questions),
                Expr::val(row.second),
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
