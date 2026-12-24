use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::postgres::PgRow;

pub(super) async fn lock_active(db: &mut PgConnection) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("ownership_kind"))
            .expr(text("version_id"))
            .from(("private", "ws_lock_resource"))
            .and_where(Expr::col("removed_at").is_null())
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn removable(db: &mut PgConnection, id: &str) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "ws_files"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("can_remove").eq(true)),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
