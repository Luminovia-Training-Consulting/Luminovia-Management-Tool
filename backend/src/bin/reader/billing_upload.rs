//! No scanner verdicts or status changes are exposed to user requests.
use super::{
    Projection,
    commands::{Commands, path, setting_uuid, uid},
};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};
#[path = "billing_upload/service.rs"]
mod service;
pub(super) use service::service_views;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("billing_upload_invoice", invoice()),
    built_view!("billing_upload_expense", expense()),
    built_view!("billing_upload_status", status()),
];

const STATUS: &str = "/rpc/expense_receipt_upload_status";
const RESERVE: &str = "/rpc/reserve_expense_receipt";
const FIELDS: [&str; 12] = [
    "id",
    "scope",
    "kind",
    "owner_id",
    "uploaded_by",
    "room_id",
    "job_id",
    "original_name",
    "mime_type",
    "size_bytes",
    "status",
    "created_at",
];

// A finance operator may upload on behalf of an invoice owner, but a receipt
// always belongs to its uploader. Both routes require the current version.
fn upload(kind: &'static str) -> SelectStatement {
    Query::select()
        .from_as(("private", "case_actor"), "a")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "uploaded_by")).equals(("a", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id"))),
        )
        .and_where(Expr::col(("d", "id")).eq(setting_uuid("luminovia.billing_document")))
        .and_where(Expr::col(("v", "id")).eq(setting_uuid("luminovia.billing_version")))
        .and_where(Expr::col(("d", "kind")).eq(kind))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(crate::file_receipts::unfenced())
        .take()
}
fn invoice() -> SelectStatement {
    upload("invoice")
        .column(("d", "id"))
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("d", "owner_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(path().eq("/rpc/can_finalize_invoice_upload"))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(crate::reader_scope::lecturer(("d", "owner_id")))
        .and_where(
            Expr::col(("d", "owner_id"))
                .equals(("a", "id"))
                .or(Expr::col(("a", "finance"))),
        )
        .take()
}
fn expense() -> SelectStatement {
    upload("expense_receipt")
        .columns(FIELDS.map(|field| ("d", field)))
        .expr_as(Expr::col(("v", "id")), "version_id")
        .expr_as(Expr::col(("v", "status")), "version_status")
        .columns([("v", "sha256"), ("v", "scanner_version")])
        .and_where(path().is_in([RESERVE, STATUS]))
        .and_where(Expr::col(("a", "lecturer")))
        .and_where(Expr::col(("d", "owner_id")).equals(("a", "id")))
        .take()
}
fn status() -> SelectStatement {
    let verified = Expr::col(("e", "version_status"))
        .eq("clean")
        .and(Expr::col(("e", "sha256")).equals(("r", "expected_sha256")))
        .and(Expr::col(("e", "scanner_version")).is_not_null());
    Query::select()
        .columns(FIELDS.map(|field| ("e", field)))
        .columns([("e", "version_id"), ("r", "expected_sha256")])
        .from_as(("private", "billing_upload_expense"), "e")
        .join_as(
            InnerJoin,
            ("private", "expense_receipt_reservations"),
            "r",
            Expr::col(("r", "version_id"))
                .equals(("e", "version_id"))
                .and(Expr::col(("r", "owner_id")).eq(uid())),
        )
        .and_where(path().eq(STATUS))
        .and_where(Expr::col(("e", "status")).ne("clean").or(verified))
        .take()
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let eligible = Query::select()
        .column("version_id")
        .from(("private", "billing_upload_expense"))
        .take();
    c.install_built(
        "billing_upload_write_",
        path().eq(RESERVE),
        &[(
            "receipt",
            "version_id,owner_id,expected_sha256",
            "private.expense_receipt_reservations",
            Expr::col("owner_id")
                .eq(uid())
                .and(Expr::col("version_id").in_subquery(eligible)),
            "select,insert",
        )],
    )
}
