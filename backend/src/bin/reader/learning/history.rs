use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn learning_quizzes() -> SelectStatement {
    Query::select()
        .columns([
            ("q", "run_id"),
            ("q", "user_id"),
            ("q", "score"),
            ("q", "passed"),
        ])
        .from_as(("private", "course_quiz_attempts"), "q")
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_roster"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("q", "run_id"))
                .and(Expr::col(("e", "user_id")).equals(("q", "user_id"))),
        )
        .and_where(Expr::col(("e", "staff")).or(Expr::col(("e", "teacher"))))
        .take()
}

pub(super) fn learning_grade_history() -> SelectStatement {
    Query::select()
        .columns([
            ("g", "run_id"),
            ("g", "user_id"),
            ("g", "revision"),
            ("g", "grade_percent"),
        ])
        .from_as(("private", "learning_roster"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_gradebook_revisions"),
            "g",
            Expr::col(("g", "run_id"))
                .equals(("e", "course_run_id"))
                .and(Expr::col(("g", "user_id")).equals(("e", "user_id"))),
        )
        .and_where(Expr::col(("e", "staff")).or(Expr::col(("e", "teacher"))))
        .take()
}

pub(super) fn learning_submission_history() -> SelectStatement {
    Query::select()
        .columns([("a", "run_id"), ("t", "user_id")])
        .expr_as(Expr::col(("t", "id")), "attempt_id")
        .columns([("v", "version"), ("v", "state")])
        .from_as(("private", "course_assignments"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignment_attempts"),
            "t",
            Expr::col(("t", "assignment_id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_roster"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("a", "run_id"))
                .and(Expr::col(("e", "user_id")).equals(("t", "user_id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_assignment_reviews"),
            "v",
            Expr::col(("v", "attempt_id"))
                .equals(("t", "id"))
                .and(Expr::col(("v", "state")).ne("draft")),
        )
        .and_where(Expr::col(("e", "staff")).or(Expr::col(("e", "teacher"))))
        .take()
}
