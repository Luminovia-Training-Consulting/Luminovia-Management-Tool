use sea_query::{
    Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

pub(super) fn handoff_dates() -> SelectStatement {
    Query::select()
        .columns([
            ("t", "id"),
            ("t", "starts_at"),
            ("t", "ends_at"),
            ("t", "released_at"),
        ])
        .expr_as(
            Expr::col(("d", "defaults")).binary(PgBinOper::CastJsonField, "mode"),
            "mode",
        )
        .column(("d", "overrides_enabled"))
        .expr_as(
            Expr::col(("ov", "config")).binary(PgBinOper::CastJsonField, "mode"),
            "override_mode",
        )
        .from_as(("private", "release_target"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "t",
            Expr::col(("t", "claim_id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "job_sessions"),
            "s",
            Expr::col(("s", "job_id"))
                .equals(("a", "job_id"))
                .and(Expr::col(("s", "starts_at")).equals(("t", "starts_at")))
                .and(Expr::col(("s", "ends_at")).equals(("t", "ends_at"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("a", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_session_delivery"),
            "ov",
            Expr::col(("ov", "course_session_id")).equals(("s", "course_session_id")),
        )
        .take()
}
pub(super) fn handoff_parties() -> SelectStatement {
    let proposer = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "rp",
            Expr::col(("rp", "role")).equals(("u", "role")),
        )
        .and_where(Expr::col(("p", "id")).equals(("s", "proposed_by")))
        .and_where(Expr::col(("p", "active")).eq(true))
        .and_where(Expr::col(("rp", "permission")).eq("jobs.manage"))
        .take();
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "job_id"),
            ("s", "original_claim_id"),
            ("s", "target_user_id"),
            ("s", "proposed_by"),
            ("c", "lecturer_id"),
        ])
        .expr_as(Expr::exists(proposer), "proposer_can_manage")
        .from_as(("private", "job_substitutions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "handoff_history"),
            "h",
            Expr::col(("h", "id")).equals(("s", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("s", "original_claim_id")),
        )
        .take()
}
