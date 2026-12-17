use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn evidence_invoice_items() -> SelectStatement {
    let sessions = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "evidence_sessions"), "r")
            .and_where(Expr::col(("r", "claim_id")).equals(("x", "claim_id")))
            .and_where(Expr::col(("a", "finance")).or(Expr::col(("r", "own"))))
            .take(),
    );
    Query::select()
        .columns([("x", "claim_id")])
        .expr_as(Expr::col(("x", "invoice_id")), "id")
        .column(("x", "interim"))
        .column(("i", "created_at"))
        .from_as(("public", "invoice_items"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("public", "invoices"),
            "i",
            Expr::col(("i", "id")).equals(("x", "invoice_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "evidence_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("x", "active")))
        .and_where(sessions)
        .take()
}
