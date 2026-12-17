use sea_query::{
    Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

pub(super) fn publication_slots() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "job_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .expr_as(
            Expr::col(("d", "defaults")).binary(PgBinOper::CastJsonField, "mode"),
            "mode",
        )
        .columns([("d", "overrides_enabled")])
        .expr_as(
            Expr::col(("o", "config")).binary(PgBinOper::CastJsonField, "mode"),
            "override_mode",
        )
        .from_as(("public", "job_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "publication_jobs"),
            "j",
            Expr::col(("j", "id")).equals(("s", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_sessions"),
            "c",
            Expr::col(("c", "id"))
                .equals(("s", "course_session_id"))
                .and(Expr::col(("c", "course_run_id")).equals(("j", "course_run_id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("c", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_session_delivery"),
            "o",
            Expr::col(("o", "course_session_id")).equals(("c", "id")),
        )
        .take()
}
pub(super) fn publication_claims() -> SelectStatement {
    let jobs = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "publication_jobs"), "j")
        .and_where(Expr::col(("j", "id")).equals(("c", "job_id")))
        .take();
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("c", "lecturer_id"),
            ("c", "status"),
            ("d", "decision"),
            ("d", "rejection_released_at"),
        ])
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::LeftJoin,
            ("private", "company_lecturer_decisions"),
            "d",
            Expr::col(("d", "claim_id")).equals(("c", "id")),
        )
        .and_where(Expr::exists(jobs))
        .take()
}
pub(super) fn publication_sources() -> SelectStatement {
    Query::select()
        .columns([("e", "job_id"), ("c", "lecturer_id")])
        .expr_as(Expr::col(("c", "job_id")), "source")
        .from_as(("private", "emergency_assignment_days"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("e", "source_claim_id")),
        )
        .and_where(super::access())
        .take()
}
