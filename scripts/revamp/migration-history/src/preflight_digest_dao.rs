//! Read-only witness for psql -1 -f -. Only hashes and section tags leave
//! PostgreSQL. Sorting binary hashes preserves duplicate rows across locales.
use crate::preflight_catalogue::{relations, sections};
use sea_query::{
    Asterisk, Expr, ExprTrait, Func, Order, PostgresQueryBuilder, Query, SelectStatement,
};
use std::fmt::Write;

fn hash(value: Expr) -> Expr {
    let utf8 = Func::cust("pg_catalog.convert_to")
        .arg(value.cast_as("text"))
        .arg("UTF8");
    Func::cust("pg_catalog.sha256").arg(utf8).into()
}

fn hex(value: Expr) -> Expr {
    Func::cust("pg_catalog.encode").arg(value).arg("hex").into()
}

fn sorted_rows(source: SelectStatement) -> String {
    let row = Func::cust("pg_catalog.row_to_json").arg(Expr::col(("fact", Asterisk)));
    let digest = hash(row.into());
    Query::select()
        .expr(hex(digest.clone()))
        .from_subquery(source, "fact")
        .order_by_expr(digest, Order::Asc)
        .to_string(PostgresQueryBuilder)
}

fn tables() -> String {
    // Only fixed builder markers are substituted. PostgreSQL formats both
    // identifiers separately, even for names containing quotes or newlines.
    let rows = sorted_rows(Query::select().column(Asterisk).from(("%I", "%I")).take())
        .replace(r#""%I"."%I""#, "%I.%I");
    let header = Query::select()
        .expr(Expr::val("%L"))
        .to_string(PostgresQueryBuilder)
        .replace("'%L'", "%L");
    let key = Func::cust("pg_catalog.json_build_array").args(["schema", "name"].map(Expr::col));
    let identity = hash(key.into());
    let marker = Func::cust("pg_catalog.concat")
        .arg("table:")
        .arg(hex(identity.clone()));
    let statement = Func::cust("pg_catalog.format")
        .arg(format!("{header};{rows}"))
        .arg(marker)
        .arg(Expr::col("schema"))
        .arg(Expr::col("name"));
    Query::select()
        .expr(statement)
        .from_subquery(relations(), "relation")
        .order_by_expr(identity, Order::Asc)
        .to_string(PostgresQueryBuilder)
}

pub(crate) fn render() -> String {
    let mut batch = String::new();
    for (name, projection) in sections() {
        writeln!(batch, "\\echo {name}\n{};", sorted_rows(projection)).unwrap();
    }
    writeln!(batch, "\\echo tables\n{}\n\\gexec\n\\echo end", tables()).unwrap();
    batch
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_quoted_table_components_and_digest_markers_are_dynamic() {
        let sql = tables();
        assert_eq!(sql.matches("%I").count(), 2);
        assert!(sql.contains("%I.%I"));
        assert_eq!(sql.matches("%L").count(), 1);
        assert_eq!(render().matches("\\gexec").count(), 1);
        assert!(render().ends_with("\\echo end\n"));
        assert!(!render().contains("string_agg"));
    }
}
