use super::{BAD, PgConnection, Result};
use crate::invoice_repository::{
    builder::{statement, text, uuid},
    context_dao::Lock,
};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::postgres::PgRow;
pub(super) async fn invoice(db: &mut PgConnection, key: &str) -> Result<PgRow> {
    let invoices = ("private", "billing_invoices");
    let (sql, args) = statement(
        Query::select()
            .expr(Lock::column("invoice:", "user_id"))
            .from(invoices)
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    let (sql, args) = statement(
        Query::select()
            .expr(text("user_id"))
            .column("status")
            .expr(text("total_amount"))
            .column("currency")
            .expr(Expr::col("series_approval_id").is_not_null())
            .column("note")
            .expr(Expr::col("reviewed_by").eq(Func::cust("auth.uid")))
            .from(invoices)
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock_exclusive(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(BAD)
}

pub(super) async fn void_target(db: &mut PgConnection, key: &str) -> Result<String> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("invoice_id"))
            .expr(
                Func::cust("set_config")
                    .arg("luminovia.void_payment")
                    .arg(text("id"))
                    .arg(true),
            )
            .from(("private", "billing_payments"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(BAD)
}
