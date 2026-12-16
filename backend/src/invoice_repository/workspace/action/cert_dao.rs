use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn active(db: &mut PgConnection, user: &str) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "ws_edit_cert"))
            .and_where(Expr::col("user_id").eq(uuid(user)))
            .and_where(Expr::col("revoked_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
