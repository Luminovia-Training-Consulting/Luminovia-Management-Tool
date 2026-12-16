//! Replay and duplicate matching stay restricted to the active company's visible targets.
use super::{MATCH, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use sqlx::postgres::PgRow;
pub(super) async fn slots(
    db: &mut PgConnection,
    key: &str,
    kind: &str,
) -> Result<Vec<(String, String)>> {
    let (table, column) = match kind {
        "run" => ("import_sessions", "course_run_id"),
        "job" => ("import_slots", "job_id"),
        "claim" => ("import_assignments", "claim_id"),
        _ => return Err(MATCH),
    };
    let (sql, args) = statement(
        Query::select()
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", table))
            .and_where(Expr::col(column).eq(uuid(key)))
            .order_by("starts_at", Order::Asc)
            .order_by("ends_at", Order::Asc)
            .limit(61),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
fn field(alias: &'static str, name: &'static str) -> Expr {
    Expr::col((alias, name)).cast_as("text")
}
pub(super) async fn receipt(db: &mut PgConnection, request: &str) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .column(("q", "request_digest"))
            .expr(field("q", "template_id"))
            .expr(field("q", "course_run_id"))
            .expr(field("q", "job_id"))
            .column(("q", "published"))
            .expr_as(Expr::col(("t", "id")).is_not_null(), "template_present")
            .expr_as(Expr::col(("r", "id")).is_not_null(), "run_present")
            .expr_as(Expr::col(("j", "id")).is_not_null(), "job_present")
            .expr_as(field("j", "course_run_id"), "linked_run")
            .expr_as(field("r", "template_id"), "linked_template")
            .expr(field("r", "organisation_id"))
            .from_as(("private", "import_receipts"), "q")
            .join_as(
                JoinType::LeftJoin,
                ("private", "exchange_templates"),
                "t",
                Expr::col(("t", "id")).equals(("q", "template_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "import_runs"),
                "r",
                Expr::col(("r", "id")).equals(("q", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "import_jobs"),
                "j",
                Expr::col(("j", "id")).equals(("q", "job_id")),
            )
            .and_where(Expr::col(("q", "request_id")).eq(uuid(request))),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn matches(
    db: &mut PgConnection,
    teacher: &str,
    ids: &[&str],
) -> Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("job_id"))
            .from(("private", "import_claims"))
            .and_where(Expr::col("status").eq(Expr::Constant("confirmed".into())))
            .and_where(Expr::col("lecturer_id").eq(uuid(teacher)))
            .and_where(uuid_set("job_id", ids))
            .limit(2),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn target(db: &mut PgConnection, id: &str, org: &str) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(field("j", "course_run_id"))
            .expr(field("r", "template_id"))
            .column(("t", "title"))
            .expr_as(Expr::col(("j", "title")), "job_title")
            .from_as(("private", "import_jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("private", "import_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "exchange_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "exchange_jobs"),
                "a",
                Expr::col(("a", "id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("a", "organisation_id")).equals(("r", "organisation_id"))),
            )
            .and_where(Expr::col(("j", "id")).eq(uuid(id)))
            .and_where(Expr::col(("r", "organisation_id")).eq(uuid(org)))
            .and_where(Expr::col(("r", "archived_at")).is_null()),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn confirmed(db: &mut PgConnection, job: &str) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("lecturer_id"))
            .expr(text("total_amount"))
            .column("currency")
            .from(("private", "import_claims"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .and_where(Expr::col("status").eq(Expr::Constant("confirmed".into())))
            .limit(2),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
