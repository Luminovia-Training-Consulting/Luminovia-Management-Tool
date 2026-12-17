//! Allocation calendars, availability and claim history.
use crate::commands::scalar_field;
use sea_query::{
    Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType, extension::postgres::PgBinOper,
};

pub(super) fn allocation_slots() -> SelectStatement {
    Query::select()
        .column(("s", "id"))
        .column(("s", "starts_at"))
        .column(("s", "ends_at"))
        .expr_as(
            Expr::col(("d", "defaults")).binary(PgBinOper::CastJsonField, "mode"),
            "mode",
        )
        .column(("d", "overrides_enabled"))
        .expr_as(
            Expr::col(("o", "config")).binary(PgBinOper::CastJsonField, "mode"),
            "override_mode",
        )
        .from_as(("public", "job_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "allocation_scope"),
            "a",
            Expr::col(("a", "offer")).equals(("s", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("s", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_sessions"),
            "c",
            Expr::col(("c", "id"))
                .equals(("s", "course_session_id"))
                .and(Expr::col(("c", "course_run_id")).equals(("j", "course_run_id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("c", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_session_delivery"),
            "o",
            Expr::col(("o", "course_session_id")).equals(("c", "id")),
        )
        .take()
}
pub(super) fn allocation_busy() -> SelectStatement {
    let teacher = || scalar_field("allocation_scope", "teacher");
    Query::select()
        .columns(["starts_at", "ends_at"])
        .from(("public", "assignment_sessions"))
        .and_where(Expr::col("released_at").is_null())
        .and_where(Expr::col("lecturer_id").eq(teacher()))
        .union(
            UnionType::All,
            Query::select()
                .columns(["starts_at", "ends_at"])
                .from(("public", "personal_events"))
                .and_where(Expr::col("user_id").eq(teacher()))
                .take(),
        )
        .union(
            UnionType::All,
            Query::select()
                .columns(["starts_at", "ends_at"])
                .from(("public", "lecturer_availability"))
                .and_where(Expr::col("kind").eq("unavailable"))
                .and_where(Expr::col("user_id").eq(teacher()))
                .take(),
        )
        .take()
}
pub(super) fn allocation_position() -> SelectStatement {
    Query::select()
        .expr_as(
            Expr::col(("c", "lecturer_id")).equals(("a", "teacher")),
            "own",
        )
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "allocation_scope"),
            "a",
            Expr::col(("a", "offer")).equals(("c", "job_id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take()
}
pub(super) fn allocation_history() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("c", "idempotency_key"),
            ("c", "status"),
        ])
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "staff_assignment_requirement_overrides"), "e")
                    .and_where(Expr::col(("e", "claim_id")).equals(("c", "id")))
                    .take(),
            ),
            "overridden",
        )
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "allocation_scope"),
            "a",
            Expr::col(("c", "lecturer_id")).equals(("a", "teacher")),
        )
        .take()
}
