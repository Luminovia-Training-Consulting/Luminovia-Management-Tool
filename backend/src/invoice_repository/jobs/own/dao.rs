//! Session-bound lecturer history and exact revision lookup.
use super::{PgConnection, Result, amendments};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::postgres::PgRow;
pub(super) async fn detail(
    db: &mut PgConnection,
    actor: &str,
    claim: &str,
    version: Option<i32>,
) -> Result<PgRow> {
    Ok(sqlx::query(amendments::OWN_DETAIL)
        .bind(actor)
        .bind(claim)
        .bind(version)
        .fetch_one(db)
        .await?)
}
pub(super) async fn slots(
    db: &mut PgConnection,
    claim: &str,
) -> Result<Vec<(String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "planner_slots"))
            .and_where(Expr::col("claim_id").eq(uuid(claim)))
            .order_by("starts_at", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(10001),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
type Case = (String, String, String, String, String, String, String);
pub(super) async fn history(db: &mut PgConnection, actor: &str, page: u32) -> Result<Vec<Case>> {
    let uid: Expr = Func::cust("auth.uid").into();
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("claim_id"))
            .column("event_type")
            .expr(text("created_at"))
            .expr(text("job_id"))
            .columns(["title", "time_zone"])
            .from(("private", "discovery_case_history"))
            .and_where(uid.eq(uuid(actor)))
            .order_by("created_at", Order::Desc)
            .order_by("id", Order::Desc)
            .limit(26)
            .offset(u64::from(page) * 25),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn upcoming(
    db: &mut PgConnection,
    actor: &str,
    now: jiff::Timestamp,
) -> Result<Vec<(String, String, String)>> {
    Ok(sqlx::query_as(
        "select c.job_id::text,c.title,c.time_zone from private.discovery_assignment c
            join private.reader_customer_jobs j on j.id=c.job_id
            where exists(select from private.planner_slots s where s.lecturer_id=$1::text::uuid
             and s.claim_id=c.id and s.starts_at>$2::text::timestamptz)
            order by c.created_at desc,c.id desc limit 100",
    )
    .bind(actor)
    .bind(now.to_string())
    .fetch_all(db)
    .await?)
}
