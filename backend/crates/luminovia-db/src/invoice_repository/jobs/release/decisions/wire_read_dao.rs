use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn finance(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "analytics_actor"))
            .and_where(Expr::col("finance").eq(true)),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn invoices(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("claim_id"), "claim_id")
            .column("number")
            .expr_as(text("status"), "status")
            .from(("private", "decision_invoices"))
            .order_by("created_at", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(50001),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

fn pending_query() -> sea_query::SelectStatement {
    let mut query = Query::select();
    query
        .expr_as(text("id"), "id")
        .expr_as(text("job_id"), "job_id")
        .column("title")
        .column("display_name")
        .expr_as(text("decided_at"), "decided_at")
        .from_as(("private", "decision_pending"), "d")
        .order_by(("d", "decided_at"), Order::Asc)
        .order_by(("d", "id"), Order::Asc)
        .limit(50001);
    query
}

pub(super) async fn pending(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(&pending_query());
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn target(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("job_id"), "job_id")
            .expr_as(text("lecturer_id"), "lecturer_id")
            .columns(["own", "billed", "emergency"])
            .from(("private", "decision_target")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn invoice_states(
    db: &mut PgConnection,
    claim: &str,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("status"), "status")
            .columns(["active", "paid"])
            .from(("private", "decision_invoices"))
            .and_where(Expr::col("claim_id").eq(uuid(claim)))
            .limit(50001),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_orders_by_native_columns() {
        let (sql, _) = statement(&pending_query());
        assert!(
            sql.0
                .contains(r#"ORDER BY "d"."decided_at" ASC, "d"."id" ASC"#)
        );
    }
}
