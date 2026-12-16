//! Generate the bounded, input-free maintenance query consumed by psql.
//! The existing backup controller compares two reports around each dump.
//! Nothing from the archive or calling environment enters this query.
mod objects_dao;
mod settings_dao;
mod tables_dao;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};
fn scalar(query: SelectStatement) -> Expr {
    Expr::SubQuery(None, Box::new(query.into()))
}
pub(crate) fn array(query: SelectStatement) -> Expr {
    let rows = Func::cust("pg_catalog.json_agg")
        .arg(Func::cust("pg_catalog.row_to_json").arg(Expr::col("item")));
    scalar(
        Query::select()
            .expr(Func::coalesce([
                Expr::from(rows),
                Expr::val("[]").cast_as("json"),
            ]))
            .from_subquery(query, "item")
            .take(),
    )
}
pub(crate) fn render() -> String {
    let bootstrap = scalar(
        Query::select()
            .column("rolname")
            .from(("pg_catalog", "pg_roles"))
            .and_where(Expr::col("oid").eq(10))
            .take(),
    );
    let summary = Func::cust("pg_catalog.json_build_object")
        .arg("database")
        .arg(Func::cust("pg_catalog.current_database"))
        .arg("server_version")
        .arg(Func::cust("pg_catalog.current_setting").arg("server_version"))
        .arg("database_settings")
        .arg(settings_dao::settings())
        .arg("bootstrap_role")
        .arg(bootstrap)
        .arg("extensions")
        .arg(objects_dao::extensions())
        .arg("tables")
        .arg(tables_dao::tables())
        .arg("policies")
        .arg(objects_dao::policies())
        .arg("functions")
        .arg(objects_dao::functions());
    let mut sql = Query::select()
        .expr(Expr::from(summary).cast_as("text"))
        .to_string(PostgresQueryBuilder);
    sql.push_str(";\n");
    sql
}
