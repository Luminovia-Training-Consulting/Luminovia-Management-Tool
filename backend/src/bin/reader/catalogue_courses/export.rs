use crate::{
    commands::path,
    reader_scope::{grant, teaching_role},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}

pub(super) fn library_export_runs() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "organisation_id"),
            ("r", "template_id"),
            ("r", "venue"),
            ("r", "delivery_type"),
            ("r", "time_zone"),
            ("r", "teaching_language"),
            ("e", "required"),
        ])
        .from_as(("public", "course_runs"), "r")
        .join_as(
            InnerJoin,
            ("private", "framework_companies"),
            "c",
            c("c", "listed").and(c("c", "id").equals(("r", "organisation_id"))),
        )
        .join_as(
            InnerJoin,
            ("private", "reader_customer_runs"),
            "v",
            c("v", "id").equals(("r", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "library_templates"),
            "t",
            c("t", "id").equals(("r", "template_id")).and(
                c("t", "owner_organisation_id")
                    .is_null()
                    .or(c("t", "owner_organisation_id").equals(("r", "organisation_id"))),
            ),
        )
        .join_as(
            LeftJoin,
            ("private", "course_exam_settings"),
            "e",
            c("e", "run_id").equals(("r", "id")),
        )
        .and_where(grant("courses.manage").or(super::lms_company(c("r", "organisation_id"))))
        .take()
}

pub(super) fn library_export_sessions() -> SelectStatement {
    Query::select()
        .columns([("s", "course_run_id"), ("s", "starts_at"), ("s", "ends_at")])
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            InnerJoin,
            ("private", "library_export_runs"),
            "r",
            c("r", "id").equals(("s", "course_run_id")),
        )
        .take()
}

pub(super) fn library_export_topics() -> SelectStatement {
    Query::select()
        .columns([
            ("x", "template_id"),
            ("t", "kind"),
            ("t", "label_de"),
            ("t", "label_en"),
        ])
        .from_as(("private", "library_topics"), "x")
        .join_as(
            InnerJoin,
            ("public", "topics"),
            "t",
            c("t", "id").equals(("x", "topic_id")),
        )
        .take()
}

pub(super) fn library_blocks() -> SelectStatement {
    let client = Query::select()
        .expr(1)
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").eq("client"))
        .take();
    let external = Query::select()
        .expr(1)
        .from(("private", "reader_installation"))
        .and_where(Expr::col("edition").ne("internal"))
        .take();
    let delivery = Query::select()
        .expr(1)
        .from_as(("private", "delivery_scope"), "s")
        .and_where(c("s", "id").equals(("r", "id")))
        .and_where(c("s", "client").or(c("s", "teacher")))
        .take();
    let dispatch = Query::select()
        .expr(1)
        .from_as(("public", "jobs"), "j")
        .join_as(
            InnerJoin,
            ("private", "dispatch_scope"),
            "d",
            c("d", "id").equals(("j", "id")).and(c("d", "visible")),
        )
        .and_where(c("j", "course_run_id").equals(("r", "id")))
        .and_where(teaching_role())
        .take();
    let visible_run = Query::select()
        .expr(1)
        .from_as(("public", "course_templates"), "t")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            c("r", "template_id").equals(("t", "id")),
        )
        .and_where(c("t", "building_block_id").equals(("b", "id")))
        .and_where(Expr::exists(delivery).or(Expr::exists(dispatch)))
        .take();
    Query::select()
        .columns([
            ("b", "id"),
            ("b", "code"),
            ("b", "duration_days"),
            ("b", "duration_hours"),
            ("b", "notes"),
        ])
        .from_as(("public", "building_blocks"), "b")
        .and_where(super::library_scope())
        .and_where(
            grant("courses.manage").or(Expr::exists(client)
                .not()
                .or(Expr::exists(external))
                .and(Expr::exists(visible_run))),
        )
        .take()
}

pub(super) fn library_sources() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "building_block_id"),
            ("s", "file_name"),
            ("s", "sha256"),
            ("s", "page_count"),
            ("s", "content_pages"),
            ("s", "created_on"),
            ("s", "revision_on"),
            ("s", "is_primary"),
        ])
        .from_as(("public", "building_block_sources"), "s")
        .join_as(
            InnerJoin,
            ("private", "library_blocks"),
            "b",
            c("b", "id").equals(("s", "building_block_id")),
        )
        .take()
}

pub(super) fn library_linked_runs() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "template_id"),
            ("r", "created_at"),
            ("r", "time_zone"),
        ])
        .from_as(("public", "course_runs"), "r")
        .and_where(path().eq("/rpc/course_library"))
        .and_where(grant("courses.manage"))
        .take()
}

pub(super) fn library_linked_sessions() -> SelectStatement {
    Query::select()
        .columns([("s", "course_run_id"), ("s", "starts_at")])
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            InnerJoin,
            ("private", "library_linked_runs"),
            "r",
            c("r", "id").equals(("s", "course_run_id")),
        )
        .take()
}

#[test]
fn export_and_block_scope_remain_independent() {
    let export = library_export_runs().to_string(sea_query::PostgresQueryBuilder);
    assert!(export.contains("framework_companies") && export.contains("library_templates"));
    assert!(export.contains("reader_lms_clients") && export.contains(r#""c"."listed""#));
    let blocks = library_blocks().to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        "reader_installation",
        "dispatch_scope",
        "delivery_scope",
        "/rpc/course_library",
    ] {
        assert!(blocks.contains(marker), "{blocks}");
    }
}
