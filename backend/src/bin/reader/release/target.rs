use crate::commands::{path, setting_uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgFunc};

pub(super) fn replacement() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "replacement_offers"), "o")
            .and_where(Expr::col(("o", "original_claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("o", "status")).eq("open"))
            .and_where(Expr::col(("o", "id")).eq(setting_uuid("luminovia.replacement_id")))
            .and_where(
                Expr::col(("o", "mode"))
                    .eq("open")
                    .or(Expr::col(("a", "id"))
                        .eq(PgFunc::any(Expr::col(("o", "invited_user_ids"))))),
            )
            .take(),
    )
}

pub(super) fn substitution() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "job_substitutions"), "sub")
            .and_where(Expr::col(("sub", "original_claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("sub", "target_user_id")).equals(("a", "id")))
            .and_where(Expr::col(("sub", "id")).eq(setting_uuid("luminovia.substitution_id")))
            .and_where(Expr::col(("sub", "status")).is_in(["pending", "accepting"]))
            .take(),
    )
}

pub(super) fn release_target() -> SelectStatement {
    let claim = || Expr::col(("c", "id"));
    let manager = || Expr::col(("a", "manager"));
    let teacher = || Expr::col(("a", "teacher"));
    let own = || Expr::col(("c", "own"));
    let can_delegate = || manager().or(teacher().and(own()));
    let decision = claim().in_subquery(
        Query::select()
            .column("id")
            .from(("private", "decision_target"))
            .take(),
    );
    let permitted = decision
        .or(path()
            .eq("/rpc/claim_replacement")
            .and(teacher())
            .and(replacement()))
        .or(path()
            .is_in([
                "/rpc/request_replacement",
                "/rpc/propose_job_substitution",
                "/rpc/substitution_candidates",
            ])
            .and(can_delegate()))
        .or(path()
            .eq("/rpc/respond_job_substitution")
            .and(teacher())
            .and(substitution()))
        .or(path()
            .is_in([
                "/rpc/request_assignment_withdrawal",
                "/rpc/report_assignment_sick_day",
            ])
            .and(own())
            .and(teacher()))
        .or(path().eq("/rpc/cancel_job_assignment").and(can_delegate()))
        .or(manager().and(path().is_in([
            "/rpc/review_assignment_withdrawal",
            "/rpc/replace_job_lecturer",
            "/rpc/assignment_change_action",
        ])));
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("c", "lecturer_id"),
            ("c", "course_run_id"),
        ])
        .from_as(("private", "release_claims_v2"), "c")
        .join_as(
            JoinType::CrossJoin,
            ("private", "market_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(claim().eq(setting_uuid("luminovia.release_id")))
        .and_where(permitted)
        .take()
}
