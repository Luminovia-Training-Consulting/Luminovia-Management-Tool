use super::*;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query};

fn now() -> Expr {
    Func::cust("pg_catalog.clock_timestamp").into()
}
fn actor() -> Expr {
    Func::cust("auth.uid").into()
}

pub(super) async fn request(
    db: &mut PgConnection,
    request: &str,
) -> Result<Option<sqlx::postgres::PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("status"), "status")
            .column("kind")
            .expr_as(text("target_id"), "target_id")
            .expr_as(text("plan_id"), "plan_id")
            .column("authority")
            .expr_as(text("authorization_context"), "authorization_context")
            .column("applied")
            .expr_as(text("organisation_id"), "organisation_id")
            .expr_as(text("scope"), "scope")
            .from(("private", "deletion_operations"))
            .and_where(Expr::col("actor_id").eq(actor()))
            .and_where(Expr::col("request_id").eq(uuid(request))),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn valid_plan(
    db: &mut PgConnection,
    plan: &str,
) -> Result<Option<sqlx::postgres::PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "deletion_plans"))
            .and_where(Expr::col("id").eq(uuid(plan)))
            .and_where(Expr::col("actor_id").eq(actor()))
            .and_where(Expr::col("expires_at").gt(now())),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn plan(
    db: &mut PgConnection,
    plan: &str,
) -> Result<Option<(String, String, String)>> {
    let mut existing_operation = Query::select();
    existing_operation
        .expr(Expr::Constant(1.into()))
        .from(("private", "deletion_operations"))
        .and_where(Expr::col(("deletion_operations", "plan_id")).equals(("deletion_plans", "id")));
    let (sql, args) = statement(
        Query::select()
            .column("kind")
            .expr_as(text("target_id"), "target_id")
            .expr_as(text("snapshot"), "snapshot")
            .from(("private", "deletion_plans"))
            .and_where(Expr::col("id").eq(uuid(plan)))
            .and_where(Expr::col("actor_id").eq(actor()))
            .and_where(Expr::col("expires_at").gt(now()))
            .and_where(Expr::exists(existing_operation).not())
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
