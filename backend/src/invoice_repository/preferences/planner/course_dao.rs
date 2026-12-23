//! Course calendar pages and the related rows on the same connection.
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{
    Expr, ExprTrait, Func, Order, Query, SelectStatement, extension::postgres::PgExpr,
};
use sqlx::{PgConnection, Row, postgres::PgRow};
pub(super) const PAGE: usize = 250;
fn overlap(start: &str, end: &str) -> SelectStatement {
    let at = |s: &str| {
        Expr::val(s.to_owned())
            .cast_as("text")
            .cast_as("timestamptz")
    };
    Query::select()
        .from_as(("private", "planner_course_slots"), "s")
        .and_where(Expr::col(("s", "starts_at")).lt(at(end)))
        .and_where(Expr::col(("s", "ends_at")).gt(at(start)))
        .take()
}
async fn load(db: &mut PgConnection, q: &mut SelectStatement) -> sqlx::Result<Vec<PgRow>> {
    let (sql, args) = statement(q);
    sqlx::query_with(sql, args).fetch_all(db).await
}
/// Drives from the requested session window. Visibility is enforced by the
/// `planner_course_slots` view, so only runs that own a visible session in range are
/// resolved, never the whole run table.
pub(super) async fn runs(
    db: &mut PgConnection,
    start: &str,
    end: &str,
    after: Option<&str>,
) -> sqlx::Result<Vec<PgRow>> {
    let mut windowed = overlap(start, end);
    windowed
        .expr_as(text("course_run_id"), "course_run_id")
        .group_by_col(("s", "course_run_id"));
    if let Some(after) = after {
        windowed.and_where(Expr::col(("s", "course_run_id")).gt(uuid(after)));
    }
    let ids = load(
        db,
        windowed
            .order_by(("s", "course_run_id"), Order::Asc)
            .limit(PAGE as u64 + 1),
    )
    .await?
    .iter()
    .map(|row| row.try_get::<String, _>("course_run_id"))
    .collect::<sqlx::Result<Vec<_>>>()?;
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let mut q = Query::select();
    for field in ["id", "template_id", "organisation_id"] {
        q.expr_as(text(field), field);
    }
    load(
        db,
        q.columns(["time_zone", "title", "name"])
            .from_as(("private", "planner_runs"), "r")
            .and_where(uuid_set("id", &ids))
            .order_by(("r", "id"), Order::Asc),
    )
    .await
}
pub(super) async fn slots(
    db: &mut PgConnection,
    ids: &[&str],
    start: &str,
    end: &str,
) -> sqlx::Result<Vec<PgRow>> {
    let mut q = overlap(start, end);
    for field in ["course_run_id", "id", "starts_at", "ends_at"] {
        q.expr_as(text(field), field);
    }
    load(
        db,
        q.and_where(uuid_set("course_run_id", ids))
            .order_by(("s", "course_run_id"), Order::Asc)
            .order_by(("s", "starts_at"), Order::Asc)
            .order_by(("s", "id"), Order::Asc),
    )
    .await
}
pub(super) async fn template_topics(
    db: &mut PgConnection,
    ids: &[&str],
) -> sqlx::Result<Vec<PgRow>> {
    load(
        db,
        Query::select()
            .expr_as(text("template_id"), "template_id")
            .expr_as(text("topic_id"), "topic_id")
            .columns(["label_de", "label_en"])
            .from_as(("private", "planner_course_topics"), "l")
            .and_where(uuid_set("template_id", ids))
            .order_by(("l", "template_id"), Order::Asc)
            .order_by(("l", "topic_id"), Order::Asc),
    )
    .await
}
pub(super) async fn course_lecturers(
    db: &mut PgConnection,
    ids: &[&str],
) -> sqlx::Result<Vec<PgRow>> {
    load(
        db,
        Query::select()
            .expr_as(text("course_run_id"), "course_run_id")
            .expr_as(text("lecturer_id"), "lecturer_id")
            .column("display_name")
            .from_as(("private", "planner_course_lecturers"), "l")
            .and_where(uuid_set("course_run_id", ids))
            .order_by(("l", "course_run_id"), Order::Asc)
            .order_by(("l", "display_name"), Order::Asc)
            .order_by(("l", "lecturer_id"), Order::Asc),
    )
    .await
}
pub(super) async fn metadata(db: &mut PgConnection, ids: &[String]) -> sqlx::Result<Vec<PgRow>> {
    let mut q = Query::select();
    for field in ["id", "organisation_id", "course_run_id"] {
        q.expr_as(text(field), field);
    }
    let fallback = Expr::from(Func::cust("to_jsonb").arg(Expr::col("j")))
        .cast_json_field("customer_name_fallback");
    load(
        db,
        q.columns(["title", "organisation_name"])
            .expr_as(fallback, "customer_name_fallback")
            .from_as(("private", "planner_metadata"), "j")
            .and_where(uuid_set("id", ids))
            .order_by(("j", "id"), Order::Asc),
    )
    .await
}
pub(super) async fn job_topics(db: &mut PgConnection, ids: &[String]) -> sqlx::Result<Vec<PgRow>> {
    load(
        db,
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("topic_id"), "topic_id")
            .columns(["label_de", "label_en"])
            .from_as(("private", "planner_topics"), "t")
            .and_where(uuid_set("id", ids))
            .order_by(("t", "id"), Order::Asc)
            .order_by(("t", "label_de"), Order::Asc)
            .order_by(("t", "topic_id"), Order::Asc),
    )
    .await
}
