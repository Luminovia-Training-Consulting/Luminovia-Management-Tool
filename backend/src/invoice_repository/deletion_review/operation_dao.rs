use super::*;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) async fn has_incomplete(db: &mut PgConnection, kind: &str, id: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "deletion_operations"))
            .and_where(Expr::col("kind").eq(kind.to_owned()))
            .and_where(Expr::col("target_id").eq(uuid(id)))
            .and_where(Expr::col("status").ne("completed"))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
