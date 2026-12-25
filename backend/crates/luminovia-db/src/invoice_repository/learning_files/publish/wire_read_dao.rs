//! Bound statements for material publication locks and restoration.
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn withdraw(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("version_id"))
            .column("ownership_kind")
            .from(("private", "material_publish_withdraw"))
            .and_where(Expr::col("removed_at").is_null())
            .lock(LockType::Update),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn previous(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["category", "ownership_kind"])
            .expr_as(
                Expr::col("created_by").eq(crate::invoice_repository::builder::auth_uid()),
                "mine",
            )
            .expr_as(Expr::col("removed_at").is_null(), "live")
            .from(("private", "material_publish_shares"))
            .lock(LockType::Update),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn restore(db: &mut PgConnection, category: &str) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "material_publish_shares"))
            .value("category", category)
            .value("removed_at", Expr::Constant(Option::<String>::None.into()))
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
