use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) fn case_sessions() -> SelectStatement {
    let superseded = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "assignment_session_supersessions"), "x")
            .and_where(Expr::col(("x", "session_id")).equals(("s", "id")))
            .take(),
    );
    Query::select()
        .expr_as(Expr::col(("c", "id")), "claim_id")
        .columns([
            ("s", "id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("s", "released_at"),
        ])
        .expr_as(superseded, "superseded")
        .from_as(("private", "case_claims"), "c")
        .join_as(
            sea_query::JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id")).equals(("c", "id")),
        )
        .take()
}

pub(super) fn case_schedule() -> SelectStatement {
    let claim = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "case_claims"), "c")
            .and_where(Expr::col(("c", "job_id")).equals(("s", "job_id")))
            .take(),
    );
    Query::select()
        .columns([("s", "id"), ("s", "job_id")])
        .from_as(("public", "job_sessions"), "s")
        .and_where(claim)
        .take()
}
