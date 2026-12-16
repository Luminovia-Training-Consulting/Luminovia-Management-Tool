//! Unlocked cancellation projections on the caller's authorized connection.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

/// Count the bounded set of confirmed claims for the reopening audit.
pub(super) async fn occupied(db: &mut PgConnection, job: &str) -> Result<usize, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "publication_claims"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .and_where(Expr::col("status").eq(Expr::Constant("confirmed".into())))
            .limit(50001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?.len())
}
