//! Typed persistence reads for progress statistics.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use sqlx::PgConnection;
pub(super) fn ends<'a>(db: &'a mut PgConnection) -> super::super::dao::Rows<'a, String> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("ends_at"))
            .from(("private", "progress_sessions")),
    );
    sqlx::query_scalar_with(sql, args).fetch(db)
}
pub(super) fn scores<'a>(
    db: &'a mut PgConnection,
    run: &str,
    completed: bool,
) -> super::super::dao::Rows<'a, (String, String, Option<i64>)> {
    let lecturers = Query::select()
        .distinct()
        .columns(["id", "display_name"])
        .from(("private", "evaluation_lecturers"))
        .and_where(Expr::col("run_id").eq(uuid(run)))
        .take();
    let mut query = Query::select();
    query
        .expr(Expr::col(("t", "id")).cast_as("text"))
        .column(("t", "display_name"))
        .from_subquery(lecturers, "t");
    if completed {
        query
            .expr(Expr::col(("e", "score")).cast_as("bigint"))
            .join_as(
                JoinType::LeftJoin,
                ("private", "progress_scores"),
                "e",
                Expr::col(("e", "subject_id")).equals(("t", "id")),
            );
    } else {
        // Keep lecturer names available without querying unreleased evaluations.
        query.expr(Expr::val(None::<i64>).cast_as("bigint"));
    }
    let (sql, args) = statement(
        query
            .order_by(("t", "display_name"), Order::Asc)
            .order_by(("t", "id"), Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}

pub(super) type AttendanceRow = (String, String, Option<String>, Option<String>);

pub(super) fn attendance<'a>(
    db: &'a mut PgConnection,
    observed: &str,
) -> super::super::dao::Rows<'a, AttendanceRow> {
    let cutoff = Expr::val(observed.to_owned())
        .cast_as("text")
        .cast_as("timestamptz");
    // Filtering in the join retains participants with no elapsed marks.
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("m", "user_id")).cast_as("text"))
            .columns([("m", "name"), ("a", "register_status"), ("a", "state")])
            .from_as(("private", "progress_members"), "m")
            .join_as(
                JoinType::LeftJoin,
                ("private", "progress_marks"),
                "a",
                Expr::col(("a", "user_id"))
                    .equals(("m", "user_id"))
                    .and(Expr::col(("a", "ends_at")).lte(cutoff)),
            )
            .order_by(("m", "user_id"), Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
