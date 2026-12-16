//! Locked contact lookup used during handover revalidation.
use super::*;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, LockBehavior, LockType, Order, Query};

pub(super) async fn contacts(
    db: &mut PgConnection,
    source: &str,
    replacement: Option<&str>,
) -> std::result::Result<Vec<(String, String, bool)>, sqlx::Error> {
    let mut q = Query::select().to_owned();
    q.expr(Expr::col("id").cast_as("text"))
        .expr(Expr::col("organisation_id").cast_as("text"))
        .expr(Expr::col("archived_at").is_null())
        .from(("public", "organisation_contacts"))
        .and_where(
            Expr::col("id").is_in([
                uuid(source),
                Expr::val(replacement.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
            ]),
        )
        .order_by("id", Order::Asc)
        .lock_with_behavior(LockType::Update, LockBehavior::Nowait);
    let (sql, args) = statement(&q);
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
