//! Strict registries take precedence over ordinary ownership. A personal
//! annotation is always joined by both document and authenticated account.
use super::{
    Projection,
    commands::{Commands, uid},
};
use crate::file_receipts;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
#[path = "files_admin/catalogue.rs"]
mod catalogue;
#[path = "files_admin/course.rs"]
mod course;
#[path = "files_admin/identity.rs"]
mod identity;
#[cfg(test)]
#[path = "files_admin/tests.rs"]
mod tests;
#[path = "files_admin/visibility.rs"]
mod visibility;
#[path = "files_admin/write.rs"]
mod write;
#[path = "files_admin/write_course.rs"]
mod write_course;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("book_documents", visibility::book_documents()),
    built_view!("filing_actor", identity::filing_actor()),
    // An admin may manage any other account. Management can only manage
    // lower roles, and lecturers cannot outrank a lecturer target.
    built_view!(
        "filing_certificate_targets",
        identity::filing_certificate_targets()
    ),
    // Installer also excludes the optional website attachment registry.
    built_view!("filing_visible", visibility::filing_visible()),
    built_view!("filing_shared", visibility::filing_shared()),
    built_view!("filing_catalog", catalogue::filing_catalog()),
    built_view!("filing_versions", catalogue::filing_versions()),
    built_view!("filing_delivery", visibility::filing_delivery()),
    built_view!("filing_upload_state", visibility::filing_upload_state()),
    built_view!("filing_search", catalogue::filing_search()),
    built_view!("filing_outline", course::filing_outline()),
    built_view!("filing_course", course::filing_course()),
    // Academy uploads are dedicated evidence and cannot be ordinary course materials.
    built_view!("filing_evidence", filing_evidence()),
];

fn filing_evidence() -> SelectStatement {
    let intake = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "academy_course_material_intake"), "x")
        .and_where(Expr::col(("x", "run_id")).equals(("c", "id")))
        .and_where(Expr::col(("x", "session_id")).equals(("c", "session_key")))
        .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
        .and_where(Expr::col(("x", "purpose")).eq("attendance_evidence"))
        .and_where(Expr::col(("x", "expected_sha256")).equals(("v", "sha256")))
        .and_where(Expr::col(("x", "release_commit")).equals(("c", "installed_release")))
        .take();
    Query::select()
        .expr_as(Expr::col(("c", "id")), "run_id")
        .columns([("c", "internal")])
        .expr_as(Expr::col(("c", "session_key")), "session_id")
        .expr_as(Expr::col(("d", "id")), "document_id")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .from_as(("private", "filing_course"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("c", "version_key")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id"))),
        )
        .and_where(Expr::col(("d", "owner_id")).eq(uid()))
        .and_where(Expr::col(("d", "uploaded_by")).eq(uid()))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).is_not_null())
        .and_where(Expr::col(("d", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(file_receipts::unfenced())
        .and_where(file_receipts::outside_support_and_billing())
        .and_where(
            Expr::col(("c", "internal"))
                .eq(true)
                .or(Expr::col(("v", "uploaded_by"))
                    .eq(uid())
                    .and(Expr::col(("v", "version")).eq(1))
                    .and(file_receipts::accepted(Expr::col(("c", "edition"))))
                    .and(Expr::exists(intake))),
        )
        .take()
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)?;
    write_course::commands(c)
}
