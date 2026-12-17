//! Typed target and post-delete dependent removal projections.
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

pub(super) fn target() -> SelectStatement {
    Query::select()
        .columns([("g", "id"), ("g", "permit_id"), ("g", "target_id")])
        .from_as(("private", "removal_dependent_gate"), "g")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("g", "target_id"))
                .and(Expr::col(("p", "active")).eq(false)),
        )
        .take()
}

pub(super) fn jobs() -> SelectStatement {
    Query::select()
        .column(("j", "id"))
        .expr_as(Expr::val(true), "lock_only")
        .from_as(("public", "jobs"), "j")
        .and_where(Expr::exists(
            one("private", "removal_dependent_target", "t")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "lecturer_id")).equals(("t", "target_id")),
                )
                .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
                .take(),
        ))
        .take()
}

pub(super) fn capture() -> SelectStatement {
    Query::select()
        .columns([("x", "operation_id"), ("x", "job_id")])
        .from_as(("private", "removal_dependent_links"), "x")
        .and_where(Expr::col(("x", "tx")).eq(Func::cust("pg_catalog.pg_current_xact_id")))
        .and_where(Expr::exists(
            one("private", "removal_dependent_target", "t")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "lecturer_id")).equals(("t", "target_id")),
                )
                .and_where(Expr::col(("t", "id")).equals(("x", "operation_id")))
                .and_where(Expr::col(("t", "permit_id")).equals(("x", "permit_id")))
                .and_where(Expr::col(("c", "job_id")).equals(("x", "job_id")))
                .take(),
        ))
        .take()
}

pub(super) fn release() -> SelectStatement {
    Query::select()
        .columns([("x", "operation_id"), ("x", "job_id")])
        .from_as(("private", "removal_dependent_links"), "x")
        .and_where(Expr::col(("x", "tx")).eq(Func::cust("pg_catalog.pg_current_xact_id")))
        .and_where(Expr::exists(
            one("private", "removal_dependent_gate", "g")
                .and_where(Expr::col(("g", "id")).equals(("x", "operation_id")))
                .and_where(Expr::col(("g", "permit_id")).equals(("x", "permit_id")))
                .and_where(
                    Expr::exists(
                        one("public", "profiles", "p")
                            .and_where(Expr::col(("p", "id")).equals(("g", "target_id")))
                            .take(),
                    )
                    .not(),
                )
                .and_where(
                    Expr::exists(
                        one("public", "job_claims", "c")
                            .and_where(Expr::col(("c", "lecturer_id")).equals(("g", "target_id")))
                            .take(),
                    )
                    .not(),
                )
                .take(),
        ))
        .take()
}

pub(super) fn capacity() -> SelectStatement {
    Query::select()
        .columns([("j", "id"), ("j", "status"), ("j", "capacity")])
        .from_as(("public", "jobs"), "j")
        .and_where(Expr::col(("j", "status")).is_in(["published", "filled"]))
        .and_where(
            Expr::col(("j", "id")).in_subquery(
                Query::select()
                    .column("job_id")
                    .from(("private", "removal_dependent_release"))
                    .take(),
            ),
        )
        .take()
}
