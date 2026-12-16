//! Typed projections for statement reservations, payments and time entries.
use crate::invoice_repository::{
    ReadError,
    builder::{statement, text, uuid_set},
    period::bounded,
};
use sea_query::{Condition, Expr, ExprTrait, Func, Query, SelectStatement};
use sqlx::{PgConnection, Row, postgres::PgRow};

type Result<T> = std::result::Result<T, ReadError>;

async fn rows(db: &mut PgConnection, query: &SelectStatement) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(query);
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn reservations(
    db: &mut PgConnection,
    keys: &[String],
    limit: u64,
) -> Result<Vec<String>> {
    let mut query = Query::select();
    query
        .expr_as(text("claim_id"), "claim_id")
        .from(("private", "statement_reservations"))
        .and_where(uuid_set("claim_id", keys))
        .limit(limit);
    let (sql, args) = statement(&query);
    bounded(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn payments(
    db: &mut PgConnection,
    keys: &[String],
    limit: u64,
) -> Result<Vec<(Option<String>, Option<String>)>> {
    let mut query = Query::select();
    query
        .expr_as(text("invoice_id"), "invoice_id")
        .expr_as(text("amount"), "amount")
        .from(("private", "statement_payments"))
        .and_where(uuid_set("invoice_id", keys))
        .limit(limit);
    rows(db, &query)
        .await?
        .into_iter()
        .map(|r| Ok((r.try_get(0)?, r.try_get(1)?)))
        .collect()
}

pub(super) struct TimeEntry {
    pub(super) claim: Option<String>,
    pub(super) start: Option<String>,
    pub(super) end: Option<String>,
    pub(super) breaks: Option<i64>,
}

pub(super) async fn minutes(
    db: &mut PgConnection,
    keys: &[String],
    all: bool,
    limit: u64,
) -> Result<Vec<TimeEntry>> {
    rows(db, &minutes_query(keys, all, limit))
        .await?
        .into_iter()
        .map(|r| {
            Ok(TimeEntry {
                claim: r.try_get(0)?,
                start: r.try_get(1)?,
                end: r.try_get(2)?,
                breaks: r.try_get(3)?,
            })
        })
        .collect()
}

fn minutes_query(keys: &[String], all: bool, limit: u64) -> SelectStatement {
    let mut query = Query::select();
    query
        .expr_as(text("claim_id"), "claim_id")
        .expr_as(text("starts_at"), "starts_at")
        .expr_as(text("ends_at"), "ends_at")
        .expr_as(
            Expr::col("break_minutes").cast_as("bigint"),
            "break_minutes",
        )
        .from(("private", "statement_time"))
        .and_where(uuid_set("claim_id", keys))
        .cond_where(
            Condition::any()
                .add(Expr::val(all))
                .add(Expr::col("lecturer_id").eq(Func::cust("auth.uid"))),
        )
        .limit(limit);
    query
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actor_scope_is_bound() {
        let query = minutes_query(&["untrusted-value".to_owned()], false, 10);
        let (sql, _) = statement(&query);
        assert!(sql.0.contains("$1"));
        assert!(sql.0.contains("$2"));
        assert!(!sql.0.contains("untrusted-value"));
        assert!(sql.0.contains("auth.uid()"));
        assert!(!sql.0.contains("\"auth.uid\""));
    }
}

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let mut query = Query::select();
    query
        .columns(["finance", "time_zone", "display_name"])
        .from(("private", "analytics_actor"));
    let (sql, args) = statement(&query);
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn invoices(
    db: &mut PgConnection,
    keys: &[String],
    by_claim: bool,
    limit: u64,
) -> Result<Vec<PgRow>> {
    rows(db, &invoices_query(keys, by_claim, limit)).await
}

fn invoices_query(keys: &[String], by_claim: bool, limit: u64) -> SelectStatement {
    let mut query = Query::select();
    for column in ["id", "claim_id"] {
        query.expr(text(column));
    }
    query.column("number").expr(text("status"));
    for column in [
        "total_amount",
        "due_on",
        "series_approval_id",
        "exception_approval_id",
        "kind",
        "gross_amount",
        "base_amount",
    ] {
        query.expr(text(column));
    }
    query
        .column("amended")
        .column("interim")
        .expr(text("created_at"))
        .from(("private", "statement_invoices"))
        .and_where(uuid_set(if by_claim { "claim_id" } else { "id" }, keys))
        .limit(limit);
    query
}
