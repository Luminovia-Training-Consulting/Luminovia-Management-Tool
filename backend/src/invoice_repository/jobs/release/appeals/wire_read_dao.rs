//! Read projections for assignment appeals. The caller retains its scoped connection.
use super::{PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement};

pub(super) async fn settings(db: &mut PgConnection) -> Result<Option<(String, i32, i32)>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["mode", "lead_hours", "revision"])
            .from(("private", "appeal_policy")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn manager(db: &mut PgConnection) -> Result<Option<bool>> {
    let (sql, args) = statement(
        Query::select()
            .column("manager")
            .from(("private", "market_actor")),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn cases(
    db: &mut PgConnection,
    history: bool,
    at: Option<String>,
    key: Option<String>,
) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(&cases_query(history, at, key));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

fn cases_query(history: bool, at: Option<String>, key: Option<String>) -> SelectStatement {
    let mut q = Query::select();
    for field in ["id", "claim_id", "job_id"] {
        q.expr_as(text(field), field);
    }
    q.columns(["title", "display_name", "status"])
        .expr_as(text("created_at"), "created_at")
        .expr_as(text("resolved_at"), "resolved_at")
        .columns(["claim_status", "own", "invoiced", "emergency"])
        .from_as(("private", "release_items_v2"), "w");
    let column = if history { "resolved_at" } else { "created_at" };
    if history {
        q.and_where(Expr::col(("w", "status")).ne("pending"));
    } else {
        q.and_where(Expr::col(("w", "status")).eq("pending"));
    }
    if let (Some(at), Some(key)) = (at, key) {
        let time = Expr::val(at).cast_as("text").cast_as("timestamptz");
        q.and_where(
            Expr::col(("w", column))
                .lt(time.clone())
                .or(Expr::col(("w", column))
                    .eq(time)
                    .and(Expr::col(("w", "id")).gt(uuid(&key)))),
        );
    }
    q.order_by(("w", column), Order::Desc)
        .order_by(("w", "id"), Order::Asc)
        .limit(201);
    q
}

pub(super) async fn page(
    db: &mut PgConnection,
    pending: bool,
    at: Option<String>,
    key: Option<String>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for field in ["claim_id", "job_id"] {
        q.expr_as(text(field), field);
    }
    q.columns(["title", "display_name", "removal_reason", "reason"])
        .expr_as(text("created_at"), "created_at")
        .columns(["decision", "decision_reason"])
        .from_as(("private", "appeal_history"), "h")
        .and_where(if pending {
            Expr::col("decision").is_null()
        } else {
            Expr::col("decision").is_not_null()
        });
    if let (Some(at), Some(key)) = (at, key) {
        let time = Expr::val(at).cast_as("text").cast_as("timestamptz");
        q.and_where(
            Expr::col(("h", "created_at"))
                .lt(time.clone())
                .or(Expr::col(("h", "created_at"))
                    .eq(time)
                    .and(Expr::col(("h", "claim_id")).lt(uuid(&key)))),
        );
    }
    let (sql, args) = statement(
        q.order_by(("h", "created_at"), Order::Desc)
            .order_by(("h", "claim_id"), Order::Desc)
            .limit(30),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn events(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("actor_id"), "actor_id")
            .column("reason")
            .from_as(("private", "appeal_events"), "e")
            .order_by(("e", "created_at"), Order::Desc)
            .order_by(("e", "id"), Order::Desc)
            .limit(50001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn own(db: &mut PgConnection) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("removal_event_id"), "removal_event_id")
            .column("reason")
            .from(("private", "appeal_write_own")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_values_are_bound() {
        let (sql, _) = statement(&cases_query(
            false,
            Some("2026-12-16T12:00:00Z".into()),
            Some("00000000-0000-0000-0000-000000000001".into()),
        ));
        assert!(sql.0.contains("$1"));
        assert!(sql.0.contains("$2"));
        assert!(!sql.0.contains("2026-12-16"));
        assert!(!sql.0.contains("00000000-0000"));
    }
}
