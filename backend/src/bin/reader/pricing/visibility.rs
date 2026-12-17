//! Pricing facts and write eligibility projections.
use crate::commands::{allowed, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn pricing_policy() -> SelectStatement {
    Query::select()
        .columns(["version", "regular_percent", "senior_percent"])
        .from(("private", "compensation_policy"))
        .and_where(Expr::col("singleton"))
        .and_where(allowed("pricing_admin"))
        .take()
}
pub(super) fn pricing_visible_policy() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "rate_unit"),
            ("j", "time_zone"),
            ("j", "company_internal"),
            ("o", "gross_amount"),
            ("o", "gross_total_amount"),
            ("o", "platform_percent_override"),
            ("o", "platform_share_fixed_total"),
            ("o", "platform_share_per_teaching_day"),
            ("o", "pricing_mode"),
            ("o", "policy_version"),
            ("o", "regular_percent"),
            ("o", "senior_percent"),
        ])
        .column(("a", "gross"))
        .column(("o", "currency"))
        .column(("o", "platform_total_amount"))
        .column(("o", "platform_percent"))
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::CrossJoin,
            ("private", "pricing_capabilities"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_commission_offers"),
            "o",
            Expr::col(("j", "id")).equals(("o", "job_id")),
        )
        .and_where(
            Expr::col(("a", "gross")).or(Expr::col(("a", "price_own"))
                .and(Expr::col(("j", "created_by")).eq(uid()))
                .and(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "course_runs"), "r")
                        .and_where(Expr::col(("r", "id")).equals(("j", "course_run_id")))
                        .and_where(Expr::col(("r", "organisation_id")).is_not_null())
                        .take(),
                ))
                .and(
                    Expr::col(("o", "job_id"))
                        .is_null()
                        .or(Expr::col(("o", "platform_percent_override")).is_not_null())
                        .or(Expr::col(("o", "platform_share_fixed_total")).is_not_null())
                        .or(Expr::col(("o", "platform_share_per_teaching_day")).is_not_null()),
                )),
        )
        .take()
}
pub(super) fn pricing_policy_slots() -> SelectStatement {
    Query::select()
        .columns([("s", "job_id"), ("s", "starts_at"), ("s", "ends_at")])
        .from_as(("public", "job_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "pricing_visible_policy"),
            "p",
            Expr::col(("p", "id")).equals(("s", "job_id")),
        )
        .take()
}
pub(super) fn pricing_editable() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "currency"),
            ("r", "organisation_id"),
            ("p", "version"),
            ("a", "edition"),
            ("v", "gross"),
        ])
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("j", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "pricing_visible_policy"),
            "v",
            Expr::col(("v", "id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "pricing_capabilities"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "compensation_policy"),
            "p",
            Expr::col(("p", "singleton")),
        )
        .and_where(Expr::col(("j", "status")).is_in(["draft", "published"]))
        .and_where(Expr::col(("j", "company_internal")).not())
        .and_where(Expr::col(("r", "organisation_id")).is_not_null())
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "training_block_imports"), "b")
                    .and_where(Expr::col(("b", "job_id")).equals(("j", "id")))
                    .take(),
            )
            .not(),
        )
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "job_claims"), "c")
                    .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
                    .take(),
            )
            .not(),
        )
        .take()
}
