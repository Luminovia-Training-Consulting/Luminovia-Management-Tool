//! Published job and money projections for the analytics reader.
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn analytics_jobs_v2() -> SelectStatement {
    Query::select()
        .columns([("j", "id"), ("j", "capacity"), ("j", "claim_deadline")])
        .expr_as(
            Func::cust("coalesce")
                .arg(Expr::col(("r", "organisation_id")))
                .arg(Expr::col(("f", "organisation_id")))
                .arg(Expr::col(("req", "organisation_id"))),
            "organisation_id",
        )
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::CrossJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::val(true),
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
            "f",
            Expr::col(("f", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "client_course_requests"),
            "req",
            Expr::col(("req", "job_id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("j", "status")).eq("published"))
        .and_where(Expr::col(("a", "jobs")))
        .take()
}
pub(super) fn analytics_job_times() -> SelectStatement {
    Query::select()
        .columns([("s", "job_id"), ("s", "starts_at")])
        .from_as(("public", "job_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "analytics_jobs_v2"),
            "j",
            Expr::col(("j", "id")).equals(("s", "job_id")),
        )
        .take()
}
pub(super) fn analytics_taken() -> SelectStatement {
    Query::select()
        .column(("c", "job_id"))
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::CrossJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("a", "jobs")))
        .take()
}
pub(super) fn analytics_payments() -> SelectStatement {
    Query::select()
        .columns([
            ("i", "user_id"),
            ("p", "currency"),
            ("p", "paid_at"),
            ("p", "amount"),
        ])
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
                .or(Expr::col(("a", "personal"))
                    .and(Expr::col(("i", "user_id")).equals(("a", "id")))),
        )
        .take()
}
pub(super) fn analytics_repayments() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "lecturer_id"),
            ("x", "currency"),
            ("r", "received_on"),
            ("r", "amount"),
        ])
        .from_as(("private", "invoice_series_repayments"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "invoice_series_corrections"),
            "x",
            Expr::col(("x", "id")).equals(("r", "correction_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("x", "claim_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("r", "voided_at")).is_null())
        .and_where(Expr::col(("a", "finance")).or(
            Expr::col(("a", "personal")).and(Expr::col(("c", "lecturer_id")).equals(("a", "id"))),
        ))
        .take()
}
pub(super) fn analytics_receipts() -> SelectStatement {
    customer_adjustments("accounting_customer_payments", "paid_at", false)
}
pub(super) fn analytics_refunds() -> SelectStatement {
    customer_adjustments("accounting_customer_refunds", "refunded_at", true)
}
fn customer_adjustments(table: &'static str, date: &'static str, refund: bool) -> SelectStatement {
    let mut q = Query::select();
    q.columns([("i", "organisation_id"), ("i", "currency"), ("p", date)]);
    if refund {
        q.column(("p", "created_at"));
    }
    q.columns([("p", "amount"), ("p", "reverses_id")])
        .from_as(("private", table), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "accounting_customer_invoices"),
            "i",
            Expr::col(("i", "id")).equals(("p", "invoice_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "dashboard_memberships"),
            "m",
            Expr::col(("m", "organisation_id")).equals(("i", "organisation_id")),
        )
        .and_where(
            Expr::col(("a", "finance"))
                .or(Expr::col(("a", "jobs")))
                .and(Expr::col(("a", "gross")))
                .or(Expr::col(("m", "organisation_id")).is_not_null()),
        )
        .take()
}
