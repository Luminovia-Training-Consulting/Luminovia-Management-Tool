//! Session-bound lecturer history and exact revision lookup.
use super::{PgConnection, Result, amendments};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::postgres::PgRow;
pub(super) async fn detail(
    db: &mut PgConnection,
    actor: &str,
    claim: &str,
    version: Option<i32>,
) -> Result<PgRow> {
    let (sql, args) = statement(&amendments::dao::own(actor, claim, version));
    Ok(sqlx::query_with(sql, args).fetch_one(db).await?)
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
const HISTORY_PAGE_SIZE: u64 = 25;
const MAX_HISTORY_OFFSET: u64 = 100_000;

fn history_query(actor: &str, page: u32) -> Option<sea_query::SelectStatement> {
    let offset = u64::from(page).saturating_mul(HISTORY_PAGE_SIZE);
    if offset > MAX_HISTORY_OFFSET {
        return None;
    }
    let uid: Expr = crate::invoice_repository::builder::auth_uid();
    Some(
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
            .limit(HISTORY_PAGE_SIZE + 1)
            .offset(offset)
            .take(),
    )
}
type Case = (String, String, String, String, String, String, String);
pub(super) async fn history(db: &mut PgConnection, actor: &str, page: u32) -> Result<Vec<Case>> {
    let Some(q) = history_query(actor, page) else {
        return Ok(Vec::new());
    };
    let (sql, args) = statement(&q);
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn upcoming(
    db: &mut PgConnection,
    actor: &str,
    now: jiff::Timestamp,
) -> Result<Vec<(String, String, String)>> {
    let future = Query::select()
        .column(("s", "claim_id"))
        .from_as(("private", "planner_slots"), "s")
        .and_where(Expr::col(("s", "lecturer_id")).eq(uuid(actor)))
        .and_where(Expr::col(("s", "claim_id")).equals(("c", "id")))
        .and_where(
            Expr::col(("s", "starts_at")).gt(Expr::val(now.to_string())
                .cast_as("text")
                .cast_as("timestamptz")),
        )
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("c", "job_id")).cast_as("text"))
            .columns([("c", "title"), ("c", "time_zone")])
            .from_as(("private", "discovery_assignment"), "c")
            .and_where(Expr::exists(future))
            .order_by(("c", "created_at"), Order::Desc)
            .order_by(("c", "id"), Order::Desc)
            .limit(100),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

#[cfg(test)]
#[test]
fn history_query_enforces_max_offset() {
    let actor = "00000000-0000-4000-8000-000000000001";
    assert!(history_query(actor, 0).is_some());
    assert!(history_query(actor, 4_000).is_some());
    assert!(history_query(actor, 4_001).is_none());
    assert!(history_query(actor, u32::MAX).is_none());
}
