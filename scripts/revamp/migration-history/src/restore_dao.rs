//! Row-oriented restore metadata queries. The caller collects relation counts separately.
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, SelectStatement,
};

fn metadata() -> SelectStatement {
    let bootstrap_role = Query::select()
        .column("rolname")
        .from(("pg_catalog", "pg_roles"))
        .and_where(Expr::col("oid").eq(10))
        .take();
    let mut query = Query::select();
    query
        .expr_as(
            Func::cust("pg_catalog.current_setting").arg("server_version"),
            "server_version",
        )
        .expr_as(
            Expr::SubQuery(None, Box::new(bootstrap_role.into())),
            "bootstrap_role",
        )
        .expr_as(Expr::col(("d", "datlocprovider")), "provider")
        .expr_as(Expr::col(("d", "datlocale")), "locale")
        .expr_as(Expr::col(("d", "datcollversion")), "storedVersion")
        .expr_as(
            Func::cust("pg_catalog.pg_database_collation_actual_version")
                .arg(Expr::col(("d", "oid"))),
            "actualVersion",
        );
    for (column, role, table, privilege) in [
        (
            "authenticated_update_limits",
            "authenticated",
            "private.document_storage_limits",
            "UPDATE",
        ),
        (
            "anon_read_limits",
            "anon",
            "private.document_storage_limits",
            "SELECT",
        ),
        (
            "authenticated_update_documents",
            "authenticated",
            "public.documents",
            "UPDATE",
        ),
    ] {
        query.expr_as(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(role)
                .arg(table)
                .arg(privilege),
            column,
        );
    }
    query
        .from_as(("pg_catalog", "pg_database"), "d")
        .and_where(Expr::col(("d", "datname")).eq(Func::cust("pg_catalog.current_database")))
        .take()
}

fn relations() -> SelectStatement {
    let extension_dep = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_depend"), "d")
        .and_where(
            Expr::col(("d", "classid")).eq(Expr::val("pg_catalog.pg_class").cast_as("regclass")),
        )
        .and_where(Expr::col(("d", "objid")).equals(("c", "oid")))
        .and_where(Expr::col(("d", "deptype")).eq("e"))
        .take();
    Query::select()
        .columns([("c", "relname"), ("c", "relrowsecurity")])
        .from_as(("pg_catalog", "pg_class"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "n",
            Expr::col(("n", "oid")).equals(("c", "relnamespace")),
        )
        .and_where(Expr::col(("n", "nspname")).eq("public"))
        .and_where(Expr::col(("c", "relkind")).is_in(["r", "p"]))
        .and_where(Expr::not_exists(extension_dep))
        .take()
}

fn quotas() -> SelectStatement {
    Query::select()
        .columns(["total_quota_bytes", "owner_quota_bytes"])
        .from(("private", "document_storage_limits"))
        .and_where(Expr::col("singleton"))
        .take()
}

fn migrations() -> SelectStatement {
    Query::select()
        .column("version")
        .from(("supabase_migrations", "schema_migrations"))
        .take()
}

pub(crate) fn render() -> String {
    let mut output = String::new();
    for (rows, order) in [
        (metadata(), None),
        (relations(), Some("relname")),
        (quotas(), None),
        (migrations(), Some("version")),
    ] {
        let mut query = Query::select();
        query
            .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("fact")))
            .from_subquery(rows, "fact");
        if let Some(column) = order {
            query.order_by(("fact", column), Order::Asc);
        }
        output.push_str(&query.to_string(PostgresQueryBuilder));
        output.push_str(";\n");
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_projections_stream_metadata_then_relations_quotas_and_versions() {
        let sql = render();
        let rows: Vec<_> = sql.lines().collect();
        assert_eq!(rows.len(), 4);
        for row in &rows {
            assert!(row.contains(r#"pg_catalog.row_to_json("fact")"#));
            assert!(row.ends_with(';'));
        }
        for field in [
            "server_version",
            "bootstrap_role",
            "provider",
            "locale",
            "storedVersion",
            "actualVersion",
            "authenticated_update_limits",
            "anon_read_limits",
            "authenticated_update_documents",
        ] {
            assert!(rows[0].contains(&format!(r#" AS "{field}""#)), "{field}");
        }
        assert!(rows[0].contains(r#""d"."datlocale" AS "locale""#));
        assert_eq!(
            rows[0].matches("pg_catalog.has_table_privilege(").count(),
            3
        );
        assert!(rows[1].contains("NOT EXISTS"));
        assert!(rows[1].contains(r#""pg_catalog"."pg_depend""#));
        assert!(rows[1].ends_with(r#"ORDER BY "fact"."relname" ASC;"#));
        assert!(rows[2].contains(
            r#""total_quota_bytes", "owner_quota_bytes" FROM "private"."document_storage_limits""#
        ));
        assert!(rows[3].ends_with(r#"ORDER BY "fact"."version" ASC;"#));
        assert!(!sql.contains("json_agg") && !sql.contains("count("));
    }
}
