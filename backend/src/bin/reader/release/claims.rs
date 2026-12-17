//! Claim and withdrawal read projections used by assignment release flows.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn release_claims_v2() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("c", "lecturer_id"),
            ("c", "status"),
        ])
        .expr_as(Expr::col(("c", "lecturer_id")).equals(("a", "id")), "own")
        .column(("j", "title"))
        .column(("j", "course_run_id"))
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "invoice_items"), "i")
                    .and_where(Expr::col(("i", "claim_id")).equals(("c", "id")))
                    .take(),
            ),
            "invoiced",
        )
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "emergency_assignment_days"), "e")
                    .and_where(Expr::col(("e", "source_claim_id")).equals(("c", "id")))
                    .take(),
            ),
            "emergency",
        )
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "market_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("a", "manager"))
                .or(Expr::col(("a", "id")).equals(("c", "lecturer_id")))
                .or(Expr::col(("c", "id")).in_subquery(
                    Query::select()
                        .column("id")
                        .from(("private", "decision_target"))
                        .take(),
                ))
                .or(crate::commands::path()
                    .eq("/rpc/claim_replacement")
                    .and(Expr::col(("a", "teacher")).and(super::target::replacement())))
                .or(crate::commands::path()
                    .eq("/rpc/respond_job_substitution")
                    .and(super::target::substitution())),
        )
        .take()
}
pub(super) fn release_session_times() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("c", "id")), "claim_id")
        .column(("s", "starts_at"))
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "release_claims_v2"),
            "c",
            Expr::col(("c", "id")).equals(("s", "claim_id")),
        )
        .take()
}
pub(super) fn release_items_v2() -> SelectStatement {
    Query::select()
        .columns([
            ("w", "id"),
            ("w", "claim_id"),
            ("w", "lecturer_id"),
            ("w", "reason"),
            ("w", "review_reason"),
            ("w", "status"),
            ("w", "created_at"),
            ("w", "resolved_at"),
        ])
        .columns([("c", "job_id"), ("c", "title")])
        .expr_as(Expr::col(("c", "status")), "claim_status")
        .columns([
            ("c", "invoiced"),
            ("c", "own"),
            ("c", "emergency"),
            ("p", "display_name"),
        ])
        .from_as(("private", "assignment_withdrawals"), "w")
        .join_as(
            JoinType::InnerJoin,
            ("private", "release_claims_v2"),
            "c",
            Expr::col(("c", "id"))
                .equals(("w", "claim_id"))
                .and(Expr::col(("c", "lecturer_id")).equals(("w", "lecturer_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("w", "lecturer_id")),
        )
        .take()
}
pub(super) fn release_facts() -> SelectStatement {
    Query::select()
        .column(("c", "id"))
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "jobs"), "j")
                    .join_as(
                        JoinType::InnerJoin,
                        ("public", "job_claims"),
                        "a",
                        Expr::col(("a", "job_id")).equals(("j", "id")),
                    )
                    .and_where(Expr::col(("j", "course_run_id")).equals(("c", "course_run_id")))
                    .and_where(Expr::col(("a", "lecturer_id")).equals(("c", "lecturer_id")))
                    .and_where(Expr::col(("a", "status")).eq("confirmed"))
                    .take(),
            ),
            "teaches",
        )
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "course_enrolments"), "e")
                    .and_where(Expr::col(("e", "course_run_id")).equals(("c", "course_run_id")))
                    .and_where(Expr::col(("e", "user_id")).equals(("c", "lecturer_id")))
                    .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
                    .take(),
            ),
            "enrolled",
        )
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "jobs"), "j")
                    .and_where(Expr::col(("j", "course_run_id")).equals(("c", "course_run_id")))
                    .and_where(Expr::col(("j", "status")).eq("draft"))
                    .and_where(Expr::col(("j", "id")).ne(Expr::col(("c", "job_id"))))
                    .take(),
            ),
            "other_draft",
        )
        .from_as(("private", "release_target"), "c")
        .take()
}
