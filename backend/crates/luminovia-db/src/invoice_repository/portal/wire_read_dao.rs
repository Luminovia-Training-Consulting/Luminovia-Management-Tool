use super::Result;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;

pub(super) async fn identity(db: &mut PgConnection) -> Result<Option<(String, bool, bool, bool)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["operational", "participant", "guest"])
            .from(("private", "reader_identity"))
            .and_where(Expr::col("id").eq(crate::invoice_repository::builder::auth_uid())),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn permissions(db: &mut PgConnection) -> Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .distinct()
            .expr_as(text("permission"), "permission")
            .from(("private", "reader_grants"))
            .order_by("permission", Order::Asc),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn account_picture(
    db: &mut PgConnection,
    user_id: &str,
) -> Result<Option<(Option<String>, String, String, i64)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("version_id"), "version_id")
            .expr_as(text("updated_at"), "updated_at")
            .columns(["mime_type", "size_bytes"])
            .from(("private", "account_pictures"))
            .and_where(Expr::col("id").eq(uuid(user_id))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
