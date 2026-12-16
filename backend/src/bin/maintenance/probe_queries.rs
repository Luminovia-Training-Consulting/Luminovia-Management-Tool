//! Input-free PostgreSQL probes shared by native maintenance and release tooling.
use sea_query::{Expr, Func, Order, PostgresQueryBuilder, Query};

pub(crate) const DATABASE_LIMIT: usize = 4096;

pub(crate) fn probes() -> String {
    let size = Query::select()
        .expr(
            Func::cust("pg_catalog.pg_database_size")
                .arg(Func::cust("pg_catalog.current_database")),
        )
        .to_string(PostgresQueryBuilder);
    // One JSON value per line preserves NULL and embedded delimiters.
    let record = Func::cust("pg_catalog.json_build_array")
        .args(["datname", "datallowconn", "datistemplate", "datcollversion"].map(Expr::col))
        .arg(Func::cust("pg_catalog.pg_database_collation_actual_version").arg(Expr::col("oid")));
    let inventory = Query::select()
        .expr(record)
        .from(("pg_catalog", "pg_database"))
        .order_by("oid", Order::Asc)
        .limit(DATABASE_LIMIT as u64 + 1)
        .to_string(PostgresQueryBuilder);
    format!("{size};\n{inventory};\n")
}

pub(crate) fn history(limit: u64) -> String {
    let rows = Query::select()
        .columns(["version", "statements"])
        .from(("supabase_migrations", "schema_migrations"))
        .order_by("version", Order::Asc)
        .limit(limit)
        .take();

    Query::select()
        .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("history_row")))
        .from_subquery(rows, "history_row")
        .order_by(("history_row", "version"), Order::Asc)
        .to_string(PostgresQueryBuilder)
}
