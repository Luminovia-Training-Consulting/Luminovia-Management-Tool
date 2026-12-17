use super::scalar_uid;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn reader_release_inputs_v2() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("c", "job_id")])
        .expr_as(Expr::col(("d", "mode")), "default_mode")
        .expr_as(Expr::col(("d", "lead_hours")), "default_hours")
        .columns([("p", "mode"), ("p", "lead_hours")])
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::CrossJoin,
            ("private", "assignment_customer_policy"),
            "d",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_teacher_jobs"),
            "t",
            Expr::col(("t", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "reader_job_owners"),
            "o",
            Expr::col(("o", "job_id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "organisation_assignment_customer_policies"),
            "p",
            Expr::col(("p", "organisation_id")).equals(("o", "organisation_id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("c", "lecturer_id")).eq(scalar_uid()))
        .take()
}

pub(super) fn reader_release_session_times() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("c", "id")), "claim_id")
        .column(("s", "starts_at"))
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_teacher_jobs"),
            "t",
            Expr::col(("t", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id"))
                .equals(("c", "id"))
                .and(Expr::col(("s", "released_at")).is_null()),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("c", "lecturer_id")).eq(scalar_uid()))
        .take()
}
