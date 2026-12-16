//! Catalogue routine metadata and PostgreSQL's native definition text.
//! Keep identity arguments distinct for overloaded routines.
use super::{Result, SCHEMAS, aggregates_dao, entry};
use luminovia_backend::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;

fn routines() -> SelectStatement {
    let oid = Expr::col(("pg_proc", "oid"));
    let aggregate = text("prokind").eq("a");
    // pg_get_functiondef rejects aggregate OIDs. Guard the deparser in the
    // projection itself so the scan can cover every pg_proc kind in one pass.
    Query::select()
        .expr_as(oid.clone().cast_as("bigint"), "id")
        .columns([
            "nspname",
            "proname",
            "lanname",
            "prosecdef",
            "proleakproof",
            "proisstrict",
            "proretset",
            "proconfig",
        ])
        .expr_as(text("prokind"), "kind")
        .expr_as(text("provolatile"), "volatility")
        .expr_as(text("proparallel"), "parallel_mode")
        .expr_as(
            Func::cust("pg_catalog.pg_get_function_identity_arguments").arg(oid.clone()),
            "identity_args",
        )
        .expr_as(
            Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col("proowner")),
            "owner",
        )
        .expr_as(
            Expr::case(
                aggregate.clone(),
                Func::cust("pg_catalog.format_type")
                    .arg(Expr::col("prorettype"))
                    .arg(Expr::null()),
            )
            .finally(Func::cust("pg_catalog.pg_get_function_result").arg(oid.clone())),
            "result",
        )
        .expr_as(
            Expr::case(aggregate, Expr::null())
                .finally(Func::cust("pg_catalog.pg_get_functiondef").arg(oid)),
            "definition",
        )
        .from(("pg_catalog", "pg_proc"))
        .inner_join(
            ("pg_catalog", "pg_namespace"),
            Expr::col(("pg_namespace", "oid")).equals(("pg_proc", "pronamespace")),
        )
        .inner_join(
            ("pg_catalog", "pg_language"),
            Expr::col(("pg_language", "oid")).equals(("pg_proc", "prolang")),
        )
        .and_where(Expr::col("nspname").is_in(SCHEMAS))
        .take()
}

pub(super) async fn load(
    conn: &mut PgConnection,
    extensions: &BTreeMap<i64, String>,
) -> Result<Vec<Value>> {
    let mut aggregates = aggregates_dao::load(conn).await?;
    let (sql, args) = statement(&routines());
    let mut rows = sqlx::query_with(sql, args).fetch(conn);
    let mut output = Vec::new();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let oid: i64 = row.try_get("id")?;
        let kind: &str = row.try_get("kind")?;
        let aggregate = if kind == "a" {
            aggregates.remove(&oid)
        } else {
            None
        };
        output.push(entry(
            "routine",
            row.try_get("nspname")?,
            row.try_get("proname")?,
            row.try_get("identity_args")?,
            json!({
                "kind": kind,
                "owner": row.try_get::<&str, _>("owner")?,
                "extension": extensions.get(&oid),
                "language": row.try_get::<&str, _>("lanname")?,
                "result": row.try_get::<Option<&str>, _>("result")?,
                "security_definer": row.try_get::<bool, _>("prosecdef")?,
                "volatility": row.try_get::<&str, _>("volatility")?,
                "leakproof": row.try_get::<bool, _>("proleakproof")?,
                "strict": row.try_get::<bool, _>("proisstrict")?,
                "parallel": row.try_get::<&str, _>("parallel_mode")?,
                "returns_set": row.try_get::<bool, _>("proretset")?,
                "configuration": row.try_get::<Option<Vec<String>>, _>("proconfig")?,
                "definition": row.try_get::<Option<&str>, _>("definition")?,
                "aggregate": aggregate
            }),
        ));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binds_schema_names_and_guards_aggregate_oids() {
        let (sql, _) = statement(&routines());
        let sql = sql.0;
        assert!(sql.contains("pg_catalog.pg_get_function_identity_arguments"));
        assert!(sql.contains("pg_catalog.format_type"));
        assert!(sql.contains("ELSE pg_catalog.pg_get_functiondef("));
        for schema in SCHEMAS {
            assert!(!sql.contains(schema));
        }
    }
}
