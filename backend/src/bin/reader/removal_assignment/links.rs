//! Typed claim link and post-delete assignment projections.
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn exists_one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

pub(super) fn job() -> SelectStatement {
    Query::select()
        .columns([("j", "id"), ("j", "status"), ("j", "capacity")])
        .expr_as(Expr::val(true), "lock_only")
        .from_as(("public", "jobs"), "j")
        .and_where(Expr::exists(
            exists_one("private", "removal_assignment_gate", "g")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "id")).equals(("g", "target_id")),
                )
                .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
                .take(),
        ))
        .take()
}

pub(super) fn capture() -> SelectStatement {
    Query::select()
        .columns([("x", "operation_id"), ("x", "job_id"), ("x", "lecturer_id")])
        .from_as(("private", "removal_assignment_links"), "x")
        .and_where(Expr::col(("x", "tx")).eq(Func::cust("pg_catalog.pg_current_xact_id")))
        .and_where(Expr::exists(
            exists_one("private", "removal_assignment_gate", "g")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "id")).equals(("g", "target_id")),
                )
                .and_where(Expr::col(("g", "id")).equals(("x", "operation_id")))
                .and_where(Expr::col(("g", "permit_id")).equals(("x", "permit_id")))
                .and_where(Expr::col(("c", "job_id")).equals(("x", "job_id")))
                .and_where(Expr::col(("c", "lecturer_id")).equals(("x", "lecturer_id")))
                .take(),
        ))
        .take()
}

pub(super) fn release() -> SelectStatement {
    Query::select()
        .columns([("x", "operation_id"), ("x", "job_id"), ("x", "lecturer_id")])
        .from_as(("private", "removal_assignment_links"), "x")
        .and_where(Expr::col(("x", "tx")).eq(Func::cust("pg_catalog.pg_current_xact_id")))
        .and_where(Expr::exists(
            exists_one("private", "removal_assignment_gate", "g")
                .and_where(Expr::col(("g", "id")).equals(("x", "operation_id")))
                .and_where(Expr::col(("g", "permit_id")).equals(("x", "permit_id")))
                .and_where(
                    Expr::exists(
                        exists_one("public", "job_claims", "c")
                            .and_where(Expr::col(("c", "id")).equals(("g", "target_id")))
                            .take(),
                    )
                    .not(),
                )
                .take(),
        ))
        .take()
}

pub(super) fn departed() -> SelectStatement {
    Query::select()
        .columns([("x", "job_id"), ("x", "lecturer_id")])
        .from_as(("private", "removal_assignment_release"), "x")
        .and_where(
            Expr::exists(
                exists_one("public", "job_claims", "c")
                    .and_where(Expr::col(("c", "job_id")).equals(("x", "job_id")))
                    .and_where(Expr::col(("c", "lecturer_id")).equals(("x", "lecturer_id")))
                    .and_where(Expr::col(("c", "status")).eq("confirmed"))
                    .take(),
            )
            .not(),
        )
        .take()
}

pub(super) fn capacity() -> SelectStatement {
    Query::select()
        .columns([("j", "id"), ("j", "status"), ("j", "capacity")])
        .from_as(("public", "jobs"), "j")
        .and_where(Expr::col(("j", "status")).ne("archived"))
        .and_where(
            Expr::col(("j", "id")).in_subquery(
                Query::select()
                    .column("job_id")
                    .from(("private", "removal_assignment_release"))
                    .take(),
            ),
        )
        .take()
}

#[test]
fn assignment_links_keep_claim_and_transaction_fences() {
    use sea_query::PostgresQueryBuilder;

    let job = job().to_string(PostgresQueryBuilder);
    let capture = capture().to_string(PostgresQueryBuilder);
    let release = release().to_string(PostgresQueryBuilder);
    let departed = departed().to_string(PostgresQueryBuilder);
    let capacity = capacity().to_string(PostgresQueryBuilder);
    assert!(job.contains("lock_only") && job.contains("target_id"));
    assert!(capture.contains("pg_catalog.pg_current_xact_id()"));
    for field in ["operation_id", "permit_id", "job_id", "lecturer_id"] {
        assert!(capture.contains(field), "capture missing {field}");
    }
    assert!(release.contains("NOT") && release.contains("EXISTS"));
    assert!(
        departed.contains("confirmed") && departed.contains("NOT") && departed.contains("EXISTS")
    );
    assert!(capacity.contains("archived") && capacity.contains("removal_assignment_release"));
}
