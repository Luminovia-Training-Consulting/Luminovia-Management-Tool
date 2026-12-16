use super::{DENIED, PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Order, Query};

pub(super) async fn authorize(db: &mut PgConnection, actor: &str, all: bool) -> Result<()> {
    let grant = Query::select()
        .column("permission")
        .from(("private", "reader_grants"))
        .and_where(text("permission").eq("finance.manage"))
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "reader_identity"))
            .and_where(Expr::col("operational"))
            .and_where(Expr::col("id").eq(uuid(actor)))
            .and_where(Expr::val(!all).or(Expr::exists(grant))),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn invoices(
    db: &mut PgConnection,
    actor: &str,
    all: bool,
    status: Option<String>,
    currency: Option<String>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for column in [
        "id",
        "user_id",
        "issued_on",
        "status",
        "total_amount",
        "due_on",
    ] {
        q.expr_as(text(column), column);
    }
    q.columns(["currency", "labels", "number", "display_name", "note"])
        .from(("private", "book_invoices"));
    if !all {
        q.and_where(Expr::col("user_id").eq(uuid(actor)));
    }
    if let Some(status) = status {
        q.and_where(text("status").eq(status));
    }
    if let Some(currency) = currency {
        q.and_where(Expr::col("currency").eq(currency));
    }
    let (sql, args) = statement(
        q.order_by(("book_invoices", "created_at"), Order::Desc)
            .order_by(("book_invoices", "id"), Order::Asc)
            .limit(1001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn receipts(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<(String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("invoice_id"), "invoice_id")
            .expr_as(text("id"), "id")
            .expr_as(text("amount"), "amount")
            .from(("private", "book_receipts"))
            .and_where(uuid_set("invoice_id", ids))
            .and_where(Expr::col("voided_at").is_null())
            .order_by(("book_receipts", "invoice_id"), Order::Asc)
            .order_by(("book_receipts", "id"), Order::Asc)
            .limit(8193),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
