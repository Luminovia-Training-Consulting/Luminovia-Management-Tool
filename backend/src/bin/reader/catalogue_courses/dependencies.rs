use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn run() -> Expr {
    Expr::col(("r", "id"))
}

fn relation(schema: &'static str, table: &'static str, field: &'static str) -> SelectStatement {
    Query::select()
        .expr(1)
        .from((schema, table))
        .and_where(Expr::col(field).eq(run()))
        .take()
}

pub(super) fn catalogue_dependencies() -> SelectStatement {
    let attendance = Query::select()
        .expr(1)
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_attendance"),
            "a",
            Expr::col(("a", "session_id")).equals(("s", "id")),
        )
        .and_where(Expr::col(("s", "course_run_id")).eq(run()))
        .take();
    let programs = Query::select()
        .expr(1)
        .from(("private", "learning_program_courses"))
        .and_where(
            Expr::col("course_id")
                .eq(run())
                .or(Expr::col("curriculum_course_id").eq(run())),
        )
        .take();
    let rooms = relation("public", "chat_rooms", "course_run_id")
        .and_where(Expr::col("kind").eq("participant_course"))
        .take();
    let meeting = relation("private", "course_meeting_links", "course_run_id")
        .and_where(Expr::col("url").ne("").or(Expr::col("company_platform")))
        .take();
    let readiness = relation("private", "course_readiness_settings", "course_run_id")
        .and_where(
            Expr::col("instructions")
                .ne("")
                .or(Expr::col("meeting_url").ne(""))
                .or(Expr::col("confirmed_at").is_not_null()),
        )
        .take();
    let mut dependencies = Expr::exists(relation("public", "course_enrolments", "course_run_id"))
        .or(Expr::exists(rooms))
        .or(Expr::exists(relation(
            "public",
            "course_reviews",
            "course_run_id",
        )))
        .or(Expr::exists(attendance))
        .or(Expr::exists(relation(
            "private",
            "course_class_assignments",
            "course_id",
        )))
        .or(Expr::exists(programs));
    for table in [
        "course_completion_records",
        "course_evaluations",
        "course_feedback",
        "course_submissions",
        "course_resources",
        "course_exam_documents",
        "course_timed_exams",
        "course_text_exam_versions",
        "course_assignments",
        "course_quizzes",
        "course_h5p_packages",
        "course_scorm_packages",
        "lti_course_registrations",
    ] {
        dependencies = dependencies.or(Expr::exists(relation("private", table, "run_id")));
    }
    for table in [
        "course_content_drafts",
        "course_content_revisions",
        "course_welcome_revisions",
        "training_course_delivery",
    ] {
        dependencies = dependencies.or(Expr::exists(relation("private", table, "course_run_id")));
    }
    Query::select()
        .column(("r", "id"))
        .from_as(("private", "catalogue_runs"), "r")
        .and_where(
            dependencies
                .or(Expr::exists(meeting))
                .or(Expr::exists(readiness)),
        )
        .take()
}

#[test]
fn course_dependencies_include_both_program_edges_and_only_nonempty_settings() {
    let sql = catalogue_dependencies().to_string(sea_query::PostgresQueryBuilder);
    assert_eq!(sql.matches("EXISTS").count(), 25);
    for marker in [
        "curriculum_course_id",
        "participant_course",
        "company_platform",
        "confirmed_at",
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}
