use super::Window;
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Func, Order, Query, SelectStatement, UnionType};
use sqlx::PgConnection;
fn time(s: &str) -> Expr {
    Expr::val(s).cast_as("text").cast_as("timestamptz")
}
fn source(
    table: &'static str,
    kind: &'static str,
    field: &'static str,
    start: &str,
    end: &str,
    limit: u64,
) -> SelectStatement {
    let value = Expr::col(field);
    let lower = if field == "due_at" {
        value.clone().gte(time(start))
    } else {
        value.clone().gt(time(start))
    };
    Query::select()
        .expr_as(Expr::val(kind), "kind")
        .expr_as(text("id"), "id")
        .from_as(("private", table), "s")
        .and_where(lower)
        .and_where(value.lte(time(end)))
        .order_by(("s", field), Order::Asc)
        .order_by(("s", "id"), Order::Asc)
        .limit(limit)
        .take()
}
fn query(w: &Window) -> SelectStatement {
    let sessions = source(
        "notice_upcoming",
        "session_reminder",
        "starts_at",
        &w.reference,
        &w.day,
        200,
    );
    let agreements = source(
        "notice_agreements",
        "contract_expiring",
        "expires_at",
        &w.reference,
        &w.month,
        200,
    )
    .and_where(Expr::col("status").eq("active"))
    .and_where(Expr::col("revoked_at").is_null())
    .and_where(Expr::col("effective_from").lte(time(&w.reference)))
    .take();
    let tasks = source("work_visible", "task_due", "due_at", &w.week, &w.day, 500)
        .and_where(Expr::col("assignee_id").eq(Func::cust("auth.uid")))
        .and_where(Expr::col("state").is_in(["open", "doing"]))
        .take();
    let qualifications = source(
        "notice_topics",
        "qualification_expiring",
        "valid_until",
        &w.reference,
        &w.month,
        100,
    );
    // Keep each source's ordering and limit local to its branch.
    Query::select()
        .columns(["kind", "id"])
        .from_subquery(sessions, "upcoming")
        .union(UnionType::All, agreements)
        .union(UnionType::All, tasks)
        .union(UnionType::All, qualifications)
        .take()
}
pub(super) async fn due(
    db: &mut PgConnection,
    w: &Window,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let (sql, args) = statement(&query(w));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
#[test]
fn reminder_limits_are_per_source() {
    let w = Window::new(jiff::Timestamp::from_second(0).unwrap()).unwrap();
    let (sql, _) = statement(&query(&w));
    assert_eq!(sql.0.matches("LIMIT ").count(), 4);
    assert_eq!(sql.0.matches("UNION ALL").count(), 3);
    assert!(!sql.0.contains(&w.reference));
}
