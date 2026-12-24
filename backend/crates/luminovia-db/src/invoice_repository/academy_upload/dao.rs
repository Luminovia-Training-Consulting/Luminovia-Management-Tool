//! SeaQuery locks and actor facts for academy upload authorization.
use super::{DENIED, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, LockType, Order, Query};
use sqlx::PgConnection;

pub(super) async fn actor(db: &mut PgConnection) -> Result<(String, String)> {
    let (sql, args) = statement(
        Query::select()
            .column("edition")
            .from(("private", "academy_upload_lock_installation"))
            .lock(LockType::Share),
    );
    let edition: String = sqlx::query_scalar_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "academy_upload_lock_profile"))
            .lock(LockType::Share),
    );
    let profile = sqlx::query_scalar_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let (sql, args) = statement(
        Query::select()
            .column("role")
            .from(("private", "academy_upload_lock_roles"))
            .order_by("role", Order::Asc)
            .lock(LockType::Share),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok((profile, edition))
}
pub(super) async fn expiry(
    db: &mut PgConnection,
) -> std::result::Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("expires_at").cast_as("text"), "expires_at")
            .from(("private", "academy_actor"))
            .and_where(Expr::col("admin").eq(true))
            .and_where(Expr::col("administrator").eq(true))
            .and_where(Expr::col("operational").eq(true)),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn version(
    db: &mut PgConnection,
    icon: bool,
) -> std::result::Result<Option<i32>, sqlx::Error> {
    let table = if icon {
        "academy_upload_lock_icon"
    } else {
        "academy_upload_lock_logo"
    };
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("version").cast_as("int"))
            .from(("private", table)),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
