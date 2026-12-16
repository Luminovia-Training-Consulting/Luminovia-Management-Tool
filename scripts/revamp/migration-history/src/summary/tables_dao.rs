//! Table metadata and exact snapshot counts. No operator data or row
//! contents are interpolated into the generated inventory statement.
use super::{array, scalar};
use sea_query::{Asterisk, Expr, ExprTrait, Func, Order, PostgresQueryBuilder, Query};

fn count_template() -> String {
    // A relation cannot be a bind value. Only unquote these fixed markers,
    // leaving identifier quoting to PostgreSQL format(%I) for both names.
    let template = Query::select()
        .expr_as(Expr::col(Asterisk).count(), "c")
        .from(("%I", "%I"))
        .to_string(PostgresQueryBuilder);
    template.replace(r#""%I"."%I""#, "%I.%I")
}

fn row_count() -> Expr {
    let count = Func::cust("pg_catalog.format")
        .arg(count_template())
        .arg(Expr::col("nspname"))
        .arg(Expr::col("relname"));
    let xml = Func::cust("pg_catalog.query_to_xml")
        .arg(count)
        .arg(false)
        .arg(true)
        .arg("");
    // The ungrouped count produces exactly one row, even on an empty table.
    // Keep unnest in a scalar subquery so it cannot multiply catalogue rows.
    let nodes = Func::cust("pg_catalog.xpath").arg("/row/c/text()").arg(xml);
    let node = Expr::from(Func::cust("pg_catalog.unnest").arg(nodes));
    scalar(
        Query::select()
            .expr(node.cast_as("text").cast_as("bigint"))
            .take(),
    )
}

pub(super) fn tables() -> Expr {
    array(
        Query::select()
            .expr_as(Expr::col("nspname"), "schema")
            .expr_as(Expr::col("relname"), "name")
            .expr_as(Expr::col("relrowsecurity"), "rls")
            .expr_as(Expr::col("relforcerowsecurity"), "force_rls")
            .expr_as(
                Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col("relowner")),
                "owner",
            )
            .expr_as(Expr::col("relacl").cast_as("text"), "acl")
            .expr_as(row_count(), "rows")
            .from(("pg_catalog", "pg_class"))
            .inner_join(
                ("pg_catalog", "pg_namespace"),
                Expr::col(("pg_namespace", "oid")).equals(("pg_class", "relnamespace")),
            )
            .and_where(Expr::col("relkind").cast_as("text").is_in(["r", "p"]))
            .and_where(Expr::col("nspname").not_like("pg_%"))
            .and_where(Expr::col("nspname").ne("information_schema"))
            .order_by("schema", Order::Asc)
            .order_by("name", Order::Asc)
            .take(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_only_formats_two_identifiers() {
        let template = count_template();
        assert!(template.ends_with(" %I.%I"));
        assert_eq!(template.matches('%').count(), 2);
        assert!(template.contains(r#"COUNT(*) AS "c""#));
        assert!(!template.contains(';'));
    }
}
