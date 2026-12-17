//! Guards shared by file metadata and download projections. All callers bind
//! document_versions as v, documents as d, and chat messages as m.
use luminovia_backend::file_verification::{
    ACADEMY_FORMAT, FILE_VALIDATION_RECEIPT, SCANNER_PREFIX,
};
use sea_query::{Expr, ExprTrait, Func, Query, extension::postgres::PgBinOper};

const CUSTOMER_EDITIONS: [&str; 2] = ["customer-managed", "customer-self-hosted"];

pub(super) fn current() -> Expr {
    Expr::col(("v", "scanner_version"))
        .like(format!("{SCANNER_PREFIX}%"))
        .or(Expr::col(("v", "scanner_version")).eq(FILE_VALIDATION_RECEIPT))
}

fn with_customer_access(customer: Expr) -> Expr {
    current().or(Expr::col(("v", "scanner_version"))
        .eq(ACADEMY_FORMAT)
        .and(customer))
}

pub(super) fn accepted(edition: Expr) -> Expr {
    with_customer_access(edition.is_in(CUSTOMER_EDITIONS))
}

// Discussion metadata carries the internal flag but not the edition.
pub(super) fn installed() -> Expr {
    with_customer_access(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_installation"))
            .and_where(Expr::col("edition").is_in(CUSTOMER_EDITIONS))
            .take(),
    ))
}

/// Personal learning materials must not expose support or billing documents.
pub(super) fn outside_support_and_billing() -> Expr {
    let linked = |table: &'static str| {
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", table), "x")
            .and_where(Expr::col(("x", "document_id")).equals(("d", "id")))
            .take()
    };
    let pending = linked("company_invoice_intakes")
        .and_where(Expr::col(("x", "status")).eq("pending"))
        .take();
    Expr::exists(pending)
        .not()
        .and(Expr::exists(linked("support_attachments")).not())
        .and(Expr::exists(linked("accounting_customer_invoices")).not())
        .and(Expr::exists(linked("accounting_customer_credit_notes")).not())
}

pub(super) fn unfenced() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "learning_file_fences"), "file_fence")
            .and_where(Expr::col(("file_fence", "id")).equals(("d", "id")))
            .take(),
    )
    .not()
}

pub(super) fn chat_attachment(internal: Expr, run: Expr, receipt: Expr) -> Expr {
    let intake = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "academy_course_material_intake"), "x")
        .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
        .and_where(Expr::col(("x", "purpose")).eq("course_chat"))
        .and_where(Expr::col(("x", "room_id")).equals(("m", "room_id")))
        .and_where(Expr::col(("x", "run_id")).eq(run))
        .and_where(Expr::col(("x", "expected_sha256")).equals(("v", "sha256")))
        .take();
    let external = Expr::col(("v", "sha256"))
        .binary(PgBinOper::Regex, "^[0-9a-f]{64}$")
        .and(receipt)
        .and(Expr::col(("d", "uploaded_by")).equals(("m", "sender_id")))
        .and(Expr::col(("d", "owner_id")).equals(("m", "sender_id")))
        .and(Expr::col(("v", "uploaded_by")).equals(("m", "sender_id")))
        .and(Expr::exists(intake));
    Expr::col(("d", "deleted_at"))
        .is_null()
        .and(Expr::col(("d", "scope")).eq("room"))
        .and(Expr::col(("d", "kind")).eq("chat"))
        .and(Expr::col(("d", "message_only")))
        .and(Expr::col(("d", "status")).eq("clean"))
        .and(Expr::col(("v", "version")).eq(1))
        .and(Expr::col(("v", "status")).eq("clean"))
        .and(Expr::col(("v", "sha256")).is_not_null())
        .and(unfenced())
        .and(internal.or(external))
}

/// Include the entire resource scope when a pending deletion contains a resource entry.
pub(super) fn material_deletion<const N: usize>(
    targets: [(&'static str, &'static str); N],
) -> Expr {
    let course_resources = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_function(
                Func::cust("pg_catalog.jsonb_array_elements").arg(Expr::col(("op", "scope"))),
                "e",
            )
            .and_where(
                Expr::col("e")
                    .binary(PgBinOper::CastJsonField, "table")
                    .eq("private.course_resources"),
            )
            .take(),
    );
    let related_target = Expr::col(("op", "target_id")).is_in(targets.map(Expr::col));
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_operations"), "op")
            .and_where(Expr::col(("op", "status")).ne("completed"))
            .and_where(related_target.or(course_resources))
            .take(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ProjectionRows, access_files, attendance, coursework, discussions, files_admin,
        learning_scan, pathways,
    };

    #[test]
    fn protected_projections_use_typed_receipts_with_the_right_edition_scope() {
        for (group, name) in [
            (access_files::PROJECTIONS, "access_file_chat"),
            (access_files::PROJECTIONS, "access_file_portfolio"),
            (access_files::PROJECTIONS, "access_file_scan"),
            (attendance::PROJECTIONS, "att_evidence"),
            (coursework::PROJECTIONS, "coursework_attachments"),
            (discussions::PROJECTIONS, "discussion_files"),
            (discussions::PROJECTIONS, "discussion_upload"),
            (files_admin::PROJECTIONS, "filing_evidence"),
            (learning_scan::PROJECTIONS, "scan_contract"),
            (pathways::PROJECTIONS, "paths_files"),
        ] {
            let view = group.iter().find(|view| view.name == name).unwrap();
            assert!(matches!(view.source, ProjectionRows::Built(_)), "{name}");
            let query = view.rows();
            for receipt in [SCANNER_PREFIX, FILE_VALIDATION_RECEIPT] {
                assert!(query.contains(receipt), "{name} missing {receipt}");
            }
            for marker in [ACADEMY_FORMAT, CUSTOMER_EDITIONS[0], CUSTOMER_EDITIONS[1]] {
                assert_eq!(
                    query.contains(marker),
                    name != "scan_contract",
                    "{name} scope for {marker}"
                );
            }
            let fence = if matches!(name, "paths_files" | "att_evidence") {
                "deletion_operations"
            } else {
                "learning_file_fences"
            };
            assert!(query.contains(fence), "{name} missing {fence}");
        }
    }
}
