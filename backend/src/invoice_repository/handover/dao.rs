use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;
pub(super) async fn members(
    db: &mut PgConnection,
    org: Option<&str>,
    limit: u64,
) -> sqlx::Result<Vec<(String, String, String)>> {
    let mut query = Query::select()
        .expr(text("id"))
        .columns(["name", "time_zone"])
        .from(("private", "spend_members"))
        .order_by("name", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(limit)
        .take();
    if let Some(key) = org {
        query.and_where(Expr::col("id").eq(uuid(key)));
    }
    let (sql, args) = statement(&query);
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
