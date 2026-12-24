//! Scoped control-center projections in the caller's transaction.
use super::ReadError;
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Asterisk, Expr, ExprTrait, Func, Order, Query, SelectStatement};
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
) -> Result<Vec<PgRow>, ReadError> {
    let mut q = window("control_material", "starts_at", start, end);
    q.distinct()
        .expr(text("id"))
        .column("title")
        .order_by_expr(text("id"), Order::Asc)
        .limit(super::DISPLAY as u64);
    rows(db, &q).await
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
fn job_query(start: &str, end: &str) -> SelectStatement {
    let mut times = window("control_job_times", "starts_at", start, end);
    times.column("job_id");
    Query::select()
        .expr_as(text("id"), "job_id")
        .columns(["title", "customer_name"])
        .expr_as(Expr::col("capacity").cast_as("bigint"), "capacity")
        .from(("private", "control_jobs_v2"))
        .and_where(Expr::col("id").in_subquery(times))
        .limit(super::LIMIT as u64)
        .take()
}
pub(super) fn jobs(
    start: &str,
    end: &str,
) -> sqlx::query::Query<'static, sqlx::Postgres, sqlx::postgres::PgArguments> {
    use sqlx::IntoArguments;
    let (s, a) = statement(&job_query(start, end));
    sqlx::query_with(s, a.into_arguments())
}
pub(in crate::invoice_repository) fn job_signature() -> &'static str {
    use std::sync::LazyLock;
    static SQL: LazyLock<String> = LazyLock::new(|| statement(&job_query("", "")).0.0);
    &SQL
}
fn course_query(start: &str, end: &str) -> sea_query::WithQuery {
    use sea_query::{CommonTableExpression, Keyword, UnionType, WithQuery};
    let mut times = window("control_slots", "starts_at", start, end);
    times.column("course_run_id");
    let mut slots = CommonTableExpression::new();
    slots.table_name("slots").materialized(true).query(times);
    let slice = |view: &'static str| {
        Query::select()
            .expr(text("run_id"))
            .expr(Func::count(Expr::col(Asterisk)).cast_as("bigint"))
            .from(("private", view))
            .and_where(
                Expr::col("run_id")
                    .in_subquery(Query::select().column("course_run_id").from("slots").take()),
            )
            .group_by_col("run_id")
            .order_by_expr(text("run_id"), Order::Asc)
            .limit(super::DISPLAY as u64)
            .take()
    };
    let null_bigint = || Expr::Keyword(Keyword::Null).cast_as("bigint");
    let flag_sum = |col: &'static str| {
        Expr::from(Func::coalesce([
            Expr::from(Func::sum(Expr::case(Expr::col(col), 1_i64).finally(0_i64))),
            Expr::val(0_i64),
        ]))
        .cast_as("bigint")
    };
    let mut prep = slice("control_preparation");
    prep.expr(flag_sum("done"))
        .expr(flag_sum("client_visible"))
        .expr(null_bigint());
    let mut feedback = slice("control_feedback");
    feedback.expr(null_bigint()).expr(null_bigint()).expr(
        Expr::from(Func::coalesce([
            Expr::from(Func::sum(Expr::col("rating").cast_as("bigint"))),
            Expr::val(0_i64),
        ]))
        .cast_as("bigint"),
    );
    // Both branches aggregate and apply their own LIMIT 200.
    let mut rows = Query::select()
        .column(Asterisk)
        .from_subquery(prep, "preparation")
        .take();
    rows.union(
        UnionType::All,
        Query::select()
            .column(Asterisk)
            .from_subquery(feedback, "feedback")
            .take(),
    );
    let mut result = WithQuery::new();
    result.cte(slots).query(rows);
    result
}
pub(super) async fn courses(
    db: &mut PgConnection,
    start: &str,
    end: &str,
) -> Result<Vec<PgRow>, ReadError> {
    let (s, a) = statement(&course_query(start, end));
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
#[test]
fn queues_are_bounded_by_source() {
    assert_eq!(job_signature(), statement(&job_query("first", "last")).0.0);
    let sql = statement(&course_query("first", "last")).0.0;
    assert_eq!(sql.matches("LIMIT").count(), 2);
    assert!(sql.contains("GROUP BY"));
    assert!(sql.contains("UNION ALL") && sql.contains("MATERIALIZED"));
}
