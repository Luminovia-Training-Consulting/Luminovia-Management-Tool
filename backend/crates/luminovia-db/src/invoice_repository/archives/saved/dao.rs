//! Queries for saved archives. All operations use the caller's connection.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query, SelectStatement};
use sqlx::PgConnection;
pub(super) type Summary = (String, String, String, String);

pub(super) async fn remove(db: &mut PgConnection, id: &str) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "archives_write_remove"))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn counts(db: &mut PgConnection) -> Result<Vec<(String, i64)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("archive_id"))
            .expr(Func::count(Expr::col("archive_id")).cast_as("bigint"))
            .from(("private", "archives_entries"))
            .group_by_col("archive_id"),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn list(db: &mut PgConnection) -> Result<Vec<Summary>, sqlx::Error> {
    let (sql, args) = statement(&list_query());
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

fn list_query() -> SelectStatement {
    Query::select()
        .expr_as(text("id"), "id")
        .column("source")
        .expr_as(text("source_exported_at"), "source_exported_at")
        .expr_as(text("imported_at"), "imported_at")
        .from(("private", "archives_owned"))
        .order_by(("archives_owned", "imported_at"), Order::Desc)
        .order_by(("archives_owned", "id"), Order::Asc)
        .limit(200)
        .to_owned()
}

pub(super) async fn get(db: &mut PgConnection, id: &str) -> Result<Option<Summary>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("source")
            .expr_as(text("source_exported_at"), "source_exported_at")
            .expr_as(text("imported_at"), "imported_at")
            .from(("private", "archives_owned"))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn visible(db: &mut PgConnection, id: &str) -> Result<Vec<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("message_id"))
            .from(("private", "archives_entries"))
            .and_where(Expr::col("archive_id").eq(uuid(id))),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

pub(super) async fn messages(
    db: &mut PgConnection,
    id: &str,
    before: i32,
) -> Result<Vec<(i32, String, String)>, sqlx::Error> {
    let (sql, args) = statement(&messages_query(id, before));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

fn messages_query(id: &str, before: i32) -> SelectStatement {
    Query::select()
        .expr(Expr::col("position").cast_as("int"))
        .expr(text("message_id"))
        .column("ciphertext")
        .from(("private", "archives_entries"))
        .and_where(Expr::col("archive_id").eq(uuid(id)))
        .and_where(Expr::col("position").lt(before))
        .order_by("position", Order::Desc)
        .limit(101)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_query_binds_scope_and_cursor_and_bounds_results() {
        use sea_query::PostgresQueryBuilder;

        let query = messages_query("test-id", 37);
        let (sql, _) = statement(&query);
        let sql = sql.0;
        assert!(sql.contains(r#"CAST("position" AS int)"#));
        assert!(sql.contains("CAST(CAST($1 AS text) AS uuid)"));
        assert!(sql.contains(r#""archive_id" = CAST(CAST($1 AS text) AS uuid)"#));
        assert!(sql.contains(r#""position" < $2"#));
        assert!(sql.contains(r#"ORDER BY "position" DESC"#));
        assert!(sql.contains("ciphertext"));
        assert!(!sql.contains("test-id"));

        let (built_sql, values) = query.build(PostgresQueryBuilder);
        assert_eq!(built_sql, sql);
        assert!(built_sql.ends_with("LIMIT $3"));
        assert_eq!(
            values.0,
            vec![
                sea_query::Value::String(Some("test-id".into())),
                sea_query::Value::Int(Some(37)),
                sea_query::Value::BigUnsigned(Some(101)),
            ]
        );
    }

    #[test]
    fn list_sorts_by_native_timestamp_then_id() {
        let (sql, _) = statement(&list_query());
        assert!(sql.0.contains(
            r#"ORDER BY "archives_owned"."imported_at" DESC, "archives_owned"."id" ASC"#
        ));
    }
}
