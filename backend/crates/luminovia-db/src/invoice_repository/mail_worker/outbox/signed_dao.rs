//! The installer and the relay must fingerprint and execute the same bound query.
use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Query, UpdateStatement};

fn disable_query(id: &str, generation: i64, next: i64) -> UpdateStatement {
    Query::update()
        .table(("private", "relay_subscriptions"))
        .value("active", false)
        .value("updated_at", Func::cust("now"))
        .value("consent_generation", next)
        .and_where(Expr::col("id").eq(uuid(id)))
        .and_where(Expr::col("active"))
        .and_where(Expr::col("consent_generation").eq(generation))
        .returning_col("consent_generation")
        .take()
}
pub fn disable_signature() -> &'static str {
    static SQL: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| statement(&disable_query("", 0, 0)).0.0);
    SQL.as_str()
}
pub(super) async fn disable(
    db: &mut PgConnection,
    id: String,
    generation: i64,
    next: i64,
) -> Result<i64> {
    let (sql, args) = statement(&disable_query(&id, generation, next));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

#[test]
fn disabling_requires_matching_consent_generation() {
    use sea_query::Value;
    let (sql, args) = statement(&disable_query("secret", 777, 778));
    assert_eq!(disable_signature(), sql.0);
    assert!(!sql.0.contains("secret"));
    assert_eq!(
        args.0.0,
        vec![
            Value::from(false),
            Value::from(778_i64),
            Value::from("secret"),
            Value::from(777_i64)
        ]
    );
    assert!(sql.0.contains(r#""id" = CAST(CAST($3 AS text) AS uuid)"#));
    assert!(
        sql.0
            .contains(r#"AND "active" AND "consent_generation" = $4"#)
    );
    assert!(sql.0.ends_with(r#"RETURNING "consent_generation""#));
}
