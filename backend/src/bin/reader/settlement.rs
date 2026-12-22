//! Gross-access columns come from a privileged lateral row. In its absence
//! the outer joins return only the same masked company data as before.
use super::Projection;
mod scope {
    use sea_query::JoinType::{CrossJoin, InnerJoin, LeftJoin};
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    pub(super) fn settlement_invoices() -> SelectStatement {
        let details = Query::select()
            .columns([
                ("i", "number"),
                ("i", "document_id"),
                ("i", "document_version_id"),
            ])
            .and_where(Expr::col(("a", "gross")))
            .take();
        let member = Expr::col(("m", "organisation_id")).is_not_null();
        Query::select()
            .columns([
                ("i", "id"),
                ("i", "currency"),
                ("i", "total_amount"),
                ("i", "organisation_id"),
                ("i", "issued_on"),
                ("i", "due_on"),
            ])
            .expr_as(member.clone(), "member")
            .column(("a", "gross"))
            .columns([
                ("privileged_fields", "number"),
                ("privileged_fields", "document_id"),
                ("privileged_fields", "document_version_id"),
            ])
            .from_as(("private", "accounting_customer_invoices"), "i")
            .join_as(
                CrossJoin,
                ("private", "analytics_actor"),
                "a",
                Expr::val(true),
            )
            .join_lateral(LeftJoin, details, "privileged_fields", Expr::val(true))
            .join_as(
                LeftJoin,
                ("private", "dashboard_memberships"),
                "m",
                Expr::col(("m", "organisation_id")).equals(("i", "organisation_id")),
            )
            .and_where(Expr::col(("a", "gross")).or(member))
            .take()
    }

    pub(super) fn settlement_credits() -> SelectStatement {
        let details = Query::select()
            .columns([("c", "credit_note_id"), ("n", "reference"), ("c", "reason")])
            .and_where(Expr::col(("i", "gross")))
            .take();
        Query::select()
            .columns([
                ("c", "invoice_id"),
                ("c", "id"),
                ("c", "created_at"),
                ("c", "reverses_id"),
                ("n", "amount"),
            ])
            .columns([
                ("privileged_fields", "credit_note_id"),
                ("privileged_fields", "reference"),
                ("privileged_fields", "reason"),
            ])
            .from_as(("private", "accounting_customer_credit_applications"), "c")
            .join_as(
                InnerJoin,
                ("private", "accounting_customer_credit_notes"),
                "n",
                Expr::col(("n", "id")).equals(("c", "credit_note_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "settlement_invoices"),
                "i",
                Expr::col(("i", "id")).equals(("c", "invoice_id")),
            )
            .join_lateral(LeftJoin, details, "privileged_fields", Expr::val(true))
            .take()
    }

    pub(super) fn settlement_payments() -> SelectStatement {
        movement("accounting_customer_payments", "p", "paid_at")
    }

    pub(super) fn settlement_refunds() -> SelectStatement {
        movement("accounting_customer_refunds", "r", "refunded_at")
    }

    fn movement(
        table: &'static str,
        alias: &'static str,
        timestamp: &'static str,
    ) -> SelectStatement {
        let details = Query::select()
            .columns([(alias, "reference"), (alias, timestamp)])
            .and_where(Expr::col(("i", "gross")))
            .take();
        Query::select()
            .columns([
                (alias, "invoice_id"),
                (alias, "id"),
                (alias, "created_at"),
                (alias, "reverses_id"),
                (alias, "amount"),
            ])
            .columns([
                ("privileged_fields", "reference"),
                ("privileged_fields", timestamp),
            ])
            .from_as(("private", table), alias)
            .join_as(
                InnerJoin,
                ("private", "settlement_invoices"),
                "i",
                Expr::col(("i", "id")).equals((alias, "invoice_id")),
            )
            .join_lateral(LeftJoin, details, "privileged_fields", Expr::val(true))
            .take()
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("settlement_invoices", scope::settlement_invoices()),
    built_view!("settlement_credits", scope::settlement_credits()),
    built_view!("settlement_payments", scope::settlement_payments()),
    built_view!("settlement_refunds", scope::settlement_refunds()),
];
