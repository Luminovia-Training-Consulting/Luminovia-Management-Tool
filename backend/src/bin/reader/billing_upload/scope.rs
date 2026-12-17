use crate::commands::{setting, setting_uuid};
use crate::worker_login::worker_session;
use sea_query::JoinType::{CrossJoin, InnerJoin};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

pub(super) fn statement(login: &str) -> SelectStatement {
    let digest = setting("luminovia.billing_sha256");
    let nullable = |value: Expr| Func::cust("nullif").arg(value).arg("");
    let receipt = Query::select()
        .expr(1)
        .from_as(("private", "expense_receipt_reservations"), "r")
        .and_where(Expr::col(("r", "version_id")).equals(("v", "id")))
        .and_where(Expr::col(("r", "owner_id")).equals(("v", "uploaded_by")))
        .and_where(Expr::col(("r", "expected_sha256")).eq(digest.clone()))
        .take();
    let invoice = Expr::col(("d", "kind"))
        .eq("invoice")
        .and(Expr::col(("v", "mime_type")).eq("application/pdf"));
    let expense = Expr::col(("d", "kind"))
        .eq("expense_receipt")
        .and(Expr::col(("d", "owner_id")).equals(("v", "uploaded_by")))
        .and(Expr::exists(receipt));
    Query::select()
        .expr_as(Expr::col(("d", "id")), "document_id")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .expr_as(Expr::col(("v", "uploaded_by")), "actor")
        .columns([("d", "owner_id"), ("d", "kind")])
        .expr_as(Expr::col(("l", "id")), "lease_id")
        .expr_as(nullable(digest), "digest")
        .expr_as(nullable(setting("luminovia.billing_scanner")), "scanner")
        .from_as(("private", "installation_identity"), "i")
        .join_as(CrossJoin, ("public", "documents"), "d", Expr::val(true))
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "document_id")).equals(("d", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "deletion_upload_leases"),
            "l",
            Expr::col(("l", "document_id"))
                .equals(("d", "id"))
                .and(Expr::col(("l", "version_id")).equals(("v", "id"))),
        )
        .and_where(worker_session(login))
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::col(("i", "edition")).eq("internal"))
        .and_where(
            Expr::col(("i", "installation_id")).eq(setting_uuid("luminovia.billing_installation")),
        )
        .and_where(Expr::col(("v", "uploaded_by")).eq(setting_uuid("luminovia.billing_actor")))
        .and_where(Expr::col(("d", "id")).eq(setting_uuid("luminovia.billing_document")))
        .and_where(Expr::col(("v", "id")).eq(setting_uuid("luminovia.billing_version")))
        .and_where(Expr::col(("l", "id")).eq(setting_uuid("luminovia.billing_lease")))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq(setting("luminovia.billing_kind")))
        .and_where(invoice.or(expense))
        .take()
}
