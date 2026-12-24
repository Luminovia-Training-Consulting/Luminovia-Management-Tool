use super::{LIMIT, PgConnection, PgRow, Result, bounded};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};

pub(super) async fn lock_claims(db: &mut PgConnection, key: &str) -> Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("claim_id"), "claim_id")
            .from(("private", "billing_lines"))
            .and_where(Expr::col("invoice_id").eq(uuid(key)))
            .order_by(("billing_lines", "claim_id"), Order::Asc)
            .limit(LIMIT as u64)
            .lock_exclusive(),
    );
    bounded(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn terms(db: &mut PgConnection, key: &str) -> Result<Vec<PgRow>> {
    local_context!(&mut *db,"review_invoice"=>key).await?;
    let mut q = Query::select();
    for column in [
        "claim_id",
        "total_amount",
        "due_on",
        "series_approval_id",
        "exception_approval_id",
        "gross_amount",
        "credit_amount",
        "series_due",
        "exception_amount",
        "exception_due",
    ] {
        q.expr_as(text(column), column);
    }
    let (sql, args) = statement(
        q.columns([
            "active",
            "interim",
            "claim_status",
            "currency",
            "kind",
            "series_currency",
            "exception_currency",
            "reserved",
        ])
        .from(("private", "invoice_review_terms"))
        .order_by(("invoice_review_terms", "claim_id"), Order::Asc)
        .limit(LIMIT as u64),
    );
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}
