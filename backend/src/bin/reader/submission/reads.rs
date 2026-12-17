//! Typed submission actor, evidence, and previous invoice projections.
use crate::commands::{path, setting_uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

pub(super) fn submission_actor() -> SelectStatement {
    Query::select()
        .column(("a", "id"))
        .expr_as(path(), "path")
        .expr_as(setting_uuid("luminovia.submission_client"), "client")
        .expr_as(setting_uuid("luminovia.submission_version"), "version_id")
        .expr_as(setting_uuid("luminovia.submission_approval"), "approval")
        .from_as(("private", "case_actor"), "a")
        .and_where(Expr::col(("a", "lecturer")))
        .and_where(path().is_in([
            "/rpc/submit_invoice",
            "/rpc/submit_exception_invoice",
            "/rpc/submit_invoice_series_entry",
        ]))
        .take()
}

pub(super) fn submission_evidence() -> SelectStatement {
    let customer_invoice = Expr::exists(
        one("private", "accounting_customer_invoices", "x")
            .and_where(Expr::col(("x", "document_version_id")).equals(("v", "id")))
            .take(),
    );
    let customer_credit = Expr::exists(
        one("private", "accounting_customer_credit_notes", "x")
            .and_where(Expr::col(("x", "document_version_id")).equals(("v", "id")))
            .take(),
    );
    Query::select()
        .expr_as(customer_invoice, "customer_invoice")
        .expr_as(customer_credit, "customer_credit")
        .expr_as(Expr::col(("i", "status")), "intake_status")
        .from_as(("private", "submission_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("a", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "owner_id")).equals(("a", "id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "company_invoice_intakes"),
            "i",
            Expr::col(("i", "document_version_id")).equals(("v", "id")),
        )
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("invoice"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("v", "sha256")).is_not_null())
        .take()
}

pub(super) fn submission_previous() -> SelectStatement {
    Query::select()
        .columns([
            ("i", "id"),
            ("i", "number"),
            ("i", "issued_on"),
            ("i", "due_on"),
            ("i", "document_version_id"),
            ("i", "series_approval_id"),
            ("i", "exception_approval_id"),
        ])
        .from_as(("private", "submission_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "invoices"),
            "i",
            Expr::col(("i", "user_id"))
                .equals(("a", "id"))
                .and(Expr::col(("i", "client_id")).equals(("a", "client"))),
        )
        .take()
}

pub(super) fn submission_items() -> SelectStatement {
    Query::select()
        .column(("x", "claim_id"))
        .from_as(("private", "submission_previous"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "invoice_items"),
            "x",
            Expr::col(("x", "invoice_id")).equals(("p", "id")),
        )
        .take()
}

#[test]
fn submission_reads_keep_the_request_pins_and_document_fences() {
    use sea_query::PostgresQueryBuilder;
    let actor = submission_actor().to_string(PostgresQueryBuilder);
    let evidence = submission_evidence().to_string(PostgresQueryBuilder);
    let previous = submission_previous().to_string(PostgresQueryBuilder);
    let items = submission_items().to_string(PostgresQueryBuilder);
    for setting in [
        "submission_client",
        "submission_version",
        "submission_approval",
    ] {
        assert!(actor.contains(setting));
    }
    for path in [
        "submit_invoice",
        "submit_exception_invoice",
        "submit_invoice_series_entry",
    ] {
        assert!(actor.contains(path));
    }
    for fence in [
        "document_versions",
        "documents",
        "personal",
        "application/pdf",
        "sha256",
    ] {
        assert!(evidence.contains(fence), "missing evidence fence {fence}");
    }
    assert!(evidence.contains("customer_invoice") && evidence.contains("customer_credit"));
    assert!(evidence.contains(r#""i"."status" AS "intake_status""#));
    assert!(previous.contains("series_approval_id") && previous.contains("exception_approval_id"));
    assert!(items.contains("invoice_items") && items.contains("claim_id"));
}
