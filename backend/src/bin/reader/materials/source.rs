use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn materials_source_scope() -> SelectStatement {
    let published = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "course_content_revisions"), "v")
        .and_where(Expr::col(("v", "course_run_id")).equals(("s", "id")))
        .take();
    Query::select()
        .columns([("s", "id"), ("t", "title")])
        .expr_as(Expr::exists(published), "published_content")
        .from_as(("private", "reader_materials_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("s", "id"))
                .and(Expr::col(("r", "published")).eq(true)),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "materials_course"),
            "c",
            Expr::col(("c", "staff"))
                .eq(true)
                .and(Expr::col(("c", "premium")).eq(true))
                .and(Expr::col(("c", "id")).ne(Expr::col(("r", "id"))))
                .and(Expr::col(("c", "organisation_id")).equals(("r", "organisation_id"))),
        )
        .and_where(
            Expr::col(("s", "manager"))
                .eq(true)
                .or(Expr::col(("s", "teacher")).eq(true)),
        )
        .and_where(Expr::col(("s", "premium")).eq(true))
        .and_where(crate::commands::path().eq("/rpc/course_curriculum_catalogue"))
        .take()
}
pub(super) fn materials_source_versions() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("v", "version")])
        .from_as(("private", "materials_source_scope"), "s")
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_content_revisions"),
            "v",
            Expr::col(("v", "course_run_id")).equals(("s", "id")),
        )
        .take()
}
pub(super) fn materials_source_payload() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "title"),
            ("v", "version"),
            ("v", "content"),
        ])
        .from_as(("private", "materials_source_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_content_revisions"),
            "v",
            Expr::col(("v", "course_run_id")).equals(("s", "id")),
        )
        .take()
}
