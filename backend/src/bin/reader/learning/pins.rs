use sea_query::JoinType::InnerJoin;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

fn staff_or_teacher() -> Expr {
    Expr::col(("e", "staff")).or(Expr::col(("e", "teacher")))
}
pub(super) fn learning_pin_numbers() -> SelectStatement {
    let roster = Query::select()
        .expr(1)
        .from_as(("private", "learning_roster"), "e")
        .and_where(Expr::col(("e", "course_run_id")).equals(("p", "run_id")))
        .and_where(staff_or_teacher())
        .take();
    Query::select()
        .columns([("p", "run_id"), ("p", "revision")])
        .from_as(("private", "lms_course_competency_pins"), "p")
        .and_where(Expr::exists(roster))
        .take()
}
pub(super) fn learning_pinned_decisions() -> SelectStatement {
    Query::select()
        .columns([
            ("d", "run_id"),
            ("d", "user_id"),
            ("d", "competency_id"),
            ("pin", "revision"),
        ])
        .from_as(("private", "learning_roster"), "e")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("e", "course_run_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "lms_course_competency_pins"),
            "pin",
            Expr::col(("pin", "run_id")).equals(("r", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "lms_competency_frameworks"),
            "f",
            Expr::col(("f", "id"))
                .equals(("pin", "framework_id"))
                .and(Expr::col(("f", "organisation_id")).equals(("r", "organisation_id"))),
        )
        .join_as(
            InnerJoin,
            ("private", "lms_competency_decisions"),
            "d",
            Expr::col(("d", "run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("d", "user_id")).equals(("e", "user_id")))
                .and(Expr::col(("d", "pin_revision")).equals(("pin", "revision"))),
        )
        .and_where(staff_or_teacher())
        .take()
}
