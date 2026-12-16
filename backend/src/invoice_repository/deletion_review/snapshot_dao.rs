//! Only fixed projections may supply the ordered deletion-plan fingerprints.
use futures_core::Stream;
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};
use std::pin::Pin;
pub(super) fn ordered<'a>(
    db: &'a mut PgConnection,
    owner: Option<&str>,
) -> Pin<Box<dyn Stream<Item = sqlx::Result<PgRow>> + Send + 'a>> {
    let mut select = Query::select();
    if let Some(id) = owner {
        select
            .expr(
                Func::cust("pg_catalog.to_jsonb")
                    .arg(Expr::col("r"))
                    .cast_as("text"),
            )
            .from_as(("public", "chat_rooms"), "r")
            .and_where(
                Expr::col(("r", "owner_id")).eq(crate::invoice_repository::builder::uuid(id)),
            )
            .order_by(("r", "id"), Order::Asc);
    } else {
        select
            .column("review_hash")
            .from(("private", "deletion_account_audit"))
            .order_by("review_hash", Order::Asc);
    }
    select.limit(super::LIMIT as u64 + 1);
    let (sql, args) = crate::invoice_repository::builder::statement(&select);
    sqlx::query_with(sql, args).fetch(db)
}
