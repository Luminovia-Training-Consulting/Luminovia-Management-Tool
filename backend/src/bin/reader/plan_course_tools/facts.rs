use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn plan_tool_editors() -> SelectStatement {
    Query::select()
        .column(("a", "id"))
        .from_as(("private", "plan_tool_scope"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_course"),
            "a",
            Expr::col(("a", "id"))
                .equals(("r", "id"))
                .and(Expr::col(("a", "staff")).and(Expr::col(("a", "writable")))),
        )
        .take()
}
pub(super) fn plan_tool_exam() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("s", "version")), "settings_version")
        .column(("s", "required"))
        .expr_as(Expr::col(("e", "version")), "schedule_version")
        .columns([
            ("e", "title"),
            ("e", "visible_from"),
            ("e", "starts_at"),
            ("e", "ends_at"),
            ("e", "pass_percent"),
        ])
        .expr_as(Expr::col(("e", "published_at")).is_not_null(), "published")
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "course_exam_results"), "x")
                    .and_where(Expr::col(("x", "run_id")).equals(("r", "id")))
                    .take(),
            ),
            "results",
        )
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "course_submissions"), "x")
                    .and_where(Expr::col(("x", "run_id")).equals(("r", "id")))
                    .and_where(Expr::col(("x", "is_exam")))
                    .and_where(Expr::col(("x", "withdrawn_at")).is_null())
                    .take(),
            ),
            "submitted",
        )
        .from_as(("private", "plan_tool_editors"), "r")
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_exam_settings"),
            "s",
            Expr::col(("s", "run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_timed_exams"),
            "e",
            Expr::col(("e", "run_id")).equals(("r", "id")),
        )
        .take()
}
pub(super) fn plan_tool_quiz() -> SelectStatement {
    let version = Func::coalesce([Expr::col(("q", "version")), Expr::val(0)]);
    let has_version = |table: &'static str| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", table), "s")
                .and_where(Expr::col(("s", "run_id")).equals(("r", "id")))
                .and_where(Expr::col(("s", "quiz_version")).eq(version.clone()))
                .take(),
        )
    };
    Query::select()
        .columns([
            ("q", "version"),
            ("q", "questions"),
            ("q", "pass_percent"),
            ("q", "max_attempts"),
            ("q", "published"),
        ])
        .expr_as(has_version("course_quiz_bank_sources"), "sourced")
        .expr_as(has_version("course_quiz_pool_blueprints"), "pooled")
        .from_as(("private", "plan_tool_editors"), "r")
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_quizzes"),
            "h",
            Expr::col(("h", "run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_quiz_versions"),
            "q",
            Expr::col(("q", "run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("q", "version")).equals(("h", "version"))),
        )
        .take()
}
pub(super) fn plan_tool_shares() -> SelectStatement {
    Query::select()
        .column(("f", "id"))
        .from_as(("private", "learning_file_resources"), "f")
        .join_as(
            JoinType::InnerJoin,
            ("private", "plan_tool_editors"),
            "r",
            Expr::col(("r", "id")).equals(("f", "run_id")),
        )
        .take()
}
