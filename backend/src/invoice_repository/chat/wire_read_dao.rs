use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, Order, Query, SelectStatement};

fn keys() -> SelectStatement {
    Query::select()
        .columns(["version", "active", "encryption", "authentication", "retry"])
        .from(("private", "chat_backend_keys"))
        .order_by("version", Order::Desc)
        .limit(257)
        .to_owned()
}

fn overflow(offset: u64) -> SelectStatement {
    Query::select()
        .expr(Expr::Constant(1.into()))
        .from(("private", "chat_search_rows"))
        .limit(1)
        .offset(offset)
        .to_owned()
}

fn search(limit: u64) -> SelectStatement {
    Query::select()
        .expr_as(text("id"), "id")
        .expr_as(text("room_id"), "room_id")
        .column("body")
        .expr_as(text("course_run_id"), "course_run_id")
        .column("operational")
        .from(("private", "chat_search_rows"))
        .order_by("created_at", Order::Desc)
        .order_by("id", Order::Desc)
        .limit(limit)
        .to_owned()
}

pub(super) fn key_query() -> (sqlx::AssertSqlSafe<String>, sea_query_sqlx::SqlxValues) {
    statement(&keys())
}

pub(super) fn overflow_query(
    offset: u64,
) -> (sqlx::AssertSqlSafe<String>, sea_query_sqlx::SqlxValues) {
    statement(&overflow(offset))
}

pub(super) fn search_query(
    limit: u64,
) -> (sqlx::AssertSqlSafe<String>, sea_query_sqlx::SqlxValues) {
    statement(&search(limit))
}

pub(super) async fn load_keys(pool: &sqlx::PgPool) -> sqlx::Result<Vec<sqlx::postgres::PgRow>> {
    let (sql, args) = key_query();
    sqlx::query_with(sql, args).fetch_all(pool).await
}

pub(super) async fn oversized(db: &mut sqlx::PgConnection, offset: u64) -> sqlx::Result<bool> {
    let (sql, args) = overflow_query(offset);
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) fn messages(
    db: &mut sqlx::PgConnection,
    limit: u64,
) -> futures_core::stream::BoxStream<'_, sqlx::Result<sqlx::postgres::PgRow>> {
    let (sql, args) = search_query(limit);
    sqlx::query_with(sql, args).fetch(db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projections_keep_order_and_bounds() {
        let (key, _) = key_query();
        assert!(key.0.contains(r#""version", "active", "encryption", "authentication", "retry" FROM "private"."chat_backend_keys""#));
        assert!(key.0.contains(r#"ORDER BY "version" DESC LIMIT $1"#));
        let (overflow, _) = overflow_query(12);
        assert!(
            overflow
                .0
                .contains(r#"SELECT 1 FROM "private"."chat_search_rows" LIMIT $1 OFFSET $2"#)
        );
        let (search, _) = search_query(13);
        assert!(
            search
                .0
                .contains(r#"CAST("course_run_id" AS text) AS "course_run_id""#)
        );
        assert!(
            search
                .0
                .contains(r#"ORDER BY "created_at" DESC, "id" DESC LIMIT $1"#)
        );
    }
}
