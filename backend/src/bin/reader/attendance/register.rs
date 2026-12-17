use sea_query::JoinType::InnerJoin;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) fn att_session() -> SelectStatement {
    Query::select()
        .columns([("t", "id"), ("t", "starts_at"), ("t", "ends_at")])
        .expr_as(Expr::col(("s", "id")), "run_id")
        .columns([
            ("s", "session_key"),
            ("s", "manager"),
            ("s", "teacher"),
            ("s", "organisation_id"),
            ("s", "edition"),
            ("s", "time_zone"),
            ("s", "route"),
            ("s", "premium"),
            ("s", "user_key"),
        ])
        .from_as(("private", "att_scope"), "s")
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "t",
            Expr::col(("t", "id"))
                .equals(("s", "session_key"))
                .and(Expr::col(("t", "course_run_id")).equals(("s", "id"))),
        )
        .take()
}
pub(super) fn att_marks() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("t", "id")), "session_id")
        .columns([
            ("t", "starts_at"),
            ("t", "ends_at"),
            ("m", "run_id"),
            ("m", "user_id"),
            ("a", "state"),
            ("a", "register_status"),
            ("a", "minutes"),
            ("a", "arrival_at"),
            ("a", "departure_at"),
            ("a", "staff_note"),
            ("a", "version"),
        ])
        .from_as(("private", "att_members"), "m")
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "t",
            Expr::col(("t", "course_run_id")).equals(("m", "run_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "course_attendance"),
            "a",
            Expr::col(("a", "session_id"))
                .equals(("t", "id"))
                .and(Expr::col(("a", "user_id")).equals(("m", "user_id"))),
        )
        .join_as(
            InnerJoin,
            ("private", "att_keys"),
            "k",
            Expr::col(("k", "route"))
                .eq("/rpc/course_attendance_summary")
                .or(Expr::col(("k", "session_key")).equals(("t", "id"))),
        )
        .take()
}
pub(super) fn att_audit() -> SelectStatement {
    let member = Query::select()
        .expr(1)
        .from_as(("public", "profiles"), "p")
        .join_as(
            InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "role")).eq("participant")),
        )
        .join_as(
            InnerJoin,
            ("private", "company_participant_memberships"),
            "m",
            Expr::col(("m", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("m", "organisation_id")).equals(("t", "organisation_id")))
                .and(Expr::col(("m", "status")).eq("active")),
        )
        .and_where(Expr::col(("p", "id")).equals(("a", "user_id")))
        .and_where(Expr::col(("p", "active")))
        .take();
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "user_id"),
            ("a", "actor_id"),
            ("a", "old_state"),
            ("a", "new_state"),
            ("a", "reason"),
            ("a", "created_at"),
        ])
        .from_as(("private", "course_attendance_audit"), "a")
        .join_as(
            InnerJoin,
            ("private", "att_session"),
            "t",
            Expr::col(("t", "id")).equals(("a", "session_id")),
        )
        .and_where(Expr::col(("t", "route")).eq("/rpc/course_session_register"))
        .and_where(
            Expr::col(("t", "manager"))
                .or(Expr::col(("t", "teacher")))
                .or(Expr::col(("t", "edition")).ne("internal")),
        )
        .and_where(Expr::col(("t", "manager")).or(Expr::exists(member)))
        .take()
}
