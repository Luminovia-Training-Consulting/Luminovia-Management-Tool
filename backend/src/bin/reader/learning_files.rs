//! Course file visibility is independent of knowing a version or resource ID.
//! Intermediate document and course facts are only consumed through narrower views.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn learning_file_documents() -> SelectStatement {
    let invoice = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "company_invoice_intakes"))
            .and_where(Expr::col("document_id").equals(("d", "id")))
            .take(),
    );
    Query::select()
        .columns([
            ("d", "id"),
            ("d", "owner_id"),
            ("d", "kind"),
            ("d", "uploaded_by"),
            ("d", "scope"),
            ("d", "deleted_at"),
            ("d", "status"),
            ("d", "current_version_id"),
            ("d", "original_name"),
        ])
        .expr_as(crate::file_receipts::unfenced(), "unfenced")
        .expr_as(
            Expr::col(("d", "message_only")).not().and(invoice.not()),
            "restorable",
        )
        .from_as(("public", "documents"), "d")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(crate::file_receipts::outside_support_and_billing())
        .and_where(
            Expr::col(("i", "edition"))
                .eq("internal")
                .or(crate::outline_dao::outside_exam_and_attendance()),
        )
        .take()
}
#[path = "learning_files/content.rs"]
mod content;
#[path = "learning_files/lock.rs"]
mod lock;
#[path = "learning_files/resources.rs"]
mod resources;
#[path = "learning_files/retained.rs"]
mod retained;
#[path = "learning_files/scope.rs"]
mod scope;
#[path = "learning_files/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("learning_file_fences", resources::learning_file_fences()),
    built_view!("learning_file_documents", learning_file_documents()),
    built_view!("learning_file_personal", scope::learning_file_personal()),
    built_view!("learning_file_context", scope::learning_file_context()),
    built_view!(
        "learning_file_publishers",
        resources::learning_file_publishers()
    ),
    built_view!(
        "learning_file_resources",
        resources::learning_file_resources()
    ),
    built_view!("learning_file_visible", content::learning_file_visible()),
    built_view!("learning_file_history", content::learning_file_history()),
    built_view!(
        "learning_file_revisions",
        content::learning_file_revisions()
    ),
    built_view!("learning_file_metadata", content::learning_file_metadata()),
    built_view!(
        "learning_file_pin_versions",
        content::learning_file_pin_versions()
    ),
    built_view!(
        "learning_file_pinned_framework",
        content::learning_file_pinned_framework()
    ),
    built_view!(
        "learning_file_retained_scope",
        retained::learning_file_retained_scope()
    ),
    built_view!("learning_file_retained", retained::learning_file_retained()),
    built_view!("learning_file_writer", retained::learning_file_writer()),
    built_view!(
        "learning_file_withdraw_standard",
        retained::learning_file_withdraw_standard()
    ),
    built_view!("learning_file_version", retained::learning_file_version()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    lock::commands(c)?;
    write::commands(c)
}

#[test]
fn learning_file_versions_keep_authorization_and_historical_fences() {
    use sea_query::PostgresQueryBuilder;
    let version = retained::learning_file_version().to_string(PostgresQueryBuilder);
    assert!(version.contains(r#""private"."learning_file_writer""#));
    assert!(version.contains(r#""x"."expected_sha256" = "v"."sha256""#));
    assert!(version.contains(r#""d"."unfenced""#));
    let fences = resources::learning_file_fences().to_string(PostgresQueryBuilder);
    assert!(fences.contains(r#""fence"."path" = "dv"."object_path""#));
    assert!(fences.contains(r#""dv"."document_id" = "d"."id""#));
}
