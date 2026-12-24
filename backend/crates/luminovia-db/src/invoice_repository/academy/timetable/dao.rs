use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::postgres::PgRow;

pub(super) async fn visit_page(
    db: &mut PgConnection,
    low: &str,
    high: &str,
    cursor: Option<(String, String)>,
    mut visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<usize> {
    let mut query = Query::select();
    query
        .expr_as(text("session_id"), "session_id")
        .expr_as(text("course_run_id"), "course_run_id")
        .column("course_title")
        .expr_as(text("starts_at"), "starts_at")
        .expr_as(text("ends_at"), "ends_at")
        .columns(["time_zone", "venue", "delivery_type"])
        .from_as(("private", "academy_timetable_slots"), "s")
        .and_where(
            Expr::col(("s", "ends_at")).gt(Expr::val(low.to_owned())
                .cast_as("text")
                .cast_as("timestamptz")),
        )
        .and_where(
            Expr::col(("s", "starts_at")).lt(Expr::val(high.to_owned())
                .cast_as("text")
                .cast_as("timestamptz")),
        );
    if let Some((at, id)) = cursor {
        query.and_where(
            Expr::tuple([
                Expr::col(("s", "starts_at")),
                Expr::col(("s", "session_id")),
            ])
            .gt(Expr::tuple([
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
                uuid(&id),
            ])),
        );
    }
    let (sql, args) = statement(
        query
            .order_by(("s", "starts_at"), Order::Asc)
            .order_by(("s", "session_id"), Order::Asc)
            .limit(128),
    );
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    let mut scanned = 0;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        scanned += 1;
        visit(row?)?;
    }
    Ok(scanned)
}
