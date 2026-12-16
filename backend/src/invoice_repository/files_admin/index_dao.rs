use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;

pub(super) async fn versions(
    db: &mut PgConnection,
    document: &str,
    version: Option<&str>,
    before: Option<i32>,
) -> Result<Vec<sqlx::postgres::PgRow>, sqlx::Error> {
    let mut q = Query::select();
    q.expr(Expr::col("id").cast_as("text"))
        .column("version")
        .column("status")
        .expr(Expr::col("created_at").cast_as("text"))
        .column("original_name")
        .column("sha256")
        .from(("private", "filing_versions"))
        .and_where(Expr::col("document_id").eq(crate::invoice_repository::builder::uuid(document)));
    if let Some(v) = version {
        q.and_where(Expr::col("id").eq(crate::invoice_repository::builder::uuid(v)));
    }
    if let Some(n) = before {
        q.and_where(Expr::col("version").lt(n));
    }
    q.order_by("version", Order::Desc).limit(250);
    let (s, v) = crate::invoice_repository::builder::statement(&q);
    sqlx::query_with(s, v).fetch_all(db).await
}
