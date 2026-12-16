use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn original_exists(
    db: &mut PgConnection,
    hash: &str,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(("private", "receivable_original"))
            .and_where(Expr::col("document_sha256").eq(hash.to_owned())),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
