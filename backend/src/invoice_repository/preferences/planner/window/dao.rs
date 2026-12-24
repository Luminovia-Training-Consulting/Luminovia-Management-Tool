use super::{Kind, Result, Timestamp};
use crate::invoice_repository::{
    builder::{statement, text, uuid},
    period::first_session_start,
};
use sea_query::{Expr, ExprTrait, Func, Order, Query, extension::postgres::PgExpr};
use sqlx::{PgConnection, postgres::PgRow};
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
            .expr(text("starts_at"))
            .from(("private", "planner_slots"))
            .and_where(actor_access(actor))
            .and_where(Expr::col("job_id").eq(uuid(job))),
    );
    first_session_start(db, sqlx::query_with(sql, args)).await
}
fn at(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
pub(super) async fn page(
    db: &mut PgConnection,
    kind: &Kind,
    actor: &str,
    from: String,
    to: String,
    after: Option<(String, String)>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for field in ["id", "starts_at", "ends_at"] {
        q.expr_as(text(field), field);
    }
    match kind {
        Kind::Personal => {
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
                .and_where(Expr::col("user_id").eq(uuid(actor)));
        }
        Kind::Assignments => {
            let row_json = Expr::from(Func::cust("to_jsonb").arg(Expr::col("s")));
            q.expr_as(text("job_id"), "job_id")
                .column("job_title")
                .expr_as(text("course_run_id"), "course_run_id")
                .expr_as(
                    row_json.clone().cast_json_field("organisation_id"),
                    "organisation_id",
                )
                .expr_as(
                    row_json.clone().cast_json_field("organisation_name"),
                    "organisation_name",
                )
                .expr_as(
                    row_json.cast_json_field("customer_name_fallback"),
                    "customer_name_fallback",
                )
                .from_as(("private", "planner_slots"), "s")
                .and_where(actor_access(actor));
        }
    }
    q.and_where(Expr::col("starts_at").lt(at(to)))
        .and_where(Expr::col("ends_at").gt(at(from)));
    if let Some((time, id)) = after {
        q.and_where(
            Expr::tuple([Expr::col("starts_at"), Expr::col("id")])
                .gt(Expr::tuple([at(time), uuid(&id)])),
        );
    }
    let (sql, args) = statement(
        q.order_by(("s", "starts_at"), Order::Asc)
            .order_by(("s", "id"), Order::Asc)
            .limit(251),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
