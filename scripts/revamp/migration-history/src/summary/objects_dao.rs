//! Catalogue projections for the recovery inventory. Preserve the PostgreSQL
//! field types and sort keys used by the existing JSON comparison.
use super::{array, scalar};
use sea_query::{Expr, ExprTrait, Func, Order, Query};

pub(super) fn functions() -> Expr {
    array(
        Query::select()
            .expr_as(Expr::col("nspname"), "schema")
            .expr_as(Expr::col("proname"), "name")
            .expr_as(
                Func::cust("pg_catalog.pg_get_function_identity_arguments")
                    .arg(Expr::col(("pg_proc", "oid"))),
                "arguments",
            )
            .expr_as(
                Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col("proowner")),
                "owner",
            )
            .expr_as(Expr::col("proacl").cast_as("text"), "acl")
            .expr_as(Expr::col("prosecdef"), "security_definer")
            .expr_as(Expr::col("proconfig"), "configuration")
            .from(("pg_catalog", "pg_proc"))
            .inner_join(
                ("pg_catalog", "pg_namespace"),
                Expr::col(("pg_namespace", "oid")).equals(("pg_proc", "pronamespace")),
            )
            .and_where(Expr::col("nspname").not_like("pg_%"))
            .and_where(Expr::col("nspname").ne("information_schema"))
            .order_by("schema", Order::Asc)
            .order_by("name", Order::Asc)
            .order_by("arguments", Order::Asc)
            .take(),
    )
}

pub(super) fn policies() -> Expr {
    // Match row_to_json(pg_policies), including the role array and both
    // nullable expressions. Only the routine inventory excludes information_schema.
    array(
        Query::select()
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
            .and_where(Expr::col("schemaname").not_like("pg_%"))
            .order_by("schemaname", Order::Asc)
            .order_by("tablename", Order::Asc)
            .order_by("policyname", Order::Asc)
            .take(),
    )
}

pub(super) fn extensions() -> Expr {
    let sorted = Query::select()
        .columns(["extname", "extversion"])
        .from(("pg_catalog", "pg_extension"))
        .order_by("extname", Order::Asc)
        .take();
    let versions = Func::cust("pg_catalog.json_object_agg")
        .arg(Expr::col("extname"))
        .arg(Expr::col("extversion"));
    scalar(
        Query::select()
            .expr(Func::coalesce([
                Expr::from(versions),
                Expr::val("{}").cast_as("json"),
            ]))
            .from_subquery(sorted, "extensions")
            .take(),
    )
}
