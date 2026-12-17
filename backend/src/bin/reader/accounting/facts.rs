use sea_query::{
    Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

fn gross() -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column("gross")
                .from(("private", "analytics_actor"))
                .take()
                .into(),
        ),
    )
}
fn finance() -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column("finance")
                .from(("private", "analytics_actor"))
                .take()
                .into(),
        ),
    )
}
pub(super) fn register_candidates() -> SelectStatement {
    let item = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "accounting_customer_items"), "x")
        .and_where(Expr::col(("x", "claim_id")).equals(("l", "claim_id")))
        .take();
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
        .and_where(gross())
        .and_where(Expr::not(Expr::exists(item)))
        .take()
}
pub(super) fn register_staffing() -> SelectStatement {
    Query::select()
        .columns([
            ("l", "claim_id"),
            ("l", "job_id"),
            ("l", "accepted_at"),
            ("c", "status"),
        ])
        .expr_as(Expr::col(("x", "claim_id")), "billed")
        .from_as(("private", "claim_revenue_ledger"), "l")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("l", "claim_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "accounting_customer_items"),
            "x",
            Expr::col(("x", "claim_id")).equals(("l", "claim_id")),
        )
        .and_where(gross())
        .take()
}
pub(super) fn register_staffing_sessions() -> SelectStatement {
    Query::select()
        .columns(["claim_id", "starts_at", "released_at"])
        .from(("public", "assignment_sessions"))
        .and_where(gross())
        .take()
}
pub(super) fn register_released() -> SelectStatement {
    Query::select()
        .columns(["source_claim_id", "released_gross"])
        .from(("private", "emergency_assignment_days"))
        .and_where(gross())
        .take()
}
pub(super) fn journal_credits() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "reverses_id"),
            ("c", "invoice_id"),
            ("c", "created_at"),
            ("n", "currency"),
            ("n", "amount"),
            ("n", "reference"),
        ])
        .from_as(("private", "accounting_customer_credit_applications"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "accounting_customer_credit_notes"),
            "n",
            Expr::col(("n", "id")).equals(("c", "credit_note_id")),
        )
        .and_where(gross())
        .take()
}
pub(super) fn journal_refunds() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "invoice_id"),
            ("r", "reverses_id"),
            ("r", "refunded_at"),
            ("r", "created_at"),
            ("i", "currency"),
            ("r", "amount"),
            ("r", "reference"),
        ])
        .expr_as(Expr::col(("previous", "reference")), "original_reference")
        .from_as(("private", "accounting_customer_refunds"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "accounting_customer_invoices"),
            "i",
            Expr::col(("i", "id")).equals(("r", "invoice_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "accounting_customer_refunds"),
            "previous",
            Expr::col(("previous", "id"))
                .equals(("r", "reverses_id"))
                .and(Expr::col(("previous", "invoice_id")).equals(("r", "invoice_id"))),
        )
        .and_where(gross())
        .take()
}
pub(super) fn journal_repayments() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "correction_id"),
            ("r", "received_on"),
            ("r", "recorded_at"),
            ("r", "voided_at"),
            ("c", "currency"),
            ("r", "amount"),
            ("r", "reference"),
        ])
        .from_as(("private", "invoice_series_repayments"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "invoice_series_corrections"),
            "c",
            Expr::col(("c", "id")).equals(("r", "correction_id")),
        )
        .and_where(finance())
        .take()
}
pub(super) fn journal_expenses() -> SelectStatement {
    Query::select()
        .columns([
            ("e", "id"),
            ("e", "claim_id"),
            ("e", "paid_on"),
            ("e", "currency"),
            ("e", "approved_amount"),
            ("e", "payment_reference"),
            ("c", "recorded_at"),
        ])
        .from_as(("private", "lecturer_expenses"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lecturer_expense_commands"),
            "c",
            Expr::col(("c", "expense_id")).equals(("e", "id")).and(
                Expr::col(("c", "command"))
                    .binary(PgBinOper::CastJsonField, 0)
                    .eq("reimburse"),
            ),
        )
        .and_where(finance())
        .and_where(Expr::col(("e", "state")).eq("reimbursed"))
        .take()
}
