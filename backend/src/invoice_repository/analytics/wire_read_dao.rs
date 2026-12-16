//! Bounded analytics projections. All values remain scoped to the caller's connection.
use super::super::{ReadError, period::visit_limited};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

fn bound(value: &str, ty: &'static str) -> Expr {
    Expr::val(value.to_owned()).cast_as("text").cast_as(ty)
}

fn optional_scope(column: &'static str, value: Option<&str>) -> Expr {
    let input = Expr::val(value.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid");
    input.clone().is_null().or(Expr::col(column).eq(input))
}

pub(super) async fn organisations(
    db: &mut PgConnection,
    limit: i64,
) -> Result<Vec<(String, String, String, Option<String>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["name", "time_zone"])
            .expr_as(text("membership"), "membership")
            .from(("private", "analytics_organisations"))
            .order_by("name", sea_query::Order::Asc)
            .order_by("id", sea_query::Order::Asc)
            .limit(limit as u64),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) fn sessions(
    start: &str,
    stop: &str,
    owner: Option<&str>,
    org: Option<&str>,
    limit: i64,
) -> SelectStatement {
    Query::select()
        .expr_as(text("id"), "id")
        .expr_as(text("starts_at"), "starts_at")
        .expr_as(text("ends_at"), "ends_at")
        .from(("private", "analytics_sessions"))
        .and_where(Expr::col("starts_at").lt(bound(stop, "timestamptz")))
        .and_where(Expr::col("ends_at").gt(bound(start, "timestamptz")))
        .and_where(optional_scope("lecturer_id", owner))
        .and_where(optional_scope("organisation_id", org))
        .limit(limit as u64)
        .take()
}

#[derive(Clone, Copy)]
pub(super) enum Cash {
    Payments,
    Repayments,
    Receipts,
    Refunds,
}

fn window(column: &'static str, start: &str, stop: &str, ty: &'static str) -> Expr {
    Expr::col(column)
        .gte(bound(start, ty))
        .and(Expr::col(column).lt(bound(stop, ty)))
}

pub(super) fn cash(
    kind: Cash,
    start: &str,
    stop: &str,
    scope: Option<&str>,
    limit: i64,
) -> SelectStatement {
    let (view, date, scope_column) = match kind {
        Cash::Payments => ("analytics_payments", "paid_at", "user_id"),
        Cash::Repayments => ("analytics_repayments", "received_on", "lecturer_id"),
        Cash::Receipts => ("analytics_receipts", "paid_at", "organisation_id"),
        Cash::Refunds => ("analytics_refunds", "refunded_at", "organisation_id"),
    };
    let mut q = Query::select();
    q.expr_as(text(date), date);
    if matches!(kind, Cash::Refunds) {
        q.expr_as(text("created_at"), "created_at");
    }
    q.column("currency").expr_as(text("amount"), "amount");
    if matches!(kind, Cash::Receipts | Cash::Refunds) {
        q.expr_as(text("reverses_id"), "reverses_id");
    }
    q.from(("private", view));
    if matches!(kind, Cash::Refunds) {
        q.and_where(
            window(date, start, stop, "timestamptz").or(Expr::col(date).is_null().and(window(
                "created_at",
                start,
                stop,
                "timestamptz",
            ))),
        );
    } else {
        q.and_where(window(
            date,
            start,
            stop,
            if matches!(kind, Cash::Repayments) {
                "date"
            } else {
                "timestamptz"
            },
        ));
    }
    q.and_where(optional_scope(scope_column, scope))
        .limit(limit as u64);
    q.take()
}

pub(super) async fn rows(
    db: &mut PgConnection,
    query: SelectStatement,
    visit: impl FnMut(PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let (sql, args) = statement(&query);
    visit_limited(db, sqlx::query_with(sql, args), visit).await
}
