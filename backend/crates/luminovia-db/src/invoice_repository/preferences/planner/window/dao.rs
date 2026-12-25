use super::{Result, Timestamp};
use crate::invoice_repository::{
    builder::{statement, text, uuid},
    period::stamp,
};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement};
use sqlx::PgConnection;

#[derive(sqlx::FromRow)]
pub(super) struct PersonalRow {
    pub(super) id: String,
    pub(super) starts_at: String,
    pub(super) ends_at: String,
    pub(super) user_id: Option<String>,
    pub(super) recurrence_series_id: Option<String>,
    pub(super) title: Option<String>,
    pub(super) description: Option<String>,
    pub(super) meeting_url: Option<String>,
    pub(super) time_zone: Option<String>,
    pub(super) edit_version: i32,
}

#[derive(sqlx::FromRow)]
pub(super) struct AssignmentRow {
    pub(super) id: String,
    pub(super) starts_at: String,
    pub(super) ends_at: String,
    pub(super) job_id: String,
    pub(super) job_title: Option<String>,
    pub(super) course_run_id: Option<String>,
    pub(super) organisation_id: Option<String>,
    pub(super) organisation_name: Option<String>,
    pub(super) customer_name_fallback: Option<String>,
}

fn actor_access(actor: &str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "planner_access"))
            .and_where(Expr::col("id").eq(uuid(actor)))
            .take(),
    )
}
pub(super) async fn first(
    db: &mut PgConnection,
    actor: &str,
    job: &str,
) -> Result<Option<Timestamp>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("s", "starts_at")).cast_as("text"), "first_start")
            .from_as(("private", "planner_slots"), "s")
            .and_where(actor_access(actor))
            .and_where(Expr::col(("s", "job_id")).eq(uuid(job)))
            .order_by(("s", "starts_at"), Order::Asc)
            .limit(1),
    );
    let row: Option<(String,)> = sqlx::query_as_with(sql, args).fetch_optional(db).await?;
    row.map(|(raw,)| stamp(&raw)).transpose()
}
fn at(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
fn apply_window(
    q: &mut SelectStatement,
    from: String,
    to: String,
    after: Option<(String, String)>,
) -> &mut SelectStatement {
    q.and_where(Expr::col(("s", "starts_at")).lt(at(to)))
        .and_where(Expr::col(("s", "ends_at")).gt(at(from)));
    if let Some((time, id)) = after {
        q.and_where(
            Expr::tuple([Expr::col(("s", "starts_at")), Expr::col(("s", "id"))])
                .gt(Expr::tuple([at(time), uuid(&id)])),
        );
    }
    q.order_by(("s", "starts_at"), Order::Asc)
        .order_by(("s", "id"), Order::Asc)
        .limit(251)
}
pub(super) async fn personal_page(
    db: &mut PgConnection,
    actor: &str,
    from: String,
    to: String,
    after: Option<(String, String)>,
) -> Result<Vec<PersonalRow>> {
    let mut q = Query::select();
    for field in ["id", "starts_at", "ends_at"] {
        q.expr_as(text(field), field);
    }
    q.expr_as(text("user_id"), "user_id")
        .expr_as(text("recurrence_series_id"), "recurrence_series_id")
        .columns([
            "title",
            "description",
            "meeting_url",
            "time_zone",
            "edit_version",
        ])
        .from_as(("private", "planner_personal"), "s")
        .and_where(Expr::col(("s", "user_id")).eq(uuid(actor)));
    let (sql, args) = statement(apply_window(&mut q, from, to, after));
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
fn assignment_page_query(
    actor: &str,
    from: String,
    to: String,
    after: Option<(String, String)>,
) -> SelectStatement {
    let mut q = Query::select();
    for field in ["id", "starts_at", "ends_at"] {
        q.expr_as(text(field), field);
    }
    q.expr_as(text("job_id"), "job_id")
        .column("job_title")
        .expr_as(text("course_run_id"), "course_run_id")
        .expr_as(text("organisation_id"), "organisation_id")
        .columns(["organisation_name", "customer_name_fallback"])
        .from_as(("private", "planner_slots"), "s")
        .and_where(actor_access(actor));
    apply_window(&mut q, from, to, after).take()
}
pub(super) async fn assignment_page(
    db: &mut PgConnection,
    actor: &str,
    from: String,
    to: String,
    after: Option<(String, String)>,
) -> Result<Vec<AssignmentRow>> {
    let (sql, args) = statement(&assignment_page_query(actor, from, to, after));
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

#[cfg(test)]
#[test]
fn assignment_page_reads_direct_columns_without_to_jsonb() {
    let sql = statement(&assignment_page_query(
        "00000000-0000-4000-8000-000000000001",
        "2026-01-01T00:00:00Z".into(),
        "2026-02-01T00:00:00Z".into(),
        None,
    ))
    .0
    .0;
    assert!(!sql.contains("to_jsonb"), "{sql}");
    for col in [
        r#"CAST("organisation_id" AS text) AS "organisation_id""#,
        r#""organisation_name""#,
        r#""customer_name_fallback""#,
    ] {
        assert!(sql.contains(col), "{col} missing in {sql}");
    }
}
