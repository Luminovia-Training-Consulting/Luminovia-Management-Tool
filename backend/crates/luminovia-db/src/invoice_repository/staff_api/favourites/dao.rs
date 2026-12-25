//! Saved references are not grants. Only visible targets can supply labels.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, OnConflict, Order, Query};
use sqlx::{Error, PgConnection};
const CAP: u64 = super::LIMIT as u64 + 1;
pub(super) async fn items(
    db: &mut PgConnection,
) -> Result<Vec<(String, String, String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .column(("f", "kind"))
            .expr(Expr::col(("f", "resource_id")).cast_as("text"))
            .column(("t", "label"))
            .expr(Expr::col(("f", "created_at")).cast_as("text"))
            .from_as(("private", "favourite_items"), "f")
            .join_as(
                JoinType::InnerJoin,
                ("private", "favourite_targets"),
                "t",
                Expr::col(("t", "kind"))
                    .equals(("f", "kind"))
                    .and(Expr::col(("t", "id")).equals(("f", "resource_id"))),
            )
            .order_by(("f", "created_at"), Order::Desc)
            .order_by(("f", "resource_id"), Order::Asc)
            .order_by(("f", "kind"), Order::Asc)
            .limit(CAP),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn organisations(
    db: &mut PgConnection,
    folded: String,
) -> Result<Vec<(String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("name")
            .from(("private", "favourite_organisations"))
            .and_where(
                Expr::from(
                    Func::cust("strpos")
                        .arg(Func::lower(Expr::col("name")))
                        .arg(folded),
                )
                .gt(0i32),
            )
            .order_by("name", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(100),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn visible(db: &mut PgConnection, kind: &str, id: &str) -> Result<bool, Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "favourite_targets"))
            .and_where(Expr::col("kind").eq(kind.to_owned()))
            .and_where(Expr::col("id").eq(uuid(id)))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn keys(db: &mut PgConnection) -> Result<Vec<(String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .column("kind")
            .expr(text("resource_id"))
            .from(("private", "favourite_items"))
            .limit(CAP),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn insert(db: &mut PgConnection, kind: String, id: &str) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "favourite_write_add"))
            .columns(["user_id", "kind", "resource_id"])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(kind),
                uuid(id),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
