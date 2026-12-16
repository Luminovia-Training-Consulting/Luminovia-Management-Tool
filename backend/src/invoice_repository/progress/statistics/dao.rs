//! Typed persistence reads for progress statistics.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use sqlx::PgConnection;
pub(super) async fn members(db: &mut PgConnection) -> Result<Vec<(String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("user_id"), "user_id")
            .column("name")
            .from(("private", "progress_members"))
            .order_by("user_id", Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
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
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("t", "id")).cast_as("text"))
            .column(("t", "display_name"))
            .expr(Expr::col(("e", "score")).cast_as("bigint"))
            .from_subquery(lecturers, "t")
            .join_as(
                JoinType::LeftJoin,
                ("private", "progress_scores"),
                "e",
                Expr::val(completed).and(Expr::col(("e", "subject_id")).equals(("t", "id"))),
            )
            .order_by(("t", "display_name"), Order::Asc)
            .order_by(("t", "id"), Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}

pub(super) fn marks<'a>(
    db: &'a mut PgConnection,
    observed: &str,
) -> super::super::dao::Rows<'a, (String, Option<String>, String)> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("user_id"))
            .columns(["register_status", "state"])
            .from(("private", "progress_marks"))
            .and_where(
                Expr::col("ends_at").lte(
                    Expr::val(observed.to_owned())
                        .cast_as("text")
                        .cast_as("timestamptz"),
                ),
            ),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
