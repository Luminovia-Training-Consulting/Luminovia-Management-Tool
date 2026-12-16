use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;
pub(super) async fn intake(db: &mut PgConnection) -> sqlx::Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "coursework_actor"))
            .and_where(Expr::col("intake"))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn published(db: &mut PgConnection, key: &str) -> sqlx::Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("published_version")
            .from(("private", "coursework_definitions"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("version").eq(Expr::col("published_version"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
