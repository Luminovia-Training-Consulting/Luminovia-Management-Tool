use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn learning_roster() -> SelectStatement {
    let active = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "role")).eq("participant")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_participant_memberships"),
            "m",
            Expr::col(("m", "user_id")).equals(("p", "id")),
        )
        .and_where(Expr::col(("p", "id")).equals(("e", "user_id")))
        .and_where(Expr::col(("p", "active")).eq(true))
        .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
        .and_where(Expr::col(("m", "status")).eq("active"))
        .take();
    Query::select()
        .columns([
            ("e", "course_run_id"),
            ("e", "user_id"),
            ("e", "status"),
            ("r", "staff"),
            ("r", "teacher"),
        ])
        .from_as(("public", "course_enrolments"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_runs_v2"),
            "r",
            Expr::col(("r", "id")).equals(("e", "course_run_id")),
        )
        .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
        .and_where(Expr::exists(active))
        .take()
}
pub(super) fn learning_certificates() -> SelectStatement {
    Query::select()
        .column(("c", "run_id"))
        .from_as(("private", "course_completion_records"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_roster"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("c", "run_id"))
                .and(Expr::col(("e", "user_id")).equals(("c", "user_id"))),
        )
        .and_where(Expr::col(("c", "revoked_at")).is_null())
        .take()
}
pub(super) fn learning_marks() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "course_run_id"),
            ("s", "ends_at"),
            ("m", "register_status"),
            ("m", "state"),
        ])
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_attendance"),
            "m",
            Expr::col(("m", "session_id")).equals(("s", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_roster"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("s", "course_run_id"))
                .and(Expr::col(("e", "user_id")).equals(("m", "user_id"))),
        )
        .take()
}
