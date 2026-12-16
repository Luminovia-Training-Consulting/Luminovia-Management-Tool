//! Typed SQL access for visible assignment change pages.
use super::super::*;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::postgres::PgRow;

pub(super) async fn visible_page(
    db: &mut PgConnection,
    history: Option<bool>,
    job_id: Option<String>,
    claim_id: Option<String>,
    company_only: bool,
    after_at: Option<String>,
    after_id: Option<String>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for field in ["id", "claim_id", "status", "created_at"] {
        q.expr_as(text(field), field);
    }
    q.columns(["reason", "requires_coordination"])
        .expr_as(text("group_id"), "group_id")
        .columns([
            "review",
            "job_id",
            "title",
            "time_zone",
            "run_id",
            "cancel",
            "staff",
            "lecturer_name",
        ])
        .from(("private", "change_visible"));
    if let Some(history) = history {
        let closed = Expr::col("status").is_in(["applied", "rejected", "withdrawn"]);
        q.and_where(if history { closed } else { closed.not() });
    }
    if let Some(job) = job_id {
        q.and_where(Expr::col("current_job").eq(uuid(&job)))
            .and_where(Expr::col("job_id").eq(job));
    }
    if let Some(claim) = claim_id {
        q.and_where(Expr::col("claim_id").eq(uuid(&claim)));
    }
    if company_only {
        q.and_where(Expr::col("review"));
    }
    match (after_at, after_id) {
        (Some(at), Some(id)) => {
            let time = Expr::val(at).cast_as("text").cast_as("timestamptz");
            q.and_where(
                Expr::col("created_at")
                    .lt(time.clone())
                    .or(Expr::col("created_at")
                        .eq(time)
                        .and(Expr::col("id").gt(uuid(&id)))),
            );
        }
        (None, None) => {}
        _ => return Err(BAD),
    }
    let (sql, args) = statement(
        q.order_by(("change_visible", "created_at"), Order::Desc)
            .order_by(("change_visible", "id"), Order::Asc)
            .limit(41),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) type GroupRow = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    bool,
    Option<bool>,
);
pub(super) async fn groups(db: &mut PgConnection, ids: &[&String]) -> Result<Vec<GroupRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("group_id"))
            .expr(text("id"))
            .expr(text("status"))
            .columns([
                "run_id",
                "shared_schedule_offer_hash",
                "repriced",
                "commissioned",
            ])
            .from(("private", "change_group"))
            .and_where(crate::invoice_repository::builder::uuid_set(
                "group_id", ids,
            ))
            .limit(50001),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
