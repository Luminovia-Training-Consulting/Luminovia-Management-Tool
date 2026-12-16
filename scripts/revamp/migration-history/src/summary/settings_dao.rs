//! Settings for the connected database, including database-wide and role overrides.
use super::{array, scalar};
use sea_query::{Expr, ExprTrait, Func, NullOrdering, Order, Query};

fn role_settings() -> Expr {
    // OID zero means all roles. Keep this entry first and preserve setconfig order.
    let role = Expr::case(
        Expr::col("setrole").ne(0),
        Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col("setrole")),
    );
    array(
        Query::select()
            .expr_as(role, "role")
            .expr_as(Expr::col("setconfig"), "values")
            .from(("pg_catalog", "pg_db_role_setting"))
            .and_where(Expr::col("setdatabase").equals(("pg_database", "oid")))
            .order_by_with_nulls("role", Order::Asc, NullOrdering::First)
            .take(),
    )
}

pub(super) fn settings() -> Expr {
    let details = Func::cust("pg_catalog.json_build_object")
        .arg("owner")
        .arg(Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col("datdba")))
        .arg("acl")
        .arg(Expr::col("datacl").cast_as("text"))
        .arg("connection_limit")
        .arg(Expr::col("datconnlimit"))
        .arg("template")
        .arg(Expr::col("datistemplate"))
        .arg("collation")
        .arg(Expr::col("datcollversion"))
        .arg("comment")
        .arg(
            Func::cust("pg_catalog.shobj_description")
                .arg(Expr::col("oid"))
                .arg("pg_database"),
        )
        .arg("settings")
        .arg(role_settings());
    scalar(
        Query::select()
            .expr(details)
            .from(("pg_catalog", "pg_database"))
            .and_where(Expr::col("datname").eq(Func::cust("pg_catalog.current_database")))
            .take(),
    )
}

#[cfg(test)]
mod tests {
    use sea_query::{PostgresQueryBuilder, Query};

    #[test]
    fn restricts_settings_to_this_database_with_global_overrides_first() {
        let sql = Query::select()
            .expr(super::settings())
            .to_string(PostgresQueryBuilder);
        for expected in [
            "pg_catalog.shobj_description(",
            r#""datname" = pg_catalog.current_database()"#,
            r#""setdatabase" = "pg_database"."oid""#,
            r#""setrole" <> 0"#,
            r#""setconfig" AS "values""#,
            r#""role" ASC NULLS FIRST"#,
        ] {
            assert!(sql.contains(expected), "{expected} missing from {sql}");
        }
    }
}
