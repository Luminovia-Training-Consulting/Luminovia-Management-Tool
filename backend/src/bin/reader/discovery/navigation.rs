use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn discovery_navigation() -> SelectStatement {
    Query::select()
        .column(("a", "id"))
        .expr_as(Expr::col(("s", "id")), "run")
        .column(("i", "enabled"))
        .from_as(("private", "dispatch_scope"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "delivery_scope"),
            "s",
            Expr::col(("s", "id"))
                .equals(("a", "course_run_id"))
                .and(Expr::col(("i", "enabled")).eq(true))
                .and(
                    Expr::col(("s", "manager"))
                        .eq(true)
                        .or(Expr::col(("s", "teacher")).eq(true))
                        .or(Expr::col(("s", "client")).eq(true))
                        .or(Expr::col(("s", "learner")).eq(true)),
                ),
        )
        .and_where(Expr::col(("a", "visible")).eq(true))
        .take()
}
pub(super) fn discovery_rooms() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "kind"),
            ("r", "job_id"),
            ("r", "course_run_id"),
        ])
        .from_as(("public", "chat_rooms"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_task_rooms"),
            "t",
            Expr::col(("t", "id")).equals(("r", "id")),
        )
        .and_where(Expr::col(("r", "kind")).is_in(["lecturer_course", "participant_course"]))
        .take()
}
pub(super) fn discovery_picker() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "course_run_id"),
            ("j", "created_at"),
            ("j", "time_zone"),
            ("j", "title"),
            ("j", "customer_name"),
        ])
        .from_as(("public", "jobs"), "j")
        .and_where(crate::commands::scalar_field("market_actor", "manager"))
        .take()
}
pub(super) fn discovery_courses() -> SelectStatement {
    Query::select()
        .columns([("j", "id")])
        .expr_as(Expr::col(("r", "id")), "course_run_id")
        .columns([("r", "created_at"), ("r", "time_zone"), ("t", "title")])
        .expr_as(Expr::col(("o", "name")), "customer_name")
        .expr_as(Expr::col(("j", "created_at")), "job_created")
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        )
        .and_where(crate::reader_scope::grant("courses.manage"))
        .take()
}
pub(super) fn discovery_course_times() -> SelectStatement {
    Query::select()
        .columns([("s", "course_run_id"), ("s", "starts_at")])
        .from_as(("public", "course_sessions"), "s")
        .and_where(crate::reader_scope::grant("courses.manage"))
        .take()
}
