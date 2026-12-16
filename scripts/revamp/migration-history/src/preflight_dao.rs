//! Input-free PostgreSQL 17 probes for the isolated preflight.
use crate::capture_dao::stream as rows;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};
use serde_json::{Value, json};

fn statement(query: SelectStatement) -> String {
    let mut sql = query.to_string(PostgresQueryBuilder);
    sql.push_str(";\n");
    sql
}

fn databases() -> String {
    rows(
        Query::select()
            .expr_as(Expr::col("datname"), "name")
            .from(("pg_catalog", "pg_database"))
            .and_where(Expr::col("datallowconn"))
            .take(),
        Some("name"),
    )
}

fn version() -> String {
    statement(
        Query::select()
            .expr(Func::cust("pg_catalog.current_setting").arg("server_version_num"))
            .take(),
    )
}

fn collations(catalogue: &'static str, stored: &'static str, actual: &'static str) -> String {
    rows(
        Query::select()
            .expr_as(Expr::col(stored), "stored")
            .expr_as(Func::cust(actual).arg(Expr::col("oid")), "actual")
            .from(("pg_catalog", catalogue))
            .and_where(Expr::col(stored).is_not_null())
            .take(),
        None,
    )
}

pub(crate) fn plan() -> Value {
    json!({
        "databases": databases(),
        "version": version(),
        "fingerprint": crate::preflight_digest_dao::render(),
        "collations": collations("pg_collation", "collversion", "pg_catalog.pg_collation_actual_version"),
        "databaseCollations": collations("pg_database", "datcollversion", "pg_catalog.pg_database_collation_actual_version"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preflight_plan_streams_versioned_catalog_metadata() {
        let plan = plan();
        assert_eq!(plan.as_object().unwrap().len(), 5);
        assert_eq!(
            plan["version"],
            "SELECT pg_catalog.current_setting('server_version_num');\n"
        );
        let databases = plan["databases"].as_str().unwrap();
        assert!(databases.contains(
            r#""datname" AS "name" FROM "pg_catalog"."pg_database" WHERE "datallowconn""#
        ));
        assert!(databases.ends_with("ORDER BY \"fact\".\"name\" ASC;\n"));
        for (key, field, function) in [
            ("collations", "collversion", "pg_collation_actual_version"),
            (
                "databaseCollations",
                "datcollversion",
                "pg_database_collation_actual_version",
            ),
        ] {
            let sql = plan[key].as_str().unwrap();
            assert!(sql.starts_with(r#"SELECT pg_catalog.row_to_json("fact") FROM "#));
            assert!(sql.contains(&format!(
                r#""{field}" AS "stored", pg_catalog.{function}("oid") AS "actual""#
            )));
            assert!(sql.contains(&format!(r#"WHERE "{field}" IS NOT NULL"#)));
            assert!(!sql.contains("count(") && !sql.contains("json_agg"));
        }
    }
}
