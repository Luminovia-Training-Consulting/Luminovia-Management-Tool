//! Visible learning files and versioned metadata projections.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn learning_file_visible() -> SelectStatement {
    Query::select()
        .column(("r", sea_query::Asterisk))
        .from_as(("private", "learning_file_resources"), "r")
        .and_where(
            Expr::col(("r", "premium"))
                .or(Expr::col(("r", "standard_file"))
                    .and(Expr::col(("r", "category")).eq("material"))),
        )
        .take()
}
pub(super) fn learning_file_history() -> SelectStatement {
    Query::select()
        .columns([
            ("m", "resource_id"),
            ("m", "revision"),
            ("m", "content"),
            ("m", "changed_at"),
        ])
        .from_as(("private", "course_material_metadata_revisions"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_file_visible"),
            "r",
            Expr::col(("r", "id")).equals(("m", "resource_id")),
        )
        .and_where(Expr::col(("r", "manager")).or(Expr::col(("r", "teacher"))))
        .take()
}
pub(super) fn learning_file_revisions() -> SelectStatement {
    Query::select()
        .columns([("r", "id"), ("m", "revision")])
        .from_as(("private", "learning_file_visible"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_material_metadata_revisions"),
            "m",
            Expr::col(("m", "resource_id")).equals(("r", "id")),
        )
        .take()
}
pub(super) fn learning_file_metadata() -> SelectStatement {
    Query::select()
        .columns([("r", "id"), ("m", "revision"), ("m", "content")])
        .from_as(("private", "learning_file_visible"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_material_metadata_revisions"),
            "m",
            Expr::col(("m", "resource_id")).equals(("r", "id")),
        )
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "course_material_metadata_revisions"), "newer")
                    .and_where(Expr::col(("newer", "resource_id")).equals(("r", "id")))
                    .and_where(Expr::col(("newer", "revision")).gt(Expr::col(("m", "revision"))))
                    .take(),
            )
            .not(),
        )
        .take()
}
pub(super) fn learning_file_pin_versions() -> SelectStatement {
    Query::select()
        .columns([("p", "run_id"), ("p", "revision")])
        .from_as(("private", "learning_file_publishers"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_course_competency_pins"),
            "p",
            Expr::col(("p", "run_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "manager")).or(Expr::col(("c", "teacher"))))
        .take()
}
pub(super) fn learning_file_pinned_framework() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "run_id"),
            ("p", "revision"),
            ("p", "framework_id"),
            ("p", "framework_revision"),
        ])
        .expr_as(
            Expr::col(("d", "content")).binary(
                sea_query::extension::postgres::PgBinOper::GetJsonField,
                "competencies",
            ),
            "competencies",
        )
        .from_as(("private", "learning_file_publishers"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_course_competency_pins"),
            "p",
            Expr::col(("p", "run_id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_competency_framework_revisions"),
            "d",
            Expr::col(("d", "framework_id"))
                .equals(("p", "framework_id"))
                .and(Expr::col(("d", "revision")).equals(("p", "framework_revision"))),
        )
        .and_where(Expr::col(("c", "manager")).or(Expr::col(("c", "teacher"))))
        .take()
}
