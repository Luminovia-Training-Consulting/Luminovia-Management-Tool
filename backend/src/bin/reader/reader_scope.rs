//! Shared read predicates. Keep identity scalar so ambiguous identities fail closed.
use sea_query::{Expr, ExprTrait, Query};

pub(super) fn grant(permission: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq(permission))
            .take(),
    )
}

pub(super) fn operational() -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column("operational")
                .from(("private", "reader_identity"))
                .take()
                .into(),
        ),
    )
}
