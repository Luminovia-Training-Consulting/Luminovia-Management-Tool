use crate::invoice_repository::{
    MAX_PAYMENTS,
    builder::{statement, text, uuid},
};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;
pub(super) async fn managers(
    db: &mut PgConnection,
    self_allowed: bool,
) -> Result<Vec<String>, sqlx::Error> {
    let mut q = Query::select()
        .expr(text("id"))
        .from(("private", "receipt_managers"))
        .take();
    if !self_allowed {
        q.and_where(Expr::col("id").ne(crate::invoice_repository::builder::auth_uid()));
    }
    let (sql, args) = statement(q.order_by("id", Order::Asc).limit(MAX_PAYMENTS as u64 + 1));
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
pub(super) async fn claim(db: &mut PgConnection, correction: &str) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("claim_id"))
            .from(("private", "series_write_correction"))
            .and_where(Expr::col("id").eq(uuid(correction))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
