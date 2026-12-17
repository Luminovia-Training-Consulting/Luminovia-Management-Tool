//! Actor, ledger, and released-claim projections for customer receivables.
use crate::commands::{path, setting_uuid, setting_uuid_array};
use crate::reader_scope::grant;
use sea_query::extension::postgres::PgFunc;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn management() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq("management"))
            .take(),
    )
    .and(grant("organisations.manage"))
}

pub(super) fn receivable_actor() -> SelectStatement {
    let jobs_review = Expr::col(("a", "jobs")).and(management());
    let reviewer = Expr::col(("a", "gross")).or(jobs_review);
    let gross_routes = Expr::col(("k", "route")).is_in([
        "/rpc/accounting_customer_claims",
        "/rpc/register_customer_invoice",
        "/rpc/register_customer_credit_note",
        "/rpc/record_customer_invoice_payment",
        "/rpc/reverse_customer_invoice_payment",
        "/rpc/record_customer_invoice_refund",
        "/rpc/reverse_customer_invoice_refund",
        "/rpc/apply_customer_invoice_credit_note",
        "/rpc/reverse_customer_invoice_credit_note",
    ]);
    let intake_routes = Expr::col(("k", "route")).is_in([
        "/rpc/company_invoice_intake_candidates",
        "/rpc/company_invoice_intake_candidates_page",
        "/rpc/submit_company_invoice_intake",
        "/rpc/company_invoice_intakes",
    ]);
    let intake_member = Expr::col(("k", "org")).in_subquery(
        Query::select()
            .column("organisation_id")
            .from(("private", "dashboard_memberships"))
            .take(),
    );
    let review_routes = Expr::col(("k", "route")).is_in([
        "/rpc/company_invoice_intakes",
        "/rpc/review_company_invoice_intake",
    ]);
    Query::select()
        .columns([("a", "id"), ("a", "gross")])
        .columns([
            ("k", "org"),
            ("k", "key"),
            ("k", "route"),
            ("k", "version_key"),
            ("k", "selected"),
        ])
        .expr_as(reviewer.clone(), "reviewer")
        .from_as(("private", "analytics_actor"), "a")
        .join_subquery(
            JoinType::InnerJoin,
            Query::select()
                .expr_as(path(), "route")
                .expr_as(setting_uuid("luminovia.bill_org"), "org")
                .expr_as(setting_uuid("luminovia.bill_key"), "key")
                .expr_as(setting_uuid("luminovia.bill_version"), "version_key")
                .expr_as(setting_uuid_array("luminovia.bill_selected"), "selected")
                .take(),
            "k",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("a", "gross"))
                .and(gross_routes)
                .or(intake_routes.and(intake_member))
                .or(review_routes.and(reviewer)),
        )
        .take()
}

pub(super) fn receivable_ledger() -> SelectStatement {
    let route = Expr::col(("a", "route"));
    let selected = Expr::col(("l", "claim_id")).eq(PgFunc::any(Expr::col(("a", "selected"))));
    let review_intake = route
        .clone()
        .eq("/rpc/review_company_invoice_intake")
        .and(Expr::col(("r", "intake_id")).equals(("a", "key")));
    let selection_routes = route
        .eq("/rpc/register_customer_invoice")
        .or(Expr::col(("a", "route"))
            .eq("/rpc/submit_company_invoice_intake")
            .and(Expr::col(("l", "organisation_id")).equals(("a", "org"))))
        .or(review_intake);
    Query::select()
        .columns([
            ("l", "claim_id"),
            ("l", "job_id"),
            ("j", "title"),
            ("l", "organisation_id"),
        ])
        .expr_as(Expr::col(("o", "name")), "organisation_name")
        .columns([
            ("l", "currency"),
            ("l", "gross_total_amount"),
            ("l", "accepted_at"),
            ("j", "capacity"),
        ])
        .expr_as(Expr::col(("x", "claim_id")).is_not_null(), "billed")
        .expr_as(Expr::col(("r", "intake_id")), "reserved")
        .from_as(("private", "claim_revenue_ledger"), "l")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("l", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("l", "organisation_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "receivable_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "accounting_customer_items"),
            "x",
            Expr::col(("x", "claim_id")).equals(("l", "claim_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "company_invoice_intake_claims"),
            "r",
            Expr::col(("r", "claim_id")).equals(("l", "claim_id")),
        )
        .and_where(
            Expr::col(("a", "route"))
                .eq("/rpc/accounting_customer_claims")
                .or(Expr::col(("a", "route"))
                    .is_in([
                        "/rpc/company_invoice_intake_candidates",
                        "/rpc/company_invoice_intake_candidates_page",
                    ])
                    .and(Expr::col(("l", "organisation_id")).equals(("a", "org"))))
                .or(selected.and(selection_routes)),
        )
        .take()
}

pub(super) fn receivable_releases() -> SelectStatement {
    Query::select()
        .columns([("d", "source_claim_id"), ("d", "released_gross")])
        .from_as(("private", "emergency_assignment_days"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("private", "receivable_ledger"),
            "l",
            Expr::col(("l", "claim_id")).equals(("d", "source_claim_id")),
        )
        .take()
}
