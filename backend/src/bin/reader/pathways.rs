//! Only authorised programme rows are projected. Reports and transitions live in Rust.
use super::Projection;
#[path = "pathways/detail.rs"]
mod detail;
#[path = "pathways/scope.rs"]
mod scope;
#[path = "pathways/write.rs"]
mod write;

pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("paths_actor", scope::paths_actor()),
    built_view!("paths_orgs", scope::paths_orgs()),
    built_view!("paths_programs", scope::paths_programs()),
    built_view!("paths_selected", scope::paths_selected()),
    built_view!("paths_classes", scope::paths_classes()),
    built_view!("paths_members", scope::paths_members()),
    built_view!("paths_candidates", scope::paths_candidates()),
    built_view!("paths_runs_v2", scope::paths_runs_v2()),
    built_view!("paths_run_sessions", scope::paths_run_sessions()),
    built_view!("paths_steps", scope::paths_steps()),
    built_view!("paths_curricula", scope::paths_curricula()),
    built_view!("paths_exceptions", scope::paths_exceptions()),
    built_view!("paths_enrolments", scope::paths_enrolments()),
    built_view!("paths_receipts", scope::paths_receipts()),
    built_view!("paths_grades", scope::paths_grades()),
    built_view!("paths_person", scope::paths_person()),
    built_view!("paths_activation", scope::paths_activation()),
    built_view!("paths_course_access", scope::paths_course_access()),
    built_view!("paths_available", detail::paths_available()),
    built_view!("paths_instructor", detail::paths_instructor()),
    built_view!("paths_learners", detail::paths_learners()),
    built_view!("paths_teachers", detail::paths_teachers()),
    built_view!("paths_entries", detail::paths_entries()),
    built_view!("paths_history", detail::paths_history()),
    built_view!("paths_shared", detail::paths_shared()),
    built_view!("paths_shares", detail::paths_shares()),
    built_view!("paths_files", paths_files()),
    built_view!("paths_evidence", detail::paths_evidence()),
    built_view!("paths_skills", detail::paths_skills()),
    built_view!("paths_subject", detail::paths_subject()),
    built_view!("paths_pins", detail::paths_pins()),
    built_view!("paths_frameworks", detail::paths_frameworks()),
    built_view!("paths_definitions", detail::paths_definitions()),
    built_view!("paths_decisions", detail::paths_decisions()),
    built_view!("paths_exam", detail::paths_exam()),
    built_view!("paths_quiz", detail::paths_quiz()),
    built_view!("paths_attempt_history", detail::paths_attempt_history()),
];

fn paths_files() -> sea_query::SelectStatement {
    use sea_query::{Expr, ExprTrait, JoinType, Query};
    let shares = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "paths_shared"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_portfolio_evidence"),
                "x",
                Expr::col(("x", "entry_id"))
                    .equals(("s", "entry_id"))
                    .and(Expr::col(("x", "revision")).equals(("s", "revision"))),
            )
            .and_where(Expr::col(("s", "owner_id")).equals(("d", "owner_id")))
            .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
            .take(),
    );
    Query::select()
        .columns([("v", "id"), ("v", "original_name"), ("d", "owner_id")])
        .from_as(("private", "learning_portfolio_uploads"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("u", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id"))),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "paths_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("d", "owner_id")).equals(("v", "uploaded_by")))
        .and_where(Expr::col(("d", "kind")).eq("portfolio_evidence"))
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).equals(("u", "expected_sha256")))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(crate::file_receipts::accepted(Expr::col(("a", "edition"))))
        .and_where(crate::outline_dao::deletion_operation().not())
        .and_where(Expr::col(("d", "owner_id")).equals(("a", "id")).or(shares))
        .take()
}
