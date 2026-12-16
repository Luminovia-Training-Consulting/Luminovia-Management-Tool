//! Input-free PostgreSQL 17 role and membership snapshot for isolated upgrades.
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, SelectStatement,
};

// Preserve the original json_agg null for an empty membership catalogue.
// The generic summary helper would turn it into [].
fn snapshot(rows: SelectStatement) -> Expr {
    let aggregate = Query::select()
        .expr(Func::cust("pg_catalog.json_agg").arg(Expr::col("entry")))
        .from_subquery(rows, "entry")
        .take();
    Expr::SubQuery(None, Box::new(aggregate.into()))
}

pub(crate) fn render() -> String {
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
            "rolbypassrls",
            "rolvaliduntil",
        ])
        .from(("pg_catalog", "pg_roles"))
        .order_by("rolname", Order::Asc)
        .take();
    let mut memberships = Query::select();
    memberships.from_as(("pg_catalog", "pg_auth_members"), "m");
    for (alias, key) in [
        ("role", "roleid"),
        ("member", "member"),
        ("grantor", "grantor"),
    ] {
        memberships
            .join_as(
                JoinType::InnerJoin,
                ("pg_catalog", "pg_roles"),
                alias,
                Expr::col((alias, "oid")).equals(("m", key)),
            )
            .expr_as(Expr::col((alias, "rolname")), alias)
            .order_by((alias, "rolname"), Order::Asc);
    }
    memberships.columns([
        ("m", "admin_option"),
        ("m", "inherit_option"),
        ("m", "set_option"),
    ]);
    let document = Func::cust("pg_catalog.json_build_object")
        .arg("roles")
        .arg(snapshot(roles))
        .arg("memberships")
        .arg(snapshot(memberships));
    let mut sql = Query::select()
        .expr(Expr::from(document).cast_as("text"))
        .to_string(PostgresQueryBuilder);
    sql.push_str(";\n");
    sql
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_role_security_flags_but_no_password_fields() {
        let sql = render();
        assert_eq!(sql.matches(';').count(), 1);
        assert!(sql.ends_with(";\n"));
        assert!(!sql.contains("rolpassword"));
        assert!(sql.contains(r#""rolsuper", "rolinherit", "rolcreaterole", "rolcreatedb", "rolcanlogin", "rolreplication", "rolconnlimit", "rolbypassrls", "rolvaliduntil""#));
        assert!(sql.contains(r#"ORDER BY "rolname" ASC"#));
    }

    #[test]
    fn compares_named_memberships_and_all_pg17_grant_flags() {
        let sql = render();
        for part in [
            r#""role"."oid" = "m"."roleid""#,
            r#""member"."oid" = "m"."member""#,
            r#""grantor"."oid" = "m"."grantor""#,
            r#""m"."admin_option", "m"."inherit_option", "m"."set_option""#,
            r#"ORDER BY "role"."rolname" ASC, "member"."rolname" ASC, "grantor"."rolname" ASC"#,
        ] {
            assert!(sql.contains(part), "{part} missing in {sql}");
        }
        assert_eq!(sql.matches("pg_catalog.json_agg").count(), 2);
        assert!(!sql.contains("COALESCE"));
    }
}
