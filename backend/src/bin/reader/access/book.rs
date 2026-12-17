//! Typed direct finance invoice and payment projections.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

use super::manage;

pub(super) fn book_invoices() -> SelectStatement {
    Query::select()
        .columns([
            ("i", "id"),
            ("i", "user_id"),
            ("i", "number"),
            ("i", "status"),
            ("i", "currency"),
            ("i", "issued_on"),
            ("i", "due_on"),
            ("i", "created_at"),
            ("i", "note"),
            ("i", "labels"),
            ("i", "total_amount"),
            ("i", "document_version_id"),
            ("p", "display_name"),
        ])
        .from_as(("public", "invoices"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("i", "user_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_identity"),
            "a",
            Expr::col(("a", "operational")),
        )
        .and_where(Expr::col(("i", "user_id")).equals(("a", "id")).or(manage()))
        .take()
}

pub(super) fn book_items() -> SelectStatement {
    Query::select()
        .columns([("x", "invoice_id"), ("x", "claim_id")])
        .from_as(("public", "invoice_items"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("private", "book_invoices"),
            "i",
            Expr::col(("i", "id")).equals(("x", "invoice_id")),
        )
        .take()
}

pub(super) fn book_receipts() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "id"),
            ("p", "invoice_id"),
            ("p", "amount"),
            ("p", "currency"),
            ("p", "paid_at"),
            ("p", "reference"),
            ("p", "created_at"),
            ("p", "voided_at"),
            ("p", "void_reason"),
        ])
        .from_as(("public", "payment_records"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "book_invoices"),
            "i",
            Expr::col(("i", "id")).equals(("p", "invoice_id")),
        )
        .take()
}

pub(super) fn invoice_payment_recorders() -> SelectStatement {
    let operational = crate::commands::scalar_field("reader_identity", "operational");
    Query::select()
        .expr_as(Expr::col(("r", "id")), "payment_id")
        .column(("p", "display_name"))
        .from_as(("public", "payment_records"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("r", "recorded_by")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "invoices"),
            "i",
            Expr::col(("i", "id")).equals(("r", "invoice_id")),
        )
        .and_where(operational)
        .and_where(
            Expr::col(("i", "user_id"))
                .eq(crate::commands::uid())
                .or(manage()),
        )
        .take()
}

#[test]
fn book_views_keep_invoice_ownership_and_payment_recorder_gates() {
    use sea_query::PostgresQueryBuilder;
    let invoices = book_invoices().to_string(PostgresQueryBuilder);
    let items = book_items().to_string(PostgresQueryBuilder);
    let receipts = book_receipts().to_string(PostgresQueryBuilder);
    let recorders = invoice_payment_recorders().to_string(PostgresQueryBuilder);
    for field in [
        "number",
        "status",
        "total_amount",
        "document_version_id",
        "display_name",
    ] {
        assert!(invoices.contains(field), "missing invoice field {field}");
    }
    assert!(invoices.contains("finance.manage"));
    assert!(items.contains("book_invoices") && items.contains("claim_id"));
    assert!(receipts.contains("payment_records") && receipts.contains("void_reason"));
    assert!(recorders.contains("recorded_by") && recorders.contains("payment_id"));
    assert!(recorders.contains("finance.manage") && recorders.contains("auth.uid"));
}
