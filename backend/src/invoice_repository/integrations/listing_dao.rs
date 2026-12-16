use super::{LIMIT, PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query};
pub(super) async fn hooks(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("created_at"), "created_at")
            .expr_as(text("expires_at"), "expires_at")
            .columns([
                "destination",
                "premium_events",
                "label",
                "accounting_events",
                "revoked",
                "key_revoked",
                "issuer_authorized",
                "purpose",
                "integration_version",
                "version",
                "accounting_authorized",
            ])
            .from_as(("private", "integration_hooks"), "h")
            .order_by(("h", "created_at"), Order::Desc)
            .order_by(("h", "id"), Order::Asc)
            .limit(LIMIT as u64),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn events(
    db: &mut PgConnection,
    keys: Vec<String>,
    since: String,
) -> Result<Vec<PgRow>> {
    let hooks = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(keys).cast_as("text[]").cast_as("uuid[]")),
            "hook_id",
        )
        .take();
    let latest = Query::select()
        .columns([
            "subscription_id",
            "id",
            "event_id",
            "event_type",
            "occurred_at",
            "attempts",
            "state",
            "available_at",
            "premium_version",
            "academy_release_commit",
        ])
        .from(("private", "integration_deliveries"))
        .and_where(Expr::col("subscription_id").equals(("h", "hook_id")))
        .and_where(
            Expr::col("occurred_at").gte(Expr::val(since).cast_as("text").cast_as("timestamptz")),
        )
        .order_by("occurred_at", Order::Desc)
        .order_by("id", Order::Desc)
        .limit(10)
        .take();
    let mut q = Query::select();
    for field in [
        "subscription_id",
        "id",
        "event_id",
        "occurred_at",
        "available_at",
    ] {
        q.expr_as(text(field), field);
    }
    let (s, a) = statement(
        q.columns(["event_type", "state", "academy_release_commit"])
            .expr_as(Expr::col("attempts").cast_as("int"), "attempts")
            .expr_as(
                Expr::col("premium_version").cast_as("int"),
                "premium_version",
            )
            .from_subquery(hooks, "h")
            .join_lateral(
                JoinType::InnerJoin,
                latest,
                "d",
                Expr::Constant(true.into()),
            )
            .order_by(("d", "subscription_id"), Order::Asc)
            .order_by(("d", "occurred_at"), Order::Desc)
            .order_by(("d", "id"), Order::Asc),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
