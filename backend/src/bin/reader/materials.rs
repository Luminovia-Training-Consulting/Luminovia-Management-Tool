//! Package and curriculum visibility. No file contents, storage keys, or
//! other learners' progress cross the database boundary.
use super::{Projection, commands::Commands};
#[path = "materials/content.rs"]
mod content;
#[path = "materials/lock.rs"]
mod lock;
#[path = "materials/scope.rs"]
mod scope;
#[path = "materials/source.rs"]
mod source;
#[path = "materials/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("reader_materials_scope", scope::reader_materials_scope()),
    built_view!("materials_course", scope::materials_course()),
    built_view!("materials_clean", content::materials_clean()),
    built_view!("materials_h5p", content::materials_h5p()),
    built_view!("materials_scorm", content::materials_scorm()),
    built_view!("materials_completed", content::materials_completed()),
    built_view!("materials_resume", content::materials_resume()),
    built_view!("materials_revisions", content::materials_revisions()),
    built_view!("materials_draft", content::materials_draft()),
    built_view!("materials_source_scope", source::materials_source_scope()),
    built_view!(
        "materials_source_versions",
        source::materials_source_versions()
    ),
    built_view!(
        "materials_source_payload",
        source::materials_source_payload()
    ),
    built_view!("materials_resources", materials_resources()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    lock::commands(c)?;
    write::commands(c)
}

// Shared by the course materials and welcome-resource projections.
// Both callers bind resources as x, versions as v, documents as d, and context as c.
pub(super) fn material_file_filters() -> sea_query::Expr {
    use sea_query::{Expr, ExprTrait, extension::postgres::PgBinOper};
    let allowed = Expr::col(("c", "edition"))
        .eq("internal")
        .or(crate::outline_dao::outside_exam_and_attendance());
    Expr::col(("x", "removed_at"))
        .is_null()
        .and(Expr::col(("x", "category")).eq("material"))
        .and(Expr::col(("x", "audience")).is_in(["all", "participants"]))
        .and(Expr::col(("v", "status")).eq("clean"))
        .and(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
        .and(Expr::col(("d", "deleted_at")).is_null())
        .and(crate::file_receipts::outside_support_and_billing())
        .and(allowed)
        .and(crate::outline_dao::deletion_operation().not())
        .and(crate::outline_dao::storage_fence().not())
}

fn materials_resources() -> sea_query::SelectStatement {
    use sea_query::{Expr, ExprTrait, JoinType, Query};

    let scoped_run = |relation| {
        Expr::col(("x", "run_id")).in_subquery(
            Query::select()
                .column("id")
                .from(("private", relation))
                .take(),
        )
    };
    let evidence = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_attendance_evidence"), "e")
            .and_where(
                Expr::col(("e", "resource_id"))
                    .equals(("x", "id"))
                    .or(Expr::col(("e", "version_id")).equals(("v", "id"))),
            )
            .take(),
    );
    let exam = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "e")
            .and_where(Expr::col(("e", "version_id")).equals(("v", "id")))
            .take(),
    );
    Query::select()
        .columns([("x", "id"), ("x", "run_id"), ("x", "version_id")])
        .from_as(("private", "course_resources"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("x", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_materials_scope"),
            "c",
            Expr::col(("c", "id")).equals(("x", "run_id")).and(
                Expr::col(("c", "teacher"))
                    .or(Expr::col(("c", "manager")))
                    .or(Expr::col(("c", "learner"))),
            ),
        )
        .and_where(scoped_run("materials_course").or(scoped_run("materials_source_scope")))
        .and_where(material_file_filters())
        .and_where(
            Expr::col(("c", "premium")).or(Expr::col(("d", "kind"))
                .eq("material")
                .and(evidence.not())
                .and(exam.not())),
        )
        .take()
}

#[test]
fn material_packages_require_course_scope_and_historical_file_fences() {
    use sea_query::PostgresQueryBuilder;
    let clean = content::materials_clean().to_string(PostgresQueryBuilder);
    assert!(clean.contains(r#""private"."materials_course""#));
    assert!(clean.contains(r#""op"."kind" = 'document'"#));
    assert!(clean.contains(r#""fence"."path" = "dv"."object_path""#));
    assert!(clean.contains(r#""dv"."document_id" = "d"."id""#));
    let scope = scope::reader_materials_scope().to_string(PostgresQueryBuilder);
    assert!(scope.contains(r#""s"."singleton" = "i"."singleton""#));
    assert!(scope.contains(r#"CAST('["lms"]' AS jsonb)"#));
}
