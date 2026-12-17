use super::super::Result;
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn material_hashes(
    db: &mut PgConnection,
    keys: &[String],
) -> Result<Vec<Option<String>>> {
    let (sql, args) = statement(
        Query::select()
            .column("sha256")
            .from(("private", "request_materials"))
            .and_where(uuid_set("id", keys))
            .and_where(Expr::col("scope").eq(Expr::Constant("personal".into()))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

fn history_query(before: Option<i64>) -> sea_query::SelectStatement {
    let mut query = Query::select();
    query
        .column("id")
        .column("event")
        .expr_as(text("snapshot"), "snapshot")
        .expr_as(text("created_at"), "created_at")
        .from(("private", "request_history"));
    if let Some(cursor) = before {
        query.and_where(Expr::col("id").lt(cursor));
    }
    query.order_by("id", Order::Desc).limit(25);
    query
}

pub(super) async fn history(db: &mut PgConnection, before: Option<i64>) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(&history_query(before));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn previous(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns([("j", "terms"), ("j", "requires_contract")])
            .expr_as(
                Expr::col(("j", "claim_deadline")).cast_as("text"),
                "claim_deadline",
            )
            .expr_as(
                Expr::col(("c", "pricing_mode")).cast_as("text"),
                "pricing_mode",
            )
            .from_as(("private", "request_write_posted"), "j")
            .join_as(
                JoinType::LeftJoin,
                ("private", "request_write_commissions"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            ),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::{PostgresQueryBuilder, Value};

    #[test]
    fn history_cursor_is_bound_and_ordered() {
        let (sql, args) = history_query(Some(73491)).build(PostgresQueryBuilder);
        assert!(sql.as_str().contains("$1"));
        assert!(!sql.as_str().contains("73491"));
        assert!(sql.as_str().contains(r#""id" < $1"#));
        assert!(sql.as_str().contains(r#"ORDER BY "id" DESC"#));
        assert!(sql.as_str().contains("LIMIT $2"));
        assert_eq!(
            args.0,
            vec![Value::BigInt(Some(73491)), Value::BigUnsigned(Some(25))]
        );
        let (first_page, _) = statement(&history_query(None));
        assert!(!first_page.0.contains("WHERE"));
    }
}

fn cancellation_statement(key: &str) -> sea_query::WithQuery {
    use crate::invoice_repository::{
        activity_dao::{business, business_write},
        builder::uuid,
    };
    let write = Query::update()
        .table(("private", "request_write_requests"))
        .value("status", Expr::Constant("cancelled".into()))
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("status").eq(Expr::Constant("submitted".into())))
        .and_where(Expr::col("job_id").is_null())
        .returning(Query::returning().column("id"))
        .take();
    business_write(
        write,
        business("client_course_requests", "updated", Expr::col(("c", "id"))),
        None,
    )
}

pub(super) async fn cancel(db: &mut PgConnection, key: &str) -> Result<u64> {
    let (sql, args) = statement(&cancellation_statement(key));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub fn cancellation_signature() -> &'static str {
    static SQL: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        crate::invoice_repository::activity_dao::wire(cancellation_statement(""))
    });
    SQL.as_str()
}

type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn cancellation_hooks() -> &'static [Hook] {
    use std::sync::LazyLock;
    static QUERIES: LazyLock<[&str; 1]> = LazyLock::new(|| [cancellation_signature()]);
    static HOOKS: LazyLock<[Hook; 1]> =
        LazyLock::new(|| [("private.client_course_requests", "id", "all", &*QUERIES)]);
    &*HOOKS
}
