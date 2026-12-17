//! Role-aware handoff history and typed source facts.
use crate::{commands::path, reader_scope::grant};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn handoff_history() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "job_id"),
            ("s", "original_claim_id"),
            ("s", "target_user_id"),
        ])
        .expr_as(Expr::col(("target", "display_name")), "target_name")
        .expr_as(Expr::col(("proposer", "display_name")), "proposer_name")
        .expr_as(
            Expr::col(("s", "target_user_id")).equals(("a", "id")),
            "recipient",
        )
        .expr_as(
            Expr::col(("s", "proposed_by")).equals(("a", "id")),
            "proposer",
        )
        .expr_as(
            Expr::col(("c", "lecturer_id")).equals(("a", "id")),
            "original",
        )
        .column(("a", "manager"))
        .expr_as(Expr::col(("s", "pricing_context")).is_not_null(), "priced")
        .columns([
            ("s", "reason"),
            ("s", "status"),
            ("s", "expires_at"),
            ("s", "created_at"),
            ("s", "accepted_claim_id"),
        ])
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "reader_customer_jobs"), "j")
                    .and_where(Expr::col(("j", "id")).equals(("s", "job_id")))
                    .take(),
            ),
            "released",
        )
        .expr_as(grant("finance.gross.read"), "gross")
        .from_as(("private", "job_substitutions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("s", "original_claim_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "market_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "target",
            Expr::col(("target", "id")).equals(("s", "target_user_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "proposer",
            Expr::col(("proposer", "id")).equals(("s", "proposed_by")),
        )
        .and_where(
            Expr::col(("s", "target_user_id"))
                .equals(("a", "id"))
                .or(Expr::col(("s", "proposed_by")).equals(("a", "id")))
                .or(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
                .or(Expr::col(("a", "manager"))),
        )
        .take()
}
pub(super) fn handoff_quotes() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("s", "quote"), ("s", "quote_hash")])
        .from_as(("private", "job_substitutions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "handoff_history"),
            "h",
            Expr::col(("h", "id")).equals(("s", "id")),
        )
        .and_where(can_read_quote())
        .take()
}
pub(super) fn handoff_terms() -> SelectStatement {
    let terms = Expr::col(("s", "quote")).sub(
        Expr::val("{amount,total_amount,currency,rate_unit,terms,terms_version}").cast_as("text[]"),
    );
    Query::select()
        .column(("s", "id"))
        .expr_as(terms, "terms")
        .from_as(("private", "job_substitutions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "handoff_history"),
            "h",
            Expr::col(("h", "id")).equals(("s", "id")),
        )
        .and_where(can_read_quote().not())
        .take()
}
pub(super) fn handoff_source() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("c", "lecturer_id"),
            ("c", "status"),
            ("c", "currency"),
            ("c", "rate_unit"),
            ("c", "amount"),
            ("c", "total_amount"),
            ("c", "terms"),
            ("c", "terms_version"),
        ])
        .columns([
            ("j", "title"),
            ("j", "customer_name"),
            ("j", "location"),
            ("j", "delivery_type"),
            ("j", "time_zone"),
        ])
        .expr_as(Expr::col(("j", "status")), "job_status")
        .columns([
            ("j", "capacity"),
            ("j", "lifecycle_version"),
            ("j", "requires_contract"),
            ("j", "company_internal"),
            ("r", "organisation_id"),
            ("r", "own_lecturers_only"),
            ("r", "archived_at"),
            ("o", "pricing_mode"),
        ])
        .expr_as(Expr::col(("o", "organisation_id")), "customer")
        .columns([("o", "gross_amount"), ("o", "gross_total_amount")])
        .expr_as(Expr::col(("o", "currency")), "gross_currency")
        .columns([
            ("o", "platform_percent"),
            ("o", "platform_total_amount"),
            ("o", "regular_percent"),
            ("o", "senior_percent"),
            ("o", "policy_version"),
            ("o", "platform_percent_override"),
            ("o", "platform_share_fixed_total"),
            ("o", "platform_share_per_teaching_day"),
            ("o", "training_components"),
            ("o", "training_creation_preset"),
        ])
        .expr_as(Expr::col(("l", "claim_id")), "ledger")
        .expr_as(Expr::col(("l", "organisation_id")), "booked_customer")
        .expr_as(Expr::col(("l", "currency")), "booked_currency")
        .expr_as(Expr::col(("l", "gross_amount")), "booked_rate")
        .expr_as(Expr::col(("l", "gross_total_amount")), "booked_total")
        .expr_as(Expr::col(("l", "platform_percent")), "booked_percent")
        .expr_as(Expr::col(("l", "platform_total_amount")), "booked_platform")
        .expr_as(Expr::col(("l", "lecturer_net_amount")), "booked_net")
        .expr_as(Expr::col(("l", "lecturer_net_total_amount")), "booked_fee")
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
        .from_as(("private", "release_target"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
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
            ("private", "claim_revenue_ledger"),
            "l",
            Expr::col(("l", "claim_id")).equals(("c", "id")),
        )
        .and_where(path().is_in([
            "/rpc/request_replacement",
            "/rpc/claim_replacement",
            "/rpc/substitution_candidates",
            "/rpc/propose_job_substitution",
            "/rpc/respond_job_substitution",
        ]))
        .take()
}

fn can_read_quote() -> Expr {
    Expr::col(("h", "gross")).or(Expr::col(("h", "recipient")).and(Expr::col(("h", "priced"))))
}
