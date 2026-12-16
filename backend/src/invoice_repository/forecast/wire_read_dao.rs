//! Fixed forecast reads on the caller's permission-scoped snapshot.
use crate::invoice_repository::{
    MAX_PAYMENTS,
    builder::{statement, text},
};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn access(db: &mut PgConnection) -> Result<(bool, bool, String), sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("authorized")
            .column(("a", "gross"))
            .column(("a", "time_zone"))
            .from(("private", "dashboard_reader"))
            .from_as(("private", "analytics_actor"), "a"),
    );
    sqlx::query_as_with(sql, args).fetch_one(db).await
}

pub(super) async fn payments(
    db: &mut PgConnection,
    start: &str,
    end: &str,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let time = |value: &str| {
        Expr::val(value.to_owned())
            .cast_as("text")
            .cast_as("timestamptz")
    };
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("paid_at"), "paid_at")
            .column("currency")
            .expr_as(text("amount"), "amount")
            .from(("private", "forecast_payment_inputs"))
            .and_where(Expr::col("paid_at").gte(time(start)))
            .and_where(Expr::col("paid_at").lt(time(end)))
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
