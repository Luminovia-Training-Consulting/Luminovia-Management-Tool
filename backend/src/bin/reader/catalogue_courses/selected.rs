//! Catalogue facts scoped to the currently selected course or template.
use crate::commands::setting_uuid;
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};

pub(super) fn catalogue_template() -> SelectStatement {
    let live = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "course_runs"), "r")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id")).equals(("r", "id")),
            )
            .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
            .and_where(Expr::col(("j", "status")).is_in(["published", "filled"]))
            .take(),
    );
    Query::select()
        .columns([
            ("t", "id"),
            ("t", "title"),
            ("t", "description"),
            ("t", "syllabus"),
            ("t", "prerequisites"),
            ("t", "exam_required"),
            ("t", "archived_at"),
            ("t", "owner_organisation_id"),
            ("t", "building_block_id"),
            ("t", "building_block_source_id"),
            ("b", "amount"),
            ("b", "currency"),
            ("b", "rate_unit"),
        ])
        .expr_as(live, "live")
        .from_as(("public", "course_templates"), "t")
        .join_as(
            InnerJoin,
            ("private", "catalogue_actor"),
            "a",
            Expr::col(("a", "target"))
                .equals(("t", "id"))
                .and(Expr::col(("a", "courses"))),
        )
        .join_as(
            LeftJoin,
            ("private", "course_template_planning_budgets"),
            "b",
            Expr::col(("b", "template_id")).equals(("t", "id")),
        )
        .take()
}

pub(super) fn catalogue_subjects() -> SelectStatement {
    Query::select()
        .column(("s", "topic_id"))
        .from_as(("public", "course_template_topics"), "s")
        .join_as(
            InnerJoin,
            ("private", "catalogue_template"),
            "t",
            Expr::col(("t", "id")).equals(("s", "template_id")),
        )
        .take()
}

pub(super) fn catalogue_runs() -> SelectStatement {
    let exam_editor = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "evaluation_courses"), "c")
            .and_where(Expr::col(("c", "id")).equals(("r", "id")))
            .and_where(
                Expr::col(("c", "manager"))
                    .or(Expr::col(("c", "teacher")))
                    .or(Expr::col(("c", "client"))),
            )
            .take(),
    );
    let available = Expr::col(("t", "archived_at")).is_null().and(
        Expr::col(("r", "organisation_id"))
            .is_null()
            .or(Expr::col(("o", "id"))
                .is_not_null()
                .and(Expr::col(("o", "archived_at")).is_null())),
    );
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "template_id"),
            ("r", "organisation_id"),
            ("r", "time_zone"),
            ("r", "delivery_type"),
            ("r", "venue"),
            ("r", "teaching_language"),
            ("r", "published"),
            ("r", "archived_at"),
            ("e", "required"),
            ("e", "version"),
        ])
        .expr_as(exam_editor, "exam_editor")
        .expr_as(available, "available")
        .from_as(("public", "course_runs"), "r")
        .join_as(
            InnerJoin,
            ("private", "catalogue_actor"),
            "a",
            Expr::col(("a", "target"))
                .equals(("r", "id"))
                .and(Expr::col(("a", "courses"))),
        )
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_exam_settings"),
            "e",
            Expr::col(("e", "run_id")).equals(("r", "id")),
        )
        .take()
}

pub(super) fn catalogue_offers() -> SelectStatement {
    Query::select()
        .columns([("j", "id"), ("j", "status"), ("j", "lifecycle_version")])
        .from_as(("public", "jobs"), "j")
        .join_as(
            InnerJoin,
            ("private", "catalogue_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .take()
}

pub(super) fn catalogue_times() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            InnerJoin,
            ("private", "catalogue_runs"),
            "r",
            Expr::col(("r", "id")).equals(("s", "course_run_id")),
        )
        .take()
}

pub(super) fn exam_editors() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "organisation_id"),
            ("c", "edition"),
            ("c", "expires_at"),
        ])
        .from_as(("private", "evaluation_courses"), "c")
        .and_where(Expr::col(("c", "id")).eq(setting_uuid("luminovia.catalogue_id")))
        .and_where(
            Expr::col(("c", "manager"))
                .or(Expr::col(("c", "teacher")))
                .or(Expr::col(("c", "client"))),
        )
        .take()
}

#[test]
fn catalogue_selected_views_keep_target_and_availability_facts() {
    use sea_query::PostgresQueryBuilder;
    let template = catalogue_template().to_string(PostgresQueryBuilder);
    let subjects = catalogue_subjects().to_string(PostgresQueryBuilder);
    let runs = catalogue_runs().to_string(PostgresQueryBuilder);
    let offers = catalogue_offers().to_string(PostgresQueryBuilder);
    let times = catalogue_times().to_string(PostgresQueryBuilder);
    let editors = exam_editors().to_string(PostgresQueryBuilder);
    assert!(template.contains("catalogue_actor"));
    assert!(template.contains("live"));
    assert!(subjects.contains("catalogue_template"));
    assert!(runs.contains("available"));
    assert!(runs.contains("exam_editor"));
    assert!(offers.contains("catalogue_runs"));
    assert!(times.contains("catalogue_runs"));
    assert!(editors.contains("luminovia.catalogue_id"));
    assert!(editors.contains("manager"));
}
