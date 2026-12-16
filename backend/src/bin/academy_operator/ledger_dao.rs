use sea_query::{Expr, ExprTrait, Func, Query};
// PostgreSQL evaluates set-returning select items in lockstep. Pair each
// statement with its true subscript and stop at 1, including NULL elements.
// A single subscript on a multidimensional array produces NULL.
pub(super) fn source_at_one() -> Expr {
    let statements = || Expr::col(("ledger", "statements"));
    let pairs = Query::select()
        .expr_as(Func::cust("pg_catalog.unnest").arg(statements()), "item")
        .expr_as(
            Func::cust("pg_catalog.generate_subscripts")
                .arg(statements())
                .arg(1),
            "idx",
        )
        .take();
    let source = Query::select()
        .column("item")
        .from_subquery(pairs, "entries")
        .and_where(Expr::col("idx").eq(1))
        .and_where(Expr::from(Func::cust("pg_catalog.array_ndims").arg(statements())).eq(1))
        .limit(1)
        .take();
    Expr::SubQuery(None, Box::new(source.into()))
}
