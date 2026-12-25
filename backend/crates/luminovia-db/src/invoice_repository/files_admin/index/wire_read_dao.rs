use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement};
use sqlx::PgConnection;

fn literal(s: &'static str) -> Expr {
    Expr::Constant(s.into())
}

fn pdf_filter(q: &mut SelectStatement) {
    q.and_where(Expr::col("status").eq(literal("clean")))
        .and_where(Expr::col("mime_type").eq(literal("application/pdf")));
}

fn pairs() -> SelectStatement {
    Query::select()
        .expr(Expr::col("id").cast_as("text"))
        .expr(Expr::col("document_id").cast_as("text"))
        .from(("private", "filing_versions"))
        .take()
}

pub(super) async fn pdfs(
    db: &mut PgConnection,
    ids: Vec<String>,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let mut q = pairs();
    q.and_where(
        Expr::col("id").eq(sea_query::extension::postgres::PgFunc::any(
            Expr::val(ids).cast_as("text[]").cast_as("uuid[]"),
        )),
    );
    pdf_filter(&mut q);
    let (sql, args) = statement(&q);
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn job_pdf(
    db: &mut PgConnection,
    job: String,
    hash: String,
) -> Result<Option<(String, String)>, sqlx::Error> {
    let mut q = pairs();
    q.and_where(Expr::col("job_id").eq(uuid(&job)))
        .and_where(Expr::col("sha256").eq(hash));
    pdf_filter(&mut q);
    q.order_by("id", Order::Asc).limit(1);
    let (sql, args) = statement(&q);
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn own_pdf(
    db: &mut PgConnection,
    owner: String,
    hash: String,
    bytes: i64,
) -> Result<Option<String>, sqlx::Error> {
    let mut q = Query::select();
    q.expr(Expr::col("id").cast_as("text"))
        .from(("private", "filing_versions"))
        .and_where(Expr::col("owner_id").eq(crate::invoice_repository::builder::auth_uid()))
        .and_where(Expr::col("owner_id").eq(uuid(&owner)))
        .and_where(Expr::col("sha256").eq(hash))
        .and_where(Expr::col("size_bytes").eq(bytes))
        .and_where(Expr::col("scope").eq(literal("personal")))
        .and_where(Expr::col("kind").eq(literal("material")))
        .and_where(Expr::col("document_status").eq(literal("clean")))
        .and_where(Expr::col("current_version_id").eq(Expr::col("id")));
    pdf_filter(&mut q);
    q.order_by("document_id", Order::Asc).limit(1);
    let (sql, args) = statement(&q);
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
