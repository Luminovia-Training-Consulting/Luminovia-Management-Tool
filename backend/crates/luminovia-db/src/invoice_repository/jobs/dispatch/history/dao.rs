//! Bound SQL for the dispatch history projection.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn bookings(db: &mut PgConnection, job: &str) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("lecturer_id"), "lecturer_id")
            .column("display_name")
            .column("status")
            .expr_as(text("created_at"), "created_at")
            .column("invoiced")
            .from(("private", "dispatch_bookings"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .order_by("created_at", Order::Desc)
            .order_by("id", Order::Asc)
            .limit(50001),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn sessions(db: &mut PgConnection, job: &str) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("claim_id"), "claim_id")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("ends_at"), "ends_at")
            .expr_as(text("released_at"), "released_at")
            .from(("private", "dispatch_sessions"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .order_by("starts_at", Order::Asc)
            .order_by("ends_at", Order::Asc)
            .limit(50001),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn events(db: &mut PgConnection, job: &str) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("claim_id"), "claim_id")
            .column("event_type")
            .expr_as(text("created_at"), "created_at")
            .column("reason")
            .from(("private", "dispatch_events"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .order_by("created_at", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(50001),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn price(db: &mut PgConnection, job: &str) -> Result<PgRow, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("total_amount"), "total_amount")
            .expr_as(text("gross_total_amount"), "gross_total_amount")
            .column("pricing_mode")
            .from(("private", "dispatch_prices"))
            .and_where(Expr::col("id").eq(uuid(job))),
    );
    sqlx::query_with(sql, args).fetch_one(db).await
}

pub(super) async fn capacity(db: &mut PgConnection, job: &str) -> Result<Vec<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "dispatch_capacity"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .limit(50001),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

pub(super) async fn handover(db: &mut PgConnection, id: &str) -> Result<PgRow, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("job_id"), "job_id")
            .expr_as(text("lecturer_id"), "lecturer_id")
            .column("status")
            .column("invoiced")
            .column("emergency")
            .column("job_status")
            .column("billed")
            .column("occupied")
            .column("block")
            .column("courses")
            .column("staff")
            .from(("private", "handover_claims"))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    sqlx::query_with(sql, args).fetch_one(db).await
}

pub(super) async fn attached(
    db: &mut PgConnection,
    job: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("class_id"), "class_id")
            .columns(["class_name", "meeting_url"])
            .from(("private", "dispatch_attached"))
            .and_where(Expr::col("job_id").eq(uuid(job))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
