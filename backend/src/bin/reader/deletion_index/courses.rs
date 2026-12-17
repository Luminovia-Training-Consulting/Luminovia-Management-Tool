//! Draft course deletion candidates, with every retained use rechecked.
use crate::commands::setting_uuid;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement, UnionType};

use super::exists;
fn run_use(schema: &'static str, table: &'static str, column: &'static str) -> Expr {
    exists(
        (schema, table),
        "u",
        Expr::col(("u", column)).equals(("r", "id")),
    )
}

fn run_candidates() -> SelectStatement {
    let active_installation = exists(
        ("private", "installation_identity"),
        "ii",
        Expr::col(("ii", "edition")).eq("internal"),
    );
    let mut retained = run_use("public", "course_enrolments", "course_run_id");
    let retained_checks = [
        run_use("public", "course_reviews", "course_run_id"),
        run_use("private", "course_completion_records", "run_id"),
        run_use("private", "course_evaluations", "run_id"),
        run_use("private", "course_feedback", "run_id"),
        run_use("private", "course_submissions", "run_id"),
        run_use("private", "course_resources", "run_id"),
        run_use("private", "course_exam_documents", "run_id"),
        run_use("private", "course_timed_exams", "run_id"),
        run_use("private", "course_text_exam_versions", "run_id"),
        run_use("private", "course_assignments", "run_id"),
        run_use("private", "course_quizzes", "run_id"),
        run_use("private", "course_h5p_packages", "run_id"),
        run_use("private", "course_scorm_packages", "run_id"),
        run_use("private", "lti_course_registrations", "run_id"),
        run_use("private", "course_content_drafts", "course_run_id"),
        run_use("private", "course_content_revisions", "course_run_id"),
        run_use("private", "course_welcome_revisions", "course_run_id"),
        run_use("private", "training_course_delivery", "course_run_id"),
    ];
    for check in retained_checks {
        retained = retained.or(check);
    }
    let participant_room = exists(
        ("public", "chat_rooms"),
        "u",
        Expr::col(("u", "course_run_id"))
            .equals(("r", "id"))
            .and(Expr::col(("u", "kind")).eq("participant_course")),
    );
    let assigned_class = run_use("private", "course_class_assignments", "course_id");
    let related_program = exists(
        ("private", "learning_program_courses"),
        "u",
        Expr::col(("u", "course_id"))
            .equals(("r", "id"))
            .or(Expr::col(("u", "curriculum_course_id")).equals(("r", "id"))),
    );
    let past_session = exists(
        ("public", "course_sessions"),
        "s",
        Expr::col(("s", "course_run_id"))
            .equals(("r", "id"))
            .and(Expr::col(("s", "starts_at")).lte(Func::cust("pg_catalog.statement_timestamp"))),
    );
    let session_attendance = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_attendance"),
                "a",
                Expr::col(("a", "session_id")).equals(("s", "id")),
            )
            .and_where(Expr::col(("s", "course_run_id")).equals(("r", "id")))
            .take(),
    );
    let meeting = exists(
        ("private", "course_meeting_links"),
        "u",
        Expr::col(("u", "course_run_id")).equals(("r", "id")).and(
            Expr::col(("u", "url"))
                .ne("")
                .or(Expr::col(("u", "company_platform"))),
        ),
    );
    let blocking = participant_room
        .or(assigned_class)
        .or(related_program)
        .or(session_attendance)
        .or(meeting);
    Query::select()
        .column(("r", "id"))
        .column(("r", "organisation_id"))
        .expr_as(Expr::val("course_run"), "kind")
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .and_where(Expr::col(("r", "organisation_id")).is_not_null())
        .and_where(Expr::col(("r", "creation_origin")).eq("company"))
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(Expr::col(("r", "published")).eq(false))
        .and_where(Expr::col(("t", "owner_organisation_id")).equals(("r", "organisation_id")))
        .and_where(Expr::col(("t", "building_block_id")).is_null())
        .and_where(Expr::col(("t", "building_block_source_id")).is_null())
        .and_where(active_installation)
        .and_where(run_use("public", "jobs", "course_run_id").not())
        .and_where(run_use("private", "course_readiness_settings", "course_run_id").not())
        .and_where(run_use("private", "course_readiness_tasks", "course_run_id").not())
        .and_where(run_use("private", "course_preparation_items", "run_id").not())
        .and_where(run_use("private", "course_workspace_settings", "run_id").not())
        .and_where(past_session.not())
        .and_where(retained.or(blocking).not())
        .take()
}

fn template_candidates() -> SelectStatement {
    Query::select()
        .column(("t", "id"))
        .expr_as(Expr::col(("t", "owner_organisation_id")), "organisation_id")
        .expr_as(Expr::val("course_template"), "kind")
        .from_as(("public", "course_templates"), "t")
        .and_where(Expr::col(("t", "owner_organisation_id")).is_not_null())
        .and_where(Expr::col(("t", "building_block_id")).is_null())
        .and_where(Expr::col(("t", "building_block_source_id")).is_null())
        .and_where(
            exists(
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "template_id")).equals(("t", "id")),
            )
            .not(),
        )
        .take()
}

fn operation_gate() -> Expr {
    exists(
        ("private", "deletion_operations"),
        "op",
        Expr::col(("op", "target_id"))
            .equals(("d", "id"))
            .and(Expr::col(("op", "kind")).equals(("d", "kind")))
            .and(Expr::col(("op", "authority")).eq("company"))
            .and(Expr::col(("op", "applied")).not())
            .and(Expr::col(("op", "status")).ne("completed"))
            .and(
                Expr::col(("a", "route"))
                    .eq("/rpc/deletion_operations")
                    .or(Expr::col(("op", "id")).eq(setting_uuid("luminovia.deletion_status_id"))),
            )
            .and(
                Expr::col(("op", "actor_id"))
                    .equals(("a", "id"))
                    .or(Expr::col(("a", "manager"))),
            ),
    )
}

pub(super) fn rows() -> SelectStatement {
    let candidates = run_candidates()
        .union(UnionType::All, template_candidates())
        .take();
    let route = || Expr::col(("a", "route"));
    let client = || Expr::col(("a", "client"));
    let membership = Expr::col(("d", "organisation_id")).in_subquery(
        Query::select()
            .column("organisation_id")
            .from(("private", "dashboard_memberships"))
            .take(),
    );
    let by_resource = route()
        .eq("/rpc/deletion_resources")
        .and(Expr::col(("a", "kind")).equals(("d", "kind")))
        .and(client())
        .and(membership);
    let by_operation = route()
        .is_in(["/rpc/deletion_operations", "/rpc/deletion_status"])
        .and(Expr::col(("a", "manager")).or(client()))
        .and(operation_gate());
    Query::select()
        .columns([("d", "id"), ("d", "organisation_id"), ("d", "kind")])
        .from_as(("private", "deletion_index_actor"), "a")
        .join_lateral(JoinType::InnerJoin, candidates, "d", Expr::val(true))
        .and_where(by_resource.or(by_operation))
        .take()
}

#[test]
fn course_deletion_rows_keep_draft_fences_and_typed_pairing() {
    use sea_query::PostgresQueryBuilder;
    let sql = rows().to_string(PostgresQueryBuilder);
    for table in [
        "course_runs",
        "course_templates",
        "course_enrolments",
        "course_attendance",
        "course_readiness_tasks",
        "learning_program_courses",
    ] {
        assert!(sql.contains(table), "missing {table}");
    }
    assert!(sql.contains("deletion_index_actor"));
    assert!(sql.contains("course_run"));
    assert!(sql.contains("course_template"));
}
