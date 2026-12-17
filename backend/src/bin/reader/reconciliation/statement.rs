use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn accepted_total(alias: &'static str) -> Expr {
    Expr::col((alias, "accepted")).binary(PgBinOper::CastJsonField, "total_amount")
}
pub(super) fn statement_invoices() -> SelectStatement {
    Query::select()
        .columns([
            ("i", "id"),
            ("i", "number"),
            ("i", "status"),
            ("i", "total_amount"),
            ("i", "created_at"),
            ("i", "due_on"),
            ("i", "series_approval_id"),
            ("i", "exception_approval_id"),
            ("t", "claim_id"),
            ("t", "interim"),
        ])
        .expr_as(Expr::col(("c", "total_amount")), "base_amount")
        .expr_as(accepted_total("a"), "amended")
        .columns([("series", "kind"), ("series", "gross_amount")])
        .from_as(("public", "invoice_items"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("public", "invoices"),
            "i",
            Expr::col(("i", "id")).equals(("t", "invoice_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("t", "claim_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "assignment_amendments"),
            "a",
            Expr::col(("a", "id")).equals(("t", "amendment_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "invoice_series_approvals"),
            "series",
            Expr::col(("series", "id")).equals(("i", "series_approval_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "analytics_actor"),
            "actor",
            Expr::val(true),
        )
        .and_where(Expr::col(("t", "active")).eq(true))
        .and_where(
            Expr::col(("actor", "finance"))
                .eq(true)
                .or(Expr::col(("actor", "personal"))
                    .eq(true)
                    .and(Expr::col(("i", "user_id")).equals(("actor", "id")))
                    .and(Expr::col(("c", "lecturer_id")).equals(("actor", "id")))),
        )
        .take()
}
pub(super) fn statement_payments() -> SelectStatement {
    Query::select()
        .columns([("p", "invoice_id"), ("p", "amount")])
        .from_as(("public", "payment_records"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "invoices"),
            "i",
            Expr::col(("i", "id")).equals(("p", "invoice_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("p", "voided_at")).is_null())
        .and_where(
            Expr::col(("a", "finance"))
                .eq(true)
                .or(Expr::col(("a", "personal"))
                    .eq(true)
                    .and(Expr::col(("i", "user_id")).equals(("a", "id")))),
        )
        .take()
}
pub(super) fn statement_time() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "claim_id"),
            ("t", "lecturer_id"),
            ("t", "starts_at"),
            ("t", "ends_at"),
            ("t", "break_minutes"),
        ])
        .from_as(("private", "teaching_timesheets"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "id")).equals(("t", "session_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("t", "state")).eq("approved"))
        .and_where(
            Expr::col(("a", "finance"))
                .eq(true)
                .or(Expr::col(("a", "personal"))
                    .eq(true)
                    .and(Expr::col(("t", "lecturer_id")).equals(("a", "id")))),
        )
        .take()
}
pub(super) fn statement_reservations() -> SelectStatement {
    Query::select()
        .column(("r", "claim_id"))
        .from_as(("private", "invoice_series_approvals"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("r", "claim_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("r", "revoked_at")).is_null())
        .and_where(
            Expr::col(("a", "finance"))
                .eq(true)
                .or(Expr::col(("a", "personal"))
                    .eq(true)
                    .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))),
        )
        .take()
}
pub(super) fn reconcile_base() -> SelectStatement {
    let gross = Expr::col(("a", "gross"));
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "currency"),
            ("c", "status"),
            ("c", "total_amount"),
            ("c", "created_at"),
            ("c", "job_id"),
            ("j", "title"),
            ("j", "customer_name"),
            ("p", "display_name"),
            ("ledger", "gross_total_amount"),
        ])
        .expr_as(Expr::col(("approval", "amount")), "compensation")
        .expr(gross.clone())
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::col(("a", "finance")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "claim_revenue_ledger"),
            "ledger",
            Expr::col(("ledger", "claim_id"))
                .equals(("c", "id"))
                .and(gross),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "invoice_exception_approvals"),
            "approval",
            Expr::col(("approval", "claim_id"))
                .equals(("c", "id"))
                .and(Expr::col(("approval", "revoked_at")).is_null())
                .and(Expr::col(("approval", "currency")).equals(("c", "currency"))),
        )
        .take()
}
pub(super) fn reconcile_versions() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("m", "version")])
        .from_as(("private", "reconcile_base"), "c")
        .join_as(
            JoinType::LeftJoin,
            ("private", "assignment_amendments"),
            "m",
            Expr::col(("m", "claim_id")).equals(("c", "id")),
        )
        .take()
}
pub(super) fn reconcile_prices() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("p", "created_at"), ("p", "amendment_id")])
        .from_as(("private", "reconcile_base"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assignment_financial_amendments"),
            "p",
            Expr::col(("p", "claim_id"))
                .equals(("c", "id"))
                .and(Expr::col(("c", "gross")).eq(true)),
        )
        .take()
}
pub(super) fn reconcile_terms() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("m", "version")])
        .expr_as(accepted_total("m"), "revised")
        .from_as(("private", "reconcile_base"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assignment_amendments"),
            "m",
            Expr::col(("m", "claim_id")).equals(("c", "id")),
        )
        .take()
}
pub(super) fn reconcile_gross() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("p", "amendment_id"),
            ("p", "gross_total_amount"),
        ])
        .from_as(("private", "reconcile_base"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assignment_financial_amendments"),
            "p",
            Expr::col(("p", "claim_id"))
                .equals(("c", "id"))
                .and(Expr::col(("c", "gross")).eq(true)),
        )
        .take()
}
