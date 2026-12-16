use super::super::Result;
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn access(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["staff", "moderator", "wiki"])
            .from(("private", "knowledge_actor")),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn categories(db: &mut PgConnection, kind: &str) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["slug", "label_de", "label_en", "archived"])
            .from(("private", "knowledge_categories"))
            .and_where(Expr::col("kind").eq(kind))
            .order_by("label_de", sea_query::Order::Asc)
            .order_by("id", sea_query::Order::Asc)
            .limit(50001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
