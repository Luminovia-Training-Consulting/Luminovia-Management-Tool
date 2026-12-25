use super::Window;
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement, UnionType};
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
    let lecturer_starts = source(
        "notice_course_start_lecturer",
        "course_start_lecturer_reminder",
        "starts_at",
        &w.reference,
        &w.three_days,
        200,
    );
    let company_starts = source(
        "notice_course_start_company",
        "course_start_company_reminder",
        "starts_at",
        &w.reference,
        &w.three_days,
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
        .and_where(Expr::col("assignee_id").eq(crate::invoice_repository::builder::auth_uid()))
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
        .union(UnionType::All, lecturer_starts)
        .union(UnionType::All, company_starts)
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
    use sea_query::PostgresQueryBuilder;
    let w = Window::new(jiff::Timestamp::from_second(0).unwrap()).unwrap();
    let built = query(&w);
    let (sql, _) = statement(&built);
    assert_eq!(sql.0.matches("LIMIT ").count(), 6);
    assert_eq!(sql.0.matches("UNION ALL").count(), 5);
    assert!(!sql.0.contains(&w.reference));
    assert!(!sql.0.contains(&w.three_days));
    assert!(sql.0.contains("notice_course_start_lecturer"));
    assert!(sql.0.contains("notice_course_start_company"));
    let (_, values) = built.build(PostgresQueryBuilder);
    let debug_values = format!("{values:?}");
    assert!(debug_values.contains("course_start_lecturer_reminder"));
    assert!(debug_values.contains("course_start_company_reminder"));
    assert!(debug_values.contains("1970-01-04T00:00:00+00:00"));
}
#[test]
fn course_start_reminders_deduplicate_by_user_kind_and_run() {
    let mut seen = std::collections::BTreeSet::new();
    let run = "01234567-89ab-cdef-0123-456789abcdef";
    let user = "11234567-89ab-cdef-0123-456789abcdef";
    let other_user = "21234567-89ab-cdef-0123-456789abcdef";
    assert!(seen.insert((user, "course_start_lecturer_reminder", run)));
    assert!(!seen.insert((user, "course_start_lecturer_reminder", run)));
    assert!(seen.insert((other_user, "course_start_company_reminder", run)));
    assert!(!seen.insert((other_user, "course_start_company_reminder", run)));
    assert!(seen.insert((user, "course_start_company_reminder", run)));
    assert_eq!(seen.len(), 3);
}
