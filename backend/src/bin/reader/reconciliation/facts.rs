use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn finance() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "analytics_actor"))
            .and_where(Expr::col("finance"))
            .take(),
    )
}

pub(super) fn reconcile_slots() -> SelectStatement {
    Query::select()
        .columns(["claim_id", "starts_at", "ends_at"])
        .from(("public", "assignment_sessions"))
        .and_where(finance())
        .take()
}

pub(super) fn reconcile_time() -> SelectStatement {
    Query::select()
        .column(("s", "claim_id"))
        .columns([
            ("t", "starts_at"),
            ("t", "ends_at"),
            ("t", "break_minutes"),
            ("t", "state"),
        ])
        .from_as(("private", "teaching_timesheets"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "id")).equals(("t", "session_id")),
        )
        .and_where(Expr::col(("t", "state")).is_in(["approved", "submitted"]))
        .and_where(finance())
        .take()
}

pub(super) fn reconcile_delivery() -> SelectStatement {
    Query::select()
        .column(("s", "claim_id"))
        .columns([("d", "actual_start"), ("d", "actual_end")])
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "delivery_records"),
            "r",
            Expr::col(("r", "session_id")).equals(("s", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "delivery_submissions"),
            "d",
            Expr::col(("d", "id")).equals(("r", "latest_submission_id")),
        )
        .and_where(Expr::col(("r", "status")).eq("confirmed"))
        .and_where(finance())
        .take()
}

pub(super) fn reconcile_expenses() -> SelectStatement {
    Query::select()
        .columns(["claim_id", "currency", "approved_amount", "state"])
        .from(("private", "lecturer_expenses"))
        .and_where(Expr::col("state").is_in(["approved", "reimbursed"]))
        .and_where(finance())
        .take()
}

pub(super) fn reconcile_bills() -> SelectStatement {
    Query::select()
        .columns([
            ("i", "id"),
            ("i", "number"),
            ("i", "status"),
            ("i", "total_amount"),
            ("i", "currency"),
            ("i", "created_at"),
            ("i", "exception_approval_id"),
            ("i", "series_approval_id"),
            ("t", "claim_id"),
        ])
        .expr_as(Expr::col(("c", "total_amount")), "base_amount")
        .expr_as(super::statement::accepted_total("a"), "amended")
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
        .and_where(Expr::col(("t", "active")))
        .and_where(Expr::col(("i", "status")).is_not_in(["rejected", "cancelled"]))
        .and_where(finance())
        .take()
}

pub(super) fn reconcile_payments() -> SelectStatement {
    Query::select()
        .columns(["invoice_id", "amount"])
        .from(("public", "payment_records"))
        .and_where(Expr::col("voided_at").is_null())
        .and_where(finance())
        .take()
}

pub(super) fn reconcile_customer() -> SelectStatement {
    Query::select()
        .columns([
            ("item", "claim_id"),
            ("i", "id"),
            ("i", "number"),
            ("i", "total_amount"),
            ("i", "currency"),
        ])
        .expr_as(
            Expr::val(Option::<bool>::None).cast_as("boolean"),
            "grouped",
        )
        .from_as(("private", "accounting_customer_items"), "item")
        .join_as(
            JoinType::InnerJoin,
            ("private", "settlement_invoices"),
            "i",
            Expr::col(("i", "id")).equals(("item", "invoice_id")),
        )
        .and_where(Expr::col(("i", "gross")))
        .and_where(finance())
        .take()
}
