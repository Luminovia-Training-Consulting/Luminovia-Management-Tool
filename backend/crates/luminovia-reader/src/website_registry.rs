//! Optional website relations used during reader installation.
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};

/// Probe once before installing protected projections. The optional schema
/// must remain stable during installation, as for all other schema changes.
pub(super) fn capabilities() -> String {
    let present = |name: &'static str| {
        Expr::from(sea_query::Func::cust("pg_catalog.to_regclass").arg(name)).is_not_null()
    };
    Query::select()
        .expr_as(present("private.website_enquiries"), "website_relation")
        .expr_as(
            present("private.website_enquiry_attachments"),
            "website_registry",
        )
        .to_string(PostgresQueryBuilder)
}

pub(super) fn empty_enquiries() -> String {
    Query::select()
        .expr_as(Expr::val(None::<String>).cast_as("uuid"), "id")
        .and_where(Expr::val(false))
        .to_string(PostgresQueryBuilder)
}

pub(super) fn protects(name: &str) -> bool {
    matches!(
        name,
        "training_outlines"
            | "portable_clean_files"
            | "learning_file_documents"
            | "materials_resources"
            | "timed_exam_source"
            | "enrol_welcome_files"
            | "academy_exam_candidates"
            | "ws_exam_files"
            | "book_documents"
            | "filing_visible"
            | "filing_shared"
            | "filing_delivery"
            | "filing_evidence"
            | "comment_teaching_outline"
            | "access_file_exam"
            | "notice_course_files"
    )
}

pub(super) fn attachment_guard() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "website_enquiry_attachments"))
            .and_where(Expr::col("document_id").equals(("d", "id")))
            .take(),
    )
    .not()
}

#[test]
fn attachment_exclusion_is_correlated_to_the_current_document() {
    let predicate = Query::select()
        .expr(attachment_guard())
        .to_string(PostgresQueryBuilder);
    assert!(predicate.contains("NOT EXISTS"));
    assert!(predicate.contains(r#""private"."website_enquiry_attachments""#));
    assert!(predicate.contains(r#""document_id" = "d"."id""#));
}

#[test]
fn guarded_projection_filters_both_branches_before_limiting_rows() {
    let view = built_view!(
        "access_file_exam",
        Query::select()
            .column(("d", "id"))
            .from_as(("public", "documents"), "d")
            .and_where(
                Expr::col("active")
                    .eq(true)
                    .or(Expr::col("shared").eq(true))
            )
            .limit(1)
            .take()
    );
    let guarded = view.excluding_attachments().unwrap();
    assert!(
        guarded.contains(r#"("active" = TRUE OR "shared" = TRUE) AND (NOT EXISTS"#),
        "{guarded}"
    );
    assert!(guarded.ends_with("LIMIT 1"));
    assert!(!view.rows().contains("website_enquiry_attachments"));
}

/// A protected view must never silently install an unguarded literal.
pub(super) fn validate(views: &[&super::Projection]) -> std::io::Result<()> {
    for view in views {
        if protects(view.name) && view.excluding_attachments().is_none() {
            return Err(std::io::Error::other(format!(
                "missing attachment exclusion for {}",
                view.name
            )));
        }
    }
    Ok(())
}

#[test]
fn rejects_unprotected_document_projections() {
    let mut unprotected = built_view!("other", sea_query::Query::select().expr(1).take());
    unprotected.name = "filing_shared";
    assert!(validate(&[&unprotected]).is_err());
}
