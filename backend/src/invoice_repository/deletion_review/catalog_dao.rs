//! Expand constraint key arrays in lockstep. Each output row retains its
//! original ordinal, including foreign keys whose parent order differs.
use super::{LIMIT, PgConnection, Result, checked};
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};
use sqlx::postgres::PgRow;

fn fixed(s: &'static str) -> Expr {
    Expr::Constant(s.into())
}
fn namespaces(column: &'static str) -> Expr {
    Expr::col(column).is_in(["public", "private"].map(|ns| fixed(ns).cast_as("regnamespace")))
}
fn expanded(foreign: bool) -> SelectStatement {
    let mut keys = Query::select();
    keys.column("conrelid")
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::col("conkey")),
            "local_num",
        )
        .expr_as(
            Func::cust("pg_catalog.generate_subscripts")
                .arg(Expr::col("conkey"))
                .arg(Expr::Constant(1.into())),
            "position",
        )
        .from(("pg_catalog", "pg_constraint"));
    if foreign {
        let parents = Query::select()
            .column("oid")
            .from(("pg_catalog", "pg_class"))
            .and_where(namespaces("relnamespace"))
            .take();
        keys.columns(["confrelid", "conname", "confdeltype"])
            .expr_as(
                Func::cust("pg_catalog.unnest").arg(Expr::col("confkey")),
                "remote_num",
            )
            .and_where(Expr::col("contype").eq(fixed("f")))
            .and_where(Expr::col("confrelid").in_subquery(parents))
            .and_where(
                Expr::col("conrelid")
                    .eq(fixed("public.audit_events").cast_as("regclass"))
                    .and(Expr::col("conname").eq(fixed("audit_events_actor_id_fkey")))
                    .not(),
            );
    } else {
        keys.and_where(Expr::col("contype").eq(fixed("p")))
            .and_where(namespaces("connamespace"));
    }
    let mut q = Query::select();
    let rel = |key: &'static str| Expr::col(("k", key)).cast_as("regclass").cast_as("text");
    let join = |alias: &'static str, table: &'static str, num: &'static str| {
        Expr::col((alias, "attrelid"))
            .equals(("k", table))
            .and(Expr::col((alias, "attnum")).equals(("k", num)))
    };
    q.from_subquery(keys, "k").join_as(
        JoinType::InnerJoin,
        ("pg_catalog", "pg_attribute"),
        "a",
        join("a", "conrelid", "local_num"),
    );
    let local = Expr::col(("a", "attname")).cast_as("text");
    if foreign {
        q.expr_as(rel("confrelid"), "parent")
            .expr_as(rel("conrelid"), "child")
            .expr_as(Expr::col(("k", "conname")).cast_as("text"), "name")
            .expr_as(
                Expr::col(("k", "confdeltype")).eq(fixed("c")),
                "cascade_delete",
            )
            .expr_as(local, "local_col")
            .expr_as(Expr::col(("b", "attname")).cast_as("text"), "remote_col")
            .join_as(
                JoinType::InnerJoin,
                ("pg_catalog", "pg_attribute"),
                "b",
                join("b", "confrelid", "remote_num"),
            )
            .order_by(("k", "confrelid"), Order::Asc);
    } else {
        q.expr(rel("conrelid"))
            .expr(local)
            .expr(Expr::col(("a", "atttypid")).eq(fixed("uuid").cast_as("regtype")));
    }
    q.order_by(("k", "conrelid"), Order::Asc);
    if foreign {
        q.order_by(("k", "conname"), Order::Asc);
    }
    q.order_by(("k", "position"), Order::Asc)
        .limit(LIMIT as u64 + 1)
        .take()
}
pub(super) async fn foreign(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(&expanded(true));
    checked(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn primary(db: &mut PgConnection) -> Result<Vec<(String, String, bool)>> {
    let (sql, args) = statement(&expanded(false));
    checked(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

#[test]
fn constraint_keys_keep_their_declared_order() {
    for foreign in [true, false] {
        let (sql, args) = statement(&expanded(foreign));
        assert_eq!(
            sql.0.matches("pg_catalog.unnest").count(),
            if foreign { 2 } else { 1 }
        );
        assert!(sql.0.contains("pg_catalog.generate_subscripts"));
        assert!(sql.0.ends_with(r#""k"."position" ASC LIMIT $1"#));
        assert_eq!(args.0.0.len(), 1);
    }
}
