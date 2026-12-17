//! Progress competency, review, quiz and follow-up facts.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn progress_levels() -> SelectStatement {
    Query::select()
        .columns([("d", "level_id"), ("d", "revision")])
        .from_as(("private", "progress_subject"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "progress_policies"),
            "p",
            Expr::col(("p", "version")).equals(("s", "policy_version")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_competency_decisions"),
            "d",
            Expr::col(("d", "run_id")).equals(("s", "run_id")).and(
                Expr::col(("d", "user_id")).equals(("s", "user_id")).and(
                    Expr::col(("d", "pin_revision"))
                        .equals(("p", "competency_pin"))
                        .and(Expr::col(("d", "competency_id")).equals(("p", "competency_id"))),
                ),
            ),
        )
        .take()
}
pub(super) fn progress_review_facts() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "attempt_no"),
            ("r", "state"),
            ("r", "version"),
        ])
        .from_as(("private", "progress_subject"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "progress_policies"),
            "p",
            Expr::col(("p", "version")).equals(("s", "policy_version")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignment_attempts"),
            "a",
            Expr::col(("a", "assignment_id"))
                .equals(("p", "assignment_id"))
                .and(
                    Expr::col(("a", "team_id"))
                        .is_null()
                        .and(Expr::col(("a", "user_id")).equals(("s", "user_id")))
                        .or(Expr::col(("s", "active")).and(Expr::exists(
                            Query::select()
                                .expr(Expr::val(1))
                                .from_as(("private", "course_assignment_team_members"), "m")
                                .and_where(Expr::col(("m", "team_id")).equals(("a", "team_id")))
                                .and_where(
                                    Expr::col(("m", "assignment_id"))
                                        .equals(("a", "assignment_id")),
                                )
                                .and_where(Expr::col(("m", "user_id")).equals(("s", "user_id")))
                                .take(),
                        ))),
                ),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_assignment_reviews"),
            "r",
            Expr::col(("r", "attempt_id"))
                .equals(("a", "id"))
                .and(Expr::col(("r", "state")).ne("draft")),
        )
        .take()
}
pub(super) fn progress_quiz_attempts() -> SelectStatement {
    Query::select()
        .columns([("q", "version"), ("a", "passed")])
        .from_as(("private", "progress_subject"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_quizzes"),
            "q",
            Expr::col(("q", "run_id")).equals(("s", "run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_quiz_versions"),
            "v",
            Expr::col(("v", "run_id")).equals(("q", "run_id")).and(
                Expr::col(("v", "version"))
                    .equals(("q", "version"))
                    .and(Expr::col(("v", "published"))),
            ),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_quiz_attempts"),
            "a",
            Expr::col(("a", "run_id")).equals(("q", "run_id")).and(
                Expr::col(("a", "quiz_version"))
                    .equals(("q", "version"))
                    .and(Expr::col(("a", "user_id")).equals(("s", "user_id"))),
            ),
        )
        .take()
}
pub(super) fn progress_followups() -> SelectStatement {
    Query::select()
        .columns([("t", "id"), ("t", "title")])
        .expr_as(Expr::col(("p", "title")), "course_title")
        .columns([
            ("t", "state"),
            ("t", "due_at"),
            ("t", "time_zone"),
            ("t", "created_at"),
        ])
        .from_as(("private", "work_closeout"), "w")
        .join_as(
            JoinType::InnerJoin,
            ("private", "work_visible"),
            "t",
            Expr::col(("t", "id")).equals(("w", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("w", "run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "p",
            Expr::col(("p", "id")).equals(("r", "template_id")),
        )
        .and_where(crate::commands::path().eq("/rpc/course_closeout_followups"))
        .and_where(Expr::col(("t", "state")).is_in(["open", "doing"]))
        .take()
}
