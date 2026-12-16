//! Bound queries for authenticated draft import receipts.
use crate::invoice_repository::builder::{statement, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::PgConnection;

pub(super) async fn receipt(
    db: &mut PgConnection,
    request: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("request_fingerprint")
            .from(("private", "archives_draft_receipts"))
            .and_where(Expr::col("request_id").eq(uuid(request))),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn client_exists(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(&client_query(ids));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

fn client_query(ids: &[String]) -> sea_query::SelectStatement {
    Query::select()
        .column("client_id")
        .from(("private", "archives_client_ids"))
        .and_where(uuid_set("client_id", ids))
        .limit(1)
        .to_owned()
}

pub(super) async fn record(
    db: &mut PgConnection,
    request: &str,
    first: &str,
    fingerprint: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "archives_write_draft"))
            .columns([
                "actor_id",
                "request_id",
                "first_message_id",
                "request_fingerprint",
            ])
            .values([
                Expr::from(Func::cust("auth.uid")),
                uuid(request),
                uuid(first),
                Expr::val(fingerprint.to_owned()),
            ])
            .expect("fixed four-column receipt"),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn client_lookup_keeps_one_uuid_array_and_limit() {
        let ids = vec!["a".to_owned(), "a".to_owned(), "b".to_owned()];
        let query = client_query(&ids);
        let (sql, values) = query.build(PostgresQueryBuilder);
        assert!(sql.contains(r#""client_id" = ANY(CAST(CAST($1 AS text[]) AS uuid[]))"#));
        assert!(sql.ends_with("LIMIT $2"));
        assert_eq!(values.0.len(), 2);
        assert_eq!(values.0[1], sea_query::Value::BigUnsigned(Some(1)));
    }
}
