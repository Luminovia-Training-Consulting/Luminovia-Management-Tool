//! Calendar facts, locks and writes on the caller's authorized transaction connection.
use super::{PgConnection, ReadError, Result, Span, overlaps, span};
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement, UnionType};
use sqlx::postgres::PgRow;

fn source(name: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from(("private", name))
        .take()
}

pub(super) async fn calendar_facts(db: &mut PgConnection) -> Result<(bool, bool, bool, bool)> {
    let outdated = Query::select()
        .expr(Expr::val(1))
        .from(("private", "correct_outdated"))
        .and_where(Expr::col("session_id").equals(("s", "id")))
        .take();
    let released = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "correct_slots"), "s")
        .and_where(Expr::col(("s", "released_at")).is_not_null())
        .and_where(Expr::exists(outdated).not())
        .take();
    let submitted = Query::select()
        .expr(Expr::val(1))
        .from(("private", "correct_delivery"))
        .and_where(Expr::col("latest_submission_id").is_not_null())
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::exists(source("correct_teacher")), "teacher")
            .expr_as(Expr::exists(released), "released")
            .expr_as(Expr::exists(submitted), "submitted")
            .expr_as(Expr::exists(source("correct_replacement")), "replaced"),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn agreements(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for field in ["id", "parent_contract_id"] {
        q.expr_as(Expr::col(field).cast_as("text"), field);
    }
    q.expr_as(Expr::col("version"), "contract_version");
    for field in ["effective_from", "expires_at"] {
        q.expr_as(Expr::col(field).cast_as("text"), field);
    }
    let (sql, args) = statement(
        q.column("status")
            .expr_as(Expr::col("revoked_at").is_not_null(), "revoked")
            .from(("private", "correct_agreements"))
            .limit(50001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

fn busy_query(last: &str, first: &str) -> SelectStatement {
    let mut union = Query::select();
    union
        .columns(["starts_at", "ends_at"])
        .from(("private", "correct_other"));
    for table in ["correct_calendar", "correct_blocked"] {
        let next = Query::select()
            .columns(["starts_at", "ends_at"])
            .from(("private", table))
            .take();
        union.union(UnionType::All, next);
    }
    let timestamp = |value: &str| {
        Expr::val(value.to_owned())
            .cast_as("text")
            .cast_as("timestamptz")
    };
    Query::select()
        .expr_as(
            Expr::col(("busy", "starts_at")).cast_as("text"),
            "starts_at",
        )
        .expr_as(Expr::col(("busy", "ends_at")).cast_as("text"), "ends_at")
        .from_subquery(union, "busy")
        .and_where(Expr::col(("busy", "starts_at")).lt(timestamp(last)))
        .and_where(Expr::col(("busy", "ends_at")).gt(timestamp(first)))
        .limit(50001)
        .take()
}

pub(super) async fn check_busy(
    db: &mut PgConnection,
    desired: &[Span],
    last: &str,
    first: &str,
) -> Result<()> {
    let (sql, args) = statement(&busy_query(last, first));
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    let mut count = 0usize;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        count += 1;
        if count > 50000 {
            return Err(ReadError::TooLarge);
        }
        if overlaps(desired, span(&row)?) {
            return Err(super::STALE);
        }
    }
    Ok(())
}

pub(super) async fn course_facts(
    db: &mut PgConnection,
) -> Result<(bool, bool, bool, bool, bool, bool, bool, bool, bool)> {
    let archived = Query::select()
        .expr(Expr::val(1))
        .from(("private", "correct_runs"))
        .and_where(Expr::col("archived_at").is_not_null())
        .take();
    let confirmed = Query::select()
        .expr(Expr::val(1))
        .from(("private", "correct_readiness"))
        .and_where(Expr::col("confirmed_at").is_not_null())
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::exists(archived))
            .expr(Expr::exists(source("correct_enrolled")))
            .expr(Expr::exists(source("correct_completed")))
            .expr(Expr::exists(confirmed))
            .expr(Expr::exists(source("correct_roll")))
            .expr(Expr::exists(source("correct_attendance")))
            .expr(Expr::exists(source("correct_evidence")))
            .expr(Expr::exists(source("correct_timesheets")))
            .expr(Expr::exists(source("correct_delivery"))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn protected(db: &mut PgConnection) -> Result<Vec<String>> {
    let overrides = Query::select()
        .expr_as(Expr::col("course_session_id").cast_as("text"), "session_id")
        .from(("private", "correct_overrides"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("session_id").cast_as("text"), "session_id")
            .from(("private", "correct_logs"))
            .union(UnionType::All, overrides)
            .limit(50001),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

/// Lock the visible active slots in their original chronological order.
pub(super) async fn locked_slots(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("s", "id")).cast_as("text"), "id")
            .expr_as(Expr::col("starts_at").cast_as("text"), "starts_at")
            .expr_as(Expr::col("ends_at").cast_as("text"), "ends_at")
            .from_as(("private", "correct_slots"), "s")
            .and_where(Expr::col("released_at").is_null())
            .order_by(("s", "starts_at"), Order::Asc)
            .order_by(("s", "id"), Order::Asc)
            .limit(61)
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

/// Lock course sessions by identifier before comparing their schedule.
pub(super) async fn locked_courses(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .expr_as(Expr::col("starts_at").cast_as("text"), "starts_at")
            .expr_as(Expr::col("ends_at").cast_as("text"), "ends_at")
            .from_as(("private", "correct_courses"), "s")
            .order_by(("s", "id"), Order::Asc)
            .limit(61)
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

fn cast_text(value: String, kind: &'static str) -> Expr {
    Expr::val(value).cast_as("text").cast_as(kind)
}

/// Release one active slot in the current transaction.
pub(super) async fn release_slot(db: &mut PgConnection, now: &str, slot: &str) -> Result<u64> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "correct_slots"))
            .value("released_at", cast_text(now.to_owned(), "timestamptz"))
            .and_where(Expr::col("id").eq(cast_text(slot.to_owned(), "uuid")))
            .and_where(Expr::col("released_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_bounds_are_bound() {
        let last = "2026-12-17T10:00:00Z";
        let first = "2026-12-17T09:00:00Z";
        let (sql, _) = statement(&busy_query(last, first));
        assert!(!sql.0.contains(last));
        assert!(!sql.0.contains(first));
        assert!(sql.0.contains("$1"));
        assert!(sql.0.contains("$2"));
        assert!(sql.0.contains("UNION ALL"));
    }
}
