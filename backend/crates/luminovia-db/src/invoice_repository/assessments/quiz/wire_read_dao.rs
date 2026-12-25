//! Bound quiz queries on the caller's scoped transaction. The views enforce
//! actor visibility and the draft row lock protects revision comparisons.
use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::postgres::PgRow;

pub(super) async fn shape(db: &mut PgConnection, version: i32) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("max_attempts").cast_as("int"), "max_attempts")
            .expr_as(Expr::col("draw_count").cast_as("int"), "draw_count")
            .columns(["question_ordinal", "option_ordinal"])
            .from(("private", "assessment_quiz_shape_v2"))
            .and_where(Expr::col("version").eq(version))
            .order_by("question_ordinal", Order::Asc)
            .order_by("option_ordinal", Order::Asc)
            .limit((super::layout::MAX_QUESTIONS * super::layout::MAX_OPTIONS + 1) as u64),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn accepted(db: &mut PgConnection, version: i32) -> Result<Vec<bool>> {
    let (sql, args) = statement(
        Query::select()
            .column("passed")
            .from(("private", "assessment_accepted"))
            .and_where(Expr::col("quiz_version").eq(version))
            .limit(11),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn selection(
    db: &mut PgConnection,
    version: i32,
    number: i32,
) -> Result<Option<(String, Vec<i32>)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("request_id"))
            .expr(Expr::col("positions").cast_as("int[]"))
            .from(("private", "assess_own_draw"))
            .and_where(Expr::col("quiz_version").eq(version))
            .and_where(Expr::col("attempt_number").eq(number)),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn draw(
    db: &mut PgConnection,
    run: &str,
    version: i32,
    number: i32,
    positions: Vec<i32>,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "assess_own_draw"))
            .columns([
                "run_id",
                "quiz_version",
                "user_id",
                "attempt_number",
                "positions",
            ])
            .values_panic([
                uuid(run),
                Expr::val(version),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(number),
                Expr::val(positions).cast_as("int[]"),
            ])
            .returning(Query::returning().expr(text("request_id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn prior(
    db: &mut PgConnection,
    version: i32,
) -> Result<Option<(i32, String, i32, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("attempt_number").cast_as("int"))
            .expr(text("request_id"))
            .column("revision")
            .expr(text("answers"))
            .from(("private", "assess_own_draft"))
            .and_where(Expr::col("quiz_version").eq(version))
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn update(
    db: &mut PgConnection,
    version: i32,
    revision: i32,
    answers: String,
) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "assess_own_draft"))
            .value("revision", revision)
            .value(
                "answers",
                Expr::val(answers).cast_as("text").cast_as("jsonb"),
            )
            .and_where(Expr::col("quiz_version").eq(version)),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

fn slot_query() -> sea_query::SelectStatement {
    Query::select()
        .expr_as(text("starts_at"), "starts_at")
        .from(("private", "assessment_quiz_slots"))
        .limit(crate::invoice_repository::MAX_PAYMENTS as u64 + 1)
        .take()
}
pub(super) async fn slots(
    db: &mut PgConnection,
    visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(&slot_query());
    crate::invoice_repository::period::visit_limited(db, sqlx::query_with(sql, args), visit).await
}
pub(in crate::invoice_repository) fn quiz_slot_signatures() -> &'static [&'static str] {
    use std::sync::LazyLock;
    static SQL: LazyLock<String> =
        LazyLock::new(|| slot_query().build(sea_query::PostgresQueryBuilder).0);
    static SIGNATURES: LazyLock<[&str; 1]> = LazyLock::new(|| [&SQL]);
    &*SIGNATURES
}
