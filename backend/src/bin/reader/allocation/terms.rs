use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn allocation_terms() -> SelectStatement {
    let invited = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "job_publication_invitees"), "i")
            .and_where(Expr::col(("i", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("i", "lecturer_id")).equals(("a", "teacher")))
            .and_where(Expr::col(("i", "cancelled_at")).is_null())
            .take(),
    );
    let member = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_lecturers"), "l")
            .and_where(Expr::col(("l", "lecturer_id")).equals(("a", "teacher")))
            .and_where(Expr::col(("l", "organisation_id")).equals(("r", "organisation_id")))
            .take(),
    );
    let source = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "emergency_assignment_days"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("e", "source_claim_id")),
            )
            .and_where(Expr::col(("e", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "teacher")))
            .take(),
    );
    let rejected = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_lecturer_decisions"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("d", "claim_id")),
            )
            .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "teacher")))
            .and_where(Expr::col(("d", "decision")).eq("rejected"))
            .and_where(Expr::col(("d", "rejection_released_at")).is_null())
            .take(),
    );

    Query::select()
        .columns([
            ("j", "id"),
            ("j", "course_run_id"),
            ("j", "claim_deadline"),
            ("j", "lifecycle_version"),
            ("j", "company_internal"),
            ("j", "capacity"),
            ("j", "time_zone"),
            ("j", "rate_unit"),
            ("j", "delivery_type"),
            ("j", "amount"),
            ("j", "total_amount"),
            ("j", "currency"),
            ("j", "terms"),
            ("j", "terms_version"),
            ("j", "status"),
            ("r", "archived_at"),
            ("r", "own_lecturers_only"),
        ])
        .expr_as(Expr::col(("o", "organisation_id")), "customer")
        .expr_as(Expr::col(("o", "currency")), "gross_currency")
        .columns([
            ("o", "pricing_mode"),
            ("o", "gross_amount"),
            ("o", "gross_total_amount"),
            ("o", "regular_percent"),
            ("o", "senior_percent"),
            ("o", "platform_percent_override"),
            ("o", "platform_share_fixed_total"),
            ("o", "platform_share_per_teaching_day"),
            ("o", "training_components"),
            ("o", "training_creation_preset"),
        ])
        .expr_as(Expr::col(("p", "state")), "audience_state")
        .columns([("p", "audience"), ("p", "selection_ends_at")])
        .expr_as(invited, "invited")
        .expr_as(member, "member")
        .expr_as(source, "source")
        .expr_as(rejected, "rejected")
        .from_as(("private", "allocation_scope"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("a", "offer")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_commission_offers"),
            "o",
            Expr::col(("o", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_publication_plans"),
            "p",
            Expr::col(("p", "job_id")).equals(("j", "id")),
        )
        .take()
}
