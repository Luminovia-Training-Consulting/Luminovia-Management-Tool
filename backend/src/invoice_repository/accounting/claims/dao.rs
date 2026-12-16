use super::{LIMIT, PgConnection, PgRow, Result, bounded};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Order, Query, extension::postgres::PgExpr};

pub(super) async fn candidates(
    db: &mut PgConnection,
    at: Option<&str>,
    key: Option<&str>,
    filter: &str,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr_as(text("claim_id"), "claim_id")
        .expr_as(text("job_id"), "job_id")
        .column("title")
        .expr_as(text("organisation_id"), "organisation_id")
        .columns(["organisation_name", "currency"])
        .expr_as(text("gross_total_amount"), "gross_total_amount")
        .expr_as(text("accepted_at"), "accepted_at")
        .column("capacity")
        .from(("private", "register_candidates"))
        .and_where(
            Expr::col("title")
                .ilike(filter.to_owned())
                .or(Expr::col("organisation_name").ilike(filter.to_owned())),
        );
    if let Some((at, key)) = at.zip(key) {
        q.and_where(
            Expr::tuple([Expr::col("accepted_at"), Expr::col("claim_id")]).lt(Expr::tuple([
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
                uuid(key),
            ])),
        );
    }
    let (sql, args) = statement(
        q.order_by(("register_candidates", "accepted_at"), Order::Desc)
            .order_by(("register_candidates", "claim_id"), Order::Desc)
            .limit(200),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn released(db: &mut PgConnection, ids: &[&str]) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("source_claim_id"), "source_claim_id")
            .expr_as(text("released_gross"), "released_gross")
            .from(("private", "register_released"))
            .and_where(uuid_set("source_claim_id", ids))
            .and_where(Expr::col("released_gross").is_not_null())
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn staffing(db: &mut PgConnection, ids: &[&str]) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("claim_id"), "claim_id")
            .expr_as(text("job_id"), "job_id")
            .expr_as(text("accepted_at"), "accepted_at")
            .expr_as(text("status"), "status")
            .expr_as(text("billed"), "billed")
            .from(("private", "register_staffing"))
            .and_where(uuid_set("job_id", ids))
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn sessions(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<(String, String, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("claim_id"), "claim_id")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("released_at"), "released_at")
            .from(("private", "register_staffing_sessions"))
            .and_where(uuid_set("claim_id", ids))
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
