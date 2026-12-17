use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn change_details() -> SelectStatement {
    let corrected = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "assignment_amendments"), "a")
            .and_where(Expr::col(("a", "change_id")).equals(("r", "id")))
            .and_where(Expr::col(("a", "approval_mode")).eq("staff_correction"))
            .take(),
    );
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "claim_id"),
            ("r", "status"),
            ("r", "created_at"),
            ("r", "reason"),
            ("r", "requires_coordination"),
        ])
        .expr_as(Expr::col(("r", "shared_schedule_group_id")), "group_id")
        .expr_as(
            Expr::col(("r", "company_review_patch")).is_not_null(),
            "review",
        )
        .expr_as(
            Expr::col(("r", "original")).binary(
                sea_query::extension::postgres::PgBinOper::CastJsonField,
                Expr::val("course_run_id"),
            ),
            "run_id",
        )
        .columns([
            ("r", "original"),
            ("r", "proposed"),
            ("r", "version"),
            ("r", "requester_id"),
            ("r", "lecturer_id"),
            ("r", "staff_direct"),
            ("r", "company_review_price"),
            ("r", "company_review_patch"),
            ("r", "manager_approved_by"),
            ("r", "manager_approved_at"),
            ("r", "lecturer_approved_at"),
            ("r", "updated_at"),
            ("r", "applied_at"),
            ("r", "requested_by_customer"),
        ])
        .expr_as(corrected, "corrected")
        .from_as(("private", "assignment_change_requests"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "change_visible"),
            "v",
            Expr::col(("v", "id")).equals(("r", "id")),
        )
        .take()
}

pub(super) fn change_events() -> SelectStatement {
    Query::select()
        .columns([
            ("e", "id"),
            ("e", "change_id"),
            ("e", "action"),
            ("e", "created_at"),
            ("e", "actor_id"),
            ("e", "note"),
            ("p", "display_name"),
        ])
        .from_as(("private", "assignment_change_events"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "change_visible"),
            "v",
            Expr::col(("v", "id")).equals(("e", "change_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("e", "actor_id")),
        )
        .take()
}
