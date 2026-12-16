use crate::invoice_repository::builder::{statement, uuid_set};
use sea_query::{Expr, ExprTrait, LockType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn legacy(
    db: &mut PgConnection,
    dates: Vec<String>,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .columns(["body", "display_name"])
            .expr_as(Expr::col("created_at").cast_as("text"), "created_at")
            .expr_as(Expr::col("edited_at").cast_as("text"), "edited_at")
            .from(("private", "archives_live"))
            .and_where(
                Expr::col("created_at").eq(sea_query::extension::postgres::PgFunc::any(
                    Expr::val(dates).cast_as("text[]").cast_as("timestamptz[]"),
                )),
            ),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn version(db: &mut PgConnection, key: i32) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "archives_versions"))
            .and_where(Expr::col("version").eq(key)),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn messages(
    db: &mut PgConnection,
    ids: &[String],
    lock: bool,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut query = Query::select();
    query
        .column("id")
        .from((
            "private",
            if lock {
                "archives_lock_message"
            } else {
                "archives_live"
            },
        ))
        .and_where(uuid_set("id", ids));
    if lock {
        query.order_by("id", Order::Asc).lock(LockType::Share);
    }
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch_all(db).await
}
