//! Company invoice intake and linked claim projections.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn receivable_replacements() -> SelectStatement {
    Query::select()
        .column(("l", "claim_id"))
        .expr_as(Expr::col(("b", "claim_id")), "other")
        .expr_as(Expr::col(("l", "accepted_at")), "first_at")
        .expr_as(Expr::col(("b", "accepted_at")), "second_at")
        .expr_as(Expr::col(("s", "claim_id")), "source")
        .columns([("s", "starts_at"), ("s", "released_at")])
        .from_as(("private", "receivable_ledger"), "l")
        .join_as(
            JoinType::InnerJoin,
            ("private", "claim_revenue_ledger"),
            "b",
            Expr::col(("b", "job_id"))
                .equals(("l", "job_id"))
                .and(Expr::col(("l", "claim_id")).ne(Expr::col(("b", "claim_id")))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id"))
                .is_in([Expr::col(("l", "claim_id")), Expr::col(("b", "claim_id"))])
                .and(Expr::col(("c", "status")).eq("cancelled")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "receivable_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("l", "capacity")).eq(1))
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "accounting_customer_items"), "i")
                    .and_where(Expr::col(("i", "claim_id")).equals(("b", "claim_id")))
                    .take(),
            )
            .or(Expr::col(("a", "route"))
                .is_in([
                    "/rpc/register_customer_invoice",
                    "/rpc/submit_company_invoice_intake",
                    "/rpc/review_company_invoice_intake",
                ])
                .and(
                    Expr::col(("b", "claim_id")).eq(sea_query::extension::postgres::PgFunc::any(
                        Expr::col(("a", "selected")),
                    )),
                )),
        )
        .take()
}

pub(super) fn receivable_intakes() -> SelectStatement {
    let route = Expr::col(("a", "route"));
    Query::select()
        .columns([("i", "id"), ("i", "organisation_id")])
        .expr_as(Expr::col(("o", "name")), "organisation_name")
        .columns([
            ("i", "number"),
            ("i", "issued_on"),
            ("i", "due_on"),
            ("i", "currency"),
        ])
        .expr_as(
            Expr::col(("i", "total_amount")).cast_as("text"),
            "total_amount",
        )
        .expr_as(
            Expr::col(("i", "accepted_amount")).cast_as("text"),
            "accepted_amount",
        )
        .columns([
            ("i", "difference_reason"),
            ("i", "review_reason"),
            ("i", "document_id"),
            ("i", "document_version_id"),
        ])
        .expr_as(Expr::col(("v", "original_name")), "pdf_name")
        .columns([
            ("i", "status"),
            ("i", "version"),
            ("i", "submitted_at"),
            ("i", "reviewed_at"),
            ("i", "invoice_id"),
        ])
        .from_as(("private", "company_invoice_intakes"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("i", "organisation_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("i", "document_version_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "receivable_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("i", "status")).ne("approving"))
        .and_where(
            route
                .clone()
                .eq("/rpc/company_invoice_intakes")
                .and(
                    Expr::col(("a", "org"))
                        .equals(("i", "organisation_id"))
                        .or(Expr::col(("a", "org"))
                            .is_null()
                            .and(Expr::col(("a", "reviewer")))),
                )
                .or(route
                    .clone()
                    .eq("/rpc/submit_company_invoice_intake")
                    .and(Expr::col(("i", "submitted_by")).equals(("a", "id")))
                    .and(Expr::col(("i", "organisation_id")).equals(("a", "org"))))
                .or(route
                    .eq("/rpc/review_company_invoice_intake")
                    .and(Expr::col(("i", "id")).equals(("a", "key")))),
        )
        .take()
}

pub(super) fn receivable_pending() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "intake_id"),
            ("r", "claim_id"),
            ("l", "job_id"),
            ("j", "title"),
        ])
        .expr_as(
            Expr::col(("l", "gross_total_amount")).cast_as("text"),
            "accepted_charge",
        )
        .from_as(("private", "receivable_intakes"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_invoice_intake_claims"),
            "r",
            Expr::col(("r", "intake_id")).equals(("i", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            Expr::col(("l", "claim_id")).equals(("r", "claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("l", "job_id")),
        )
        .and_where(Expr::col(("i", "status")).eq("pending"))
        .take()
}

pub(super) fn receivable_approved() -> SelectStatement {
    Query::select()
        .columns([("i", "id"), ("x", "claim_references")])
        .from_as(("private", "receivable_intakes"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("private", "accounting_customer_invoices"),
            "x",
            Expr::col(("x", "id")).equals(("i", "invoice_id")),
        )
        .and_where(Expr::col(("i", "status")).eq("approved"))
        .take()
}
