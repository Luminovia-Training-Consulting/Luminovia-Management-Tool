use crate::commands::{path, setting_uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn approved(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, "id"))
        .equals(("i", field))
        .and(Expr::col((alias, "claim_id")).equals(("x", "claim_id")))
        .and(Expr::col((alias, "revoked_at")).is_null())
        .and(Expr::col(("c", "lecturer_id")).equals(("i", "user_id")))
}

pub(super) fn invoice_review_terms() -> SelectStatement {
    let reserved = Query::select()
        .expr(1)
        .from_as(("private", "invoice_series_approvals"), "a")
        .and_where(Expr::col(("a", "claim_id")).equals(("x", "claim_id")))
        .and_where(Expr::col(("a", "revoked_at")).is_null())
        .take();
    Query::select()
        .columns([("x", "claim_id"), ("x", "active"), ("x", "interim")])
        .expr_as(Expr::col(("c", "status")), "claim_status")
        .columns([
            ("i", "total_amount"),
            ("i", "currency"),
            ("i", "due_on"),
            ("i", "series_approval_id"),
            ("i", "exception_approval_id"),
            ("s", "kind"),
            ("s", "gross_amount"),
            ("s", "credit_amount"),
        ])
        .expr_as(Expr::col(("s", "currency")), "series_currency")
        .expr_as(Expr::col(("s", "due_on")), "series_due")
        .expr_as(Expr::col(("e", "amount")), "exception_amount")
        .expr_as(Expr::col(("e", "currency")), "exception_currency")
        .expr_as(Expr::col(("e", "due_on")), "exception_due")
        .expr_as(Expr::exists(reserved), "reserved")
        .from_as(("private", "analytics_actor"), "actor")
        .join_as(
            JoinType::CrossJoin,
            ("public", "invoices"),
            "i",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "invoice_items"),
            "x",
            Expr::col(("x", "invoice_id")).equals(("i", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("x", "claim_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "invoice_series_approvals"),
            "s",
            approved("s", "series_approval_id"),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "invoice_exception_approvals"),
            "e",
            approved("e", "exception_approval_id"),
        )
        .and_where(Expr::col(("actor", "finance")))
        .and_where(path().eq("/rpc/review_invoice"))
        .and_where(Expr::col(("i", "id")).eq(setting_uuid("luminovia.review_invoice")))
        .take()
}

#[test]
fn invoice_review_correlates_each_approval_to_the_invoice_claim_and_owner() {
    let sql = invoice_review_terms().to_string(sea_query::PostgresQueryBuilder);
    assert_eq!(sql.matches("LEFT JOIN").count(), 2);
    assert_eq!(
        sql.matches(r#""c"."lecturer_id" = "i"."user_id""#).count(),
        2
    );
    assert_eq!(sql.matches("revoked_at").count(), 3);
    assert!(sql.contains("luminovia.review_invoice"));
    assert!(sql.contains(r#""actor"."finance""#));
}
