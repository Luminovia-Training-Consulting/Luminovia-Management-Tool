use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::postgres::PgRow;
fn nullable(id: Option<&str>) -> Expr {
    Expr::val(id.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid")
}
pub(super) async fn intervals(
    db: &mut PgConnection,
    job: Option<&str>,
    claim: Option<&str>,
) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "portable_intervals"))
            .and_where(
                Expr::col("job_id")
                    .eq(nullable(job))
                    .or(Expr::col("claim_id").eq(nullable(claim))),
            )
            .order_by("starts_at", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(61),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn topics(
    db: &mut PgConnection,
    template: Option<&str>,
    job: Option<&str>,
) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["kind", "label_de", "label_en"])
            .from(("private", "portable_topics"))
            .and_where(
                Expr::col("template_id")
                    .eq(nullable(template))
                    .or(Expr::col("job_id").eq(nullable(job))),
            )
            .order_by("kind", Order::Asc)
            .order_by("label_de", Order::Asc)
            .order_by("label_en", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(51),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn amount(db: &mut PgConnection, id: &str) -> Result<Option<String>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("amount"))
            .from(("private", "pricing_internal"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("amount").is_not_null()),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn files(db: &mut PgConnection, id: &str, job: bool) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr(text("id"))
        .columns(["original_name", "sha256"])
        .expr(Expr::col("size_bytes").cast_as("bigint"))
        .order_by("id", Order::Asc)
        .limit(11);
    if job {
        q.expr(text("version_id"))
            .expr_as(Expr::col("scope"), "audience")
            .expr_as(Expr::Constant("material".into()), "category")
            .from(("private", "portable_job_files"))
            .and_where(Expr::col("job_id").eq(uuid(id)));
    } else {
        q.expr_as(
            Expr::val(Option::<String>::None).cast_as("text"),
            "version_id",
        )
        .columns(["audience", "category"])
        .from(("private", "portable_course_files"))
        .and_where(Expr::col("run_id").eq(uuid(id)));
    }
    let (s, a) = statement(&q);
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
