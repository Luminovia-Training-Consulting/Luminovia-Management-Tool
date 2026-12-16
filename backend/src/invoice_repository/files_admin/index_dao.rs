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
pub(super) async fn pdfs(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let mut q = Query::select();
    q.expr(Expr::col("id").cast_as("text"))
        .expr(Expr::col("document_id").cast_as("text"))
        .from(("private", "filing_versions"))
        .and_where(crate::invoice_repository::builder::uuid_set("id", ids))
        .and_where(Expr::col("status").eq(Expr::Constant("clean".into())))
        .and_where(Expr::col("mime_type").eq(Expr::Constant("application/pdf".into())));
    let (s, v) = crate::invoice_repository::builder::statement(&q);
    sqlx::query_as_with(s, v).fetch_all(db).await
}
pub(super) async fn job_pdf(
    db: &mut PgConnection,
    job: &str,
    hash: &str,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let mut q = Query::select();
    q.expr(Expr::col("id").cast_as("text"))
        .expr(Expr::col("document_id").cast_as("text"))
        .from(("private", "filing_versions"))
        .and_where(Expr::col("job_id").eq(crate::invoice_repository::builder::uuid(job)))
        .and_where(Expr::col("sha256").eq(hash))
        .and_where(Expr::col("status").eq(Expr::Constant("clean".into())))
        .and_where(Expr::col("mime_type").eq(Expr::Constant("application/pdf".into())));
    let (s, v) = crate::invoice_repository::builder::statement(&q);
    sqlx::query_as_with(s, v).fetch_all(db).await
}
pub(super) async fn own_pdf(
    db: &mut PgConnection,
    owner: &str,
    hash: &str,
    bytes: i64,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let mut q = Query::select();
    q.expr(Expr::col("document_id").cast_as("text"))
        .expr(Expr::col("id").cast_as("text"))
        .from(("private", "filing_versions"))
        .and_where(Expr::col("owner_id").eq(sea_query::Func::cust("auth.uid")))
        .and_where(Expr::col("owner_id").eq(crate::invoice_repository::builder::uuid(owner)))
        .and_where(Expr::col("sha256").eq(hash))
        .and_where(Expr::col("size_bytes").eq(bytes))
        .and_where(Expr::col("scope").eq(Expr::Constant("personal".into())))
        .and_where(Expr::col("kind").eq(Expr::Constant("material".into())))
        .and_where(Expr::col("document_status").eq(Expr::Constant("clean".into())))
        .and_where(Expr::col("current_version_id").eq(Expr::col("id")))
        .and_where(Expr::col("status").eq(Expr::Constant("clean".into())))
        .and_where(Expr::col("mime_type").eq(Expr::Constant("application/pdf".into())));
    let (s, v) = crate::invoice_repository::builder::statement(&q);
    sqlx::query_as_with(s, v).fetch_all(db).await
}
