use crate::commands::scalar_field;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

fn payment_records() -> SelectStatement {
    Query::select()
        .columns([("e", "id"), ("p", "amount"), ("p", "currency")])
        .from_as(("private", "oversight_activity"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("public", "payment_records"),
            "p",
            Expr::col(("p", "id")).equals(("e", "resource_id")),
        )
        .and_where(
            Expr::col(("e", "action"))
                .is_in(["invoice.payment_recorded", "invoice.payment_voided"]),
        )
        .and_where(scalar_field("oversight_actor", "finance"))
        .take()
}

fn series_repayments() -> SelectStatement {
    Query::select()
        .columns([("e", "id"), ("r", "amount"), ("c", "currency")])
        .from_as(("private", "oversight_activity"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "invoice_series_repayments"),
            "r",
            Expr::col(("r", "id")).equals(("e", "resource_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "invoice_series_corrections"),
            "c",
            Expr::col(("c", "id")).equals(("r", "correction_id")),
        )
        .and_where(Expr::col(("e", "action")).is_in([
            "invoice.series_repayment_recorded",
            "invoice.series_repayment_voided",
        ]))
        .and_where(scalar_field("oversight_actor", "finance"))
        .take()
}

fn customer_payments() -> SelectStatement {
    Query::select()
        .columns([("e", "id"), ("p", "amount"), ("i", "currency")])
        .from_as(("private", "oversight_activity"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "accounting_customer_payments"),
            "p",
            Expr::col(("p", "id")).equals(("e", "resource_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "accounting_customer_invoices"),
            "i",
            Expr::col(("i", "id")).equals(("p", "invoice_id")),
        )
        .and_where(Expr::col(("e", "action")).is_in([
            "accounting.customer_payment_recorded",
            "accounting.customer_payment_reversed",
        ]))
        .and_where(scalar_field("oversight_actor", "gross"))
        .take()
}

fn customer_refunds() -> SelectStatement {
    Query::select()
        .columns([("e", "id"), ("r", "amount"), ("i", "currency")])
        .from_as(("private", "oversight_activity"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "accounting_customer_refunds"),
            "r",
            Expr::col(("r", "id")).equals(("e", "resource_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "accounting_customer_invoices"),
            "i",
            Expr::col(("i", "id")).equals(("r", "invoice_id")),
        )
        .and_where(Expr::col(("e", "action")).is_in([
            "accounting.customer_refund_recorded",
            "accounting.customer_refund_reversed",
        ]))
        .and_where(scalar_field("oversight_actor", "gross"))
        .take()
}

pub(super) fn oversight_payments() -> SelectStatement {
    payment_records()
        .union(UnionType::All, series_repayments())
        .union(UnionType::All, customer_payments())
        .union(UnionType::All, customer_refunds())
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn oversight_payment_union_keeps_finance_and_gross_split() {
        let sql = oversight_payments().to_string(PostgresQueryBuilder);
        assert_eq!(sql.matches("UNION ALL").count(), 3);
        assert_eq!(sql.matches("oversight_actor").count(), 4);
        for action in [
            "invoice.payment_recorded",
            "invoice.payment_voided",
            "invoice.series_repayment_recorded",
            "invoice.series_repayment_voided",
            "accounting.customer_payment_recorded",
            "accounting.customer_payment_reversed",
            "accounting.customer_refund_recorded",
            "accounting.customer_refund_reversed",
        ] {
            assert!(sql.contains(action), "missing {action}");
        }
        assert!(sql.contains("finance") && sql.contains("gross"));
    }
}
