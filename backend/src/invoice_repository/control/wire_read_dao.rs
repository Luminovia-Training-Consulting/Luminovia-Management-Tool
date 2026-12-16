//! Scoped control-center projections in the caller's transaction.
use super::ReadError;
use crate::invoice_repository::builder::{statement, text};
use crate::invoice_repository::period::visit_limited;
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

fn timestamp(value: &str) -> Expr {
    Expr::val(value.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}

fn window(view: &'static str, column: &'static str, start: &str, end: &str) -> SelectStatement {
    Query::select()
        .from(("private", view))
        .and_where(Expr::col(column).gte(timestamp(start)))
        .and_where(Expr::col(column).lt(timestamp(end)))
        .take()
}

async fn rows(db: &mut PgConnection, query: &SelectStatement) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(query);
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn missing_material(
    db: &mut PgConnection,
    start: &str,
    end: &str,
    visit: impl FnMut(PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let mut q = window("control_material", "starts_at", start, end);
    q.distinct()
        .expr(text("id"))
        .column("title")
        .order_by_expr(text("id"), Order::Asc)
        .limit(super::LIMIT as u64);
    let (sql, args) = statement(&q);
    visit_limited(db, sqlx::query_with(sql, args), visit).await
}

pub(super) async fn cancellations(
    db: &mut PgConnection,
    start: &str,
    end: &str,
) -> Result<Vec<PgRow>, ReadError> {
    let mut q = window("control_cancellations", "created_at", start, end);
    q.expr(text("id"))
        .expr(text("job_id"))
        .column("title")
        .expr(text("lecturer_id"))
        .expr(text("event_type"))
        .expr(text("created_at"))
        .order_by_expr(
            Expr::col(("control_cancellations", "created_at")),
            Order::Desc,
        )
        .order_by_expr(Expr::col(("control_cancellations", "id")), Order::Asc)
        .limit(200);
    rows(db, &q).await
}

pub(super) async fn tasks(
    db: &mut PgConnection,
    start: &str,
    end: &str,
    now: String,
) -> Result<Vec<PgRow>, ReadError> {
    let mut q = window("control_tasks", "due_at", start, end);
    q.expr(text("id"))
        .column("title")
        .expr(text("due_at"))
        .expr(text("state"))
        .expr(text("assignee_id"))
        .and_where(Expr::col("due_at").lt(timestamp(&now)))
        .order_by_expr(Expr::col(("control_tasks", "due_at")), Order::Asc)
        .order_by_expr(Expr::col(("control_tasks", "id")), Order::Asc)
        .limit(200);
    rows(db, &q).await
}

pub(super) async fn requests(
    db: &mut PgConnection,
    start: &str,
    end: &str,
) -> Result<Vec<PgRow>, ReadError> {
    let mut q = window("control_requests", "created_at", start, end);
    q.expr(text("id"))
        .expr(text("organisation_id"))
        .columns(["name", "title"])
        .expr(text("status"))
        .expr(text("job_id"))
        .expr(text("created_at"))
        .order_by_expr(Expr::col(("control_requests", "created_at")), Order::Desc)
        .order_by_expr(Expr::col(("control_requests", "id")), Order::Asc)
        .limit(200);
    rows(db, &q).await
}

pub(super) async fn contracts(
    db: &mut PgConnection,
    start: &str,
    end: &str,
) -> Result<Vec<PgRow>, ReadError> {
    let mut q = window("control_contracts", "expires_at", start, end);
    q.expr(text("id"))
        .expr(text("user_id"))
        .expr(text("expires_at"))
        .order_by_expr(Expr::col(("control_contracts", "expires_at")), Order::Asc)
        .order_by_expr(Expr::col(("control_contracts", "id")), Order::Asc)
        .limit(200);
    rows(db, &q).await
}

pub(super) async fn qualifications(
    db: &mut PgConnection,
    start: &str,
    end: &str,
) -> Result<Vec<PgRow>, ReadError> {
    let mut q = window("control_qualifications", "valid_until", start, end);
    q.expr(text("user_id"))
        .expr(text("topic_id"))
        .columns(["label_de", "label_en"])
        .expr(text("valid_until"))
        .order_by_expr(
            Expr::col(("control_qualifications", "valid_until")),
            Order::Asc,
        )
        .order_by_expr(Expr::col(("control_qualifications", "user_id")), Order::Asc)
        .order_by_expr(
            Expr::col(("control_qualifications", "topic_id")),
            Order::Asc,
        )
        .limit(200);
    rows(db, &q).await
}
