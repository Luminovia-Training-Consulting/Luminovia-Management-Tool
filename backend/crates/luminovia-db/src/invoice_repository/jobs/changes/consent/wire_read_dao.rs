//! Scoped reads for assignment change consent.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn cases(db: &mut PgConnection) -> sqlx::Result<Vec<PgRow>> {
    let mut q = Query::select();
    for field in ["id", "claim_id", "lecturer_id", "requester_id"] {
        q.expr_as(text(field), field);
    }
    q.columns(["reason", "status", "version"]);
    for field in ["original", "proposed"] {
        q.expr_as(text(field), field);
    }
    q.column("source_hash");
    for field in [
        "manager_approved_by",
        "manager_approved_at",
        "lecturer_approved_at",
    ] {
        q.expr_as(text(field), field);
    }
    q.expr_as(text("shared_schedule_group_id"), "group_id")
        .columns([
            "shared_schedule_offer_hash",
            "requires_coordination",
            "requested_by_customer",
            "staff_direct",
        ])
        .from_as(("private", "consent_requests"), "r")
        .order_by(("r", "id"), Order::Asc)
        .limit(21)
        .lock_exclusive();
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn detail(db: &mut PgConnection, key: &str) -> sqlx::Result<Option<PgRow>> {
    let mut q = Query::select();
    q.expr_as(text("claim_id"), "claim_id")
        .column("run_id")
        .expr_as(text("group_id"), "group_id")
        .column("requires_coordination")
        .expr_as(text("lecturer_id"), "lecturer_id")
        .column("staff_direct")
        .expr_as(text("original"), "original")
        .expr_as(text("proposed"), "proposed")
        .from(("private", "change_details"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("review").not());
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn pending(
    db: &mut PgConnection,
    key: &str,
    run: Option<&str>,
) -> sqlx::Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "change_details"))
            .and_where(Expr::col("id").ne(uuid(key)))
            .and_where(Expr::col("requester_id").eq(crate::invoice_repository::builder::auth_uid()))
            .and_where(Expr::col("status").eq(Expr::Constant("submitted".into())))
            .and_where(Expr::col("run_id").eq(Expr::val(run.map(str::to_owned))))
            .and_where(Expr::col("requires_coordination"))
            .and_where(Expr::col("group_id").is_null())
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
