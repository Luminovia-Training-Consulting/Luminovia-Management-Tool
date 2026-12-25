use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query, extension::postgres::PgFunc};
use sqlx::PgConnection;
pub(super) async fn create(
    db: &mut PgConnection,
    request: &str,
    hash: Vec<u8>,
    count: i32,
) -> sqlx::Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "planner_write_series"))
            .columns(["user_id", "request_id", "payload_digest", "created_count"])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                uuid(request),
                Expr::val(hash),
                Expr::val(count),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
pub(super) async fn exists(db: &mut PgConnection, id: &str) -> sqlx::Result<bool> {
    let q = Query::select()
        .column("id")
        .from(("private", "planner_write_series"))
        .and_where(Expr::col("id").eq(uuid(id)))
        .take();
    let (sql, args) = statement(Query::select().expr(Expr::exists(q)));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
pub(super) async fn known(db: &mut PgConnection, keys: Vec<String>) -> sqlx::Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .column("import_key")
            .from(("private", "planner_write_events"))
            .and_where(Expr::col("import_key").eq(PgFunc::any(Expr::val(keys).cast_as("text[]")))),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
