use super::super::Result;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, OnConflict, Query};
use sqlx::PgConnection;

fn receipt_insert(key: &str) -> sea_query::InsertStatement {
    Query::insert()
        .into_table(("private", "assist_ack_receipts"))
        .columns(["user_id", "revision_id"])
        .values_panic([crate::invoice_repository::builder::auth_uid(), uuid(key)])
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .to_owned()
}

fn receipt_timestamp(key: &str) -> sea_query::SelectStatement {
    Query::select()
        .expr(text("acknowledged_at"))
        .from(("private", "assist_ack_receipts"))
        .and_where(Expr::col("revision_id").eq(uuid(key)))
        .to_owned()
}

fn unread_messages(key: &str, at: &str) -> sea_query::UpdateStatement {
    Query::update()
        .table(("private", "assist_ack_messages"))
        .value(
            "read_at",
            Expr::val(at).cast_as("text").cast_as("timestamptz"),
        )
        .and_where(Expr::col("resource_id").eq(uuid(key)))
        .and_where(Expr::col("read_at").is_null())
        .to_owned()
}

pub(super) async fn insert(db: &mut PgConnection, key: &str) -> Result<()> {
    let (sql, args) = statement(&receipt_insert(key));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn timestamp(db: &mut PgConnection, key: &str) -> Result<String> {
    let (sql, args) = statement(&receipt_timestamp(key));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn mark_read(db: &mut PgConnection, key: &str, at: &str) -> Result<()> {
    let (sql, args) = statement(&unread_messages(key, at));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acknowledgment_queries_bind_inputs_and_preserve_scope() {
        let key = "test-key";
        let at = "test-time";
        let (insert, _) = statement(&receipt_insert(key));
        let (read, _) = statement(&receipt_timestamp(key));
        let (update, _) = statement(&unread_messages(key, at));
        for sql in [&insert.0, &read.0, &update.0] {
            assert!(!sql.contains(key));
            assert!(sql.contains('$'));
        }
        assert!(insert.0.contains("auth.uid()"));
        let tokens: Vec<_> = insert.0.split_whitespace().collect();
        assert!(tokens.ends_with(&["ON", "CONFLICT", "DO", "NOTHING"]));
        assert!(!update.0.contains(at));
        assert!(update.0.contains(r#""read_at" IS NULL"#));
    }
}
