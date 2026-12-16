use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query, extension::postgres::PgFunc};
use sqlx::PgConnection;

pub(super) async fn insert_series(
    db: &mut PgConnection,
    request: String,
    hash: Vec<u8>,
    count: i32,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "planner_write_series"))
            .columns(["user_id", "request_id", "payload_digest", "created_count"])
            .values_panic([
                Func::cust("auth.uid").into(),
                uuid(&request),
                Expr::val(hash),
                Expr::val(count),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn series_visible(db: &mut PgConnection, id: &str) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "planner_write_series"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .limit(1),
    );
    Ok(sqlx::query_scalar_with::<_, String, _>(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn known_keys(
    db: &mut PgConnection,
    keys: Vec<String>,
) -> Result<Vec<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("import_key")
            .from(("private", "planner_write_events"))
            .and_where(Expr::col("import_key").eq(PgFunc::any(Expr::val(keys).cast_as("text[]")))),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
