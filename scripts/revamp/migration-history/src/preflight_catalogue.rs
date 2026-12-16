//! Input-free projections for the preflight fingerprint. The caller must hash
//! projected rows in PostgreSQL before emitting results, especially auth rows.
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn schemas() -> Expr {
    let name = Expr::col(("n", "nspname"));
    name.clone()
        .is_not_in(["pg_catalog", "information_schema"])
        .and(name.clone().not_like("pg_toast%"))
        .and(name.not_like("pg_temp%"))
}

fn namespaced(
    table: &'static str,
    alias: &'static str,
    namespace_key: &'static str,
) -> SelectStatement {
    Query::select()
        .from_as(("pg_catalog", table), alias)
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "n",
            Expr::col(("n", "oid")).equals((alias, namespace_key)),
        )
        .take()
}

pub(crate) fn relations() -> SelectStatement {
    namespaced("pg_class", "c", "relnamespace")
        .expr_as(Expr::col(("n", "nspname")), "schema")
        .expr_as(Expr::col(("c", "relname")), "name")
        .and_where(Expr::col(("c", "relkind")).is_in(["r", "p"]))
        .and_where(schemas())
        .take()
}

pub(crate) fn sections() -> Vec<(&'static str, SelectStatement)> {
    let roles = Query::select()
        .columns([
            "rolname",
            "rolsuper",
            "rolinherit",
            "rolcreaterole",
            "rolcreatedb",
            "rolcanlogin",
            "rolreplication",
            "rolconnlimit",
            "rolpassword",
            "rolvaliduntil",
            "rolbypassrls",
        ])
        .from(("pg_catalog", "pg_authid"))
        .and_where(Expr::col("rolname").not_like("pg_%"))
        .take();
    let role_settings = Query::select()
        .columns(["setdatabase", "setrole", "setconfig"])
        .from(("pg_catalog", "pg_db_role_setting"))
        .take();
    let memberships = Query::select()
        .columns([
            "oid",
            "roleid",
            "member",
            "grantor",
            "admin_option",
            "inherit_option",
            "set_option",
        ])
        .from(("pg_catalog", "pg_auth_members"))
        .take();
    let policies = Query::select()
        .columns([
            "schemaname",
            "tablename",
            "policyname",
            "permissive",
            "roles",
            "cmd",
            "qual",
            "with_check",
        ])
        .from(("pg_catalog", "pg_policies"))
        .take();
    let functions = namespaced("pg_proc", "p", "pronamespace")
        .expr_as(Expr::col(("n", "nspname")), "schema")
        .expr_as(Expr::col(("p", "proname")), "name")
        .expr_as(
            Func::cust("pg_catalog.pg_get_function_identity_arguments")
                .arg(Expr::col(("p", "oid"))),
            "args",
        )
        .expr_as(
            Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("p", "oid"))),
            "definition",
        )
        .and_where(Expr::col(("p", "prokind")).is_in(["f", "p"]))
        .and_where(schemas())
        .take();
    vec![
        ("roles", roles),
        ("roleSettings", role_settings),
        ("memberships", memberships),
        ("policies", policies),
        ("functions", functions),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn preflight_preserves_pg17_catalogue_fields_and_filters() {
        let sections: Vec<_> = sections()
            .into_iter()
            .map(|(key, query)| (key, query.to_string(PostgresQueryBuilder)))
            .collect();
        assert_eq!(
            sections.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
            [
                "roles",
                "roleSettings",
                "memberships",
                "policies",
                "functions"
            ]
        );
        let role = &sections[0].1;
        assert!(role.contains(r#""rolpassword", "rolvaliduntil", "rolbypassrls""#));
        assert!(role.contains(r#""rolname" NOT LIKE 'pg_%'"#));
        assert_eq!(
            sections[1].1,
            r#"SELECT "setdatabase", "setrole", "setconfig" FROM "pg_catalog"."pg_db_role_setting""#
        );
        assert_eq!(
            sections[2].1,
            r#"SELECT "oid", "roleid", "member", "grantor", "admin_option", "inherit_option", "set_option" FROM "pg_catalog"."pg_auth_members""#
        );
        assert_eq!(
            sections[3].1,
            r#"SELECT "schemaname", "tablename", "policyname", "permissive", "roles", "cmd", "qual", "with_check" FROM "pg_catalog"."pg_policies""#
        );
        let functions = &sections[4].1;
        assert!(functions.contains(r#""p"."prokind" IN ('f', 'p')"#));
        assert!(
            functions
                .contains(r#"pg_catalog.pg_get_function_identity_arguments("p"."oid") AS "args""#)
        );
        assert!(functions.contains(r#"pg_catalog.pg_get_functiondef("p"."oid") AS "definition""#));
        let relations = relations().to_string(PostgresQueryBuilder);
        assert!(relations.contains(r#""n"."nspname" AS "schema", "c"."relname" AS "name""#));
        assert!(relations.contains(r#""c"."relkind" IN ('r', 'p')"#));
        for query in [functions, &relations] {
            for exclusion in [
                "'pg_catalog'",
                "'information_schema'",
                "'pg_toast%'",
                "'pg_temp%'",
            ] {
                assert!(query.contains(exclusion), "{exclusion}");
            }
        }
        assert!(
            sections
                .iter()
                .all(|(_, sql)| !sql.contains("ORDER BY") && !sql.contains("json_agg"))
        );
    }
}
