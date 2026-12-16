use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn clear_activity(db: &mut PgConnection) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "oversight_write_activity"))
            .and_where(Expr::col("id").is_not_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
