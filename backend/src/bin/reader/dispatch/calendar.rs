use super::super::commands::uid;
use sea_query::{
    Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

pub(super) fn dispatch_bookings() -> SelectStatement {
    let invoiced = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "invoice_items"), "i")
        .and_where(Expr::col(("i", "claim_id")).equals(("c", "id")))
        .take();
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("c", "status"),
            ("c", "lecturer_id"),
            ("c", "created_at"),
            ("p", "display_name"),
        ])
        .expr_as(Expr::exists(invoiced), "invoiced")
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "dispatch_scope"),
            "a",
            Expr::col(("a", "id")).equals(("c", "job_id")),
        )
        .and_where(Expr::col(("a", "manager")).or(Expr::col(("c", "lecturer_id")).eq(uid())))
        .take()
}
pub(super) fn dispatch_capacity() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("c", "job_id")])
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dispatch_scope"),
            "a",
            Expr::col(("a", "id")).equals(("c", "job_id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take()
}
pub(super) fn dispatch_sessions() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "job_id"),
            ("s", "claim_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("s", "released_at"),
        ])
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dispatch_bookings"),
            "c",
            Expr::col(("c", "id")).equals(("s", "claim_id")),
        )
        .take()
}
pub(super) fn dispatch_events() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "job_id"),
            ("e", "claim_id"),
            ("e", "event_type"),
            ("e", "created_at"),
            ("e", "id"),
        ])
        .expr_as(
            Expr::col(("a", "details")).binary(PgBinOper::CastJsonField, "reason"),
            "reason",
        )
        .from_as(("public", "claim_events"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dispatch_bookings"),
            "c",
            Expr::col(("c", "id")).equals(("e", "claim_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "audit_events"),
            "a",
            Expr::col(("a", "resource_id"))
                .equals(("c", "id"))
                .and(Expr::col(("a", "action")).eq("claim.cancelled"))
                .and(Expr::col(("e", "event_type")).eq("cancelled")),
        )
        .take()
}
pub(super) fn dispatch_job_times() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "job_id"),
            ("s", "course_session_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .from_as(("public", "job_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dispatch_scope"),
            "a",
            Expr::col(("a", "id"))
                .equals(("s", "job_id"))
                .and(Expr::col(("a", "manager"))),
        )
        .take()
}
pub(super) fn dispatch_course_times() -> SelectStatement {
    let exists = |table: &'static str, alias: &'static str| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), alias)
                .and_where(Expr::col((alias, "session_id")).equals(("s", "id")))
                .take(),
        )
    };
    Query::select()
        .expr_as(Expr::col(("a", "id")), "job_id")
        .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
        .expr_as(exists("course_attendance", "t"), "attendance")
        .expr_as(exists("course_attendance_audit", "t"), "reviewed")
        .expr_as(exists("course_attendance_evidence", "t"), "evidence")
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dispatch_scope"),
            "a",
            Expr::col(("a", "course_run_id"))
                .equals(("s", "course_run_id"))
                .and(Expr::col(("a", "manager"))),
        )
        .take()
}
