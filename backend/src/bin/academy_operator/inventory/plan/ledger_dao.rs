//! Historical psql evidence uses the native status projection. Keep full
//! migration contents in the offline cluster and export only their digest.
use super::super::super::status_dao::source_at_one;
use sea_query::{Expr, ExprTrait, Func, Order, PostgresQueryBuilder, Query};

pub(super) fn present() -> String {
    Query::select()
        .expr_as(
            Expr::from(
                Func::cust("pg_catalog.to_regclass").arg("supabase_migrations.schema_migrations"),
            )
            .is_not_null(),
            "academy_has_ledger",
        )
        .to_string(PostgresQueryBuilder)
}

pub(super) fn entries(operational: bool) -> String {
    let mut entry = Func::cust("pg_catalog.json_build_array").arg(Expr::col("version"));
    if operational {
        let bytes = Func::cust("pg_catalog.convert_to")
            .arg(source_at_one())
            .arg("UTF8");
        let digest = Func::cust("pg_catalog.sha256").arg(bytes);
        entry = entry.arg(Func::cust("pg_catalog.encode").arg(digest).arg("hex"));
    }
    Query::select()
        .expr(entry)
        .from_as(("supabase_migrations", "schema_migrations"), "ledger")
        .order_by("version", Order::Asc)
        .to_string(PostgresQueryBuilder)
}

#[test]
fn historical_status_does_not_require_migration_sources() {
    assert!(!entries(false).contains("statements"));
    let hashed = entries(true);
    assert!(hashed.contains("pg_catalog.sha256"));
    assert!(hashed.contains("pg_catalog.generate_subscripts"));
}
