//! A lecturer's own waitlist entries and matching context.
use crate::commands::uid;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn waiting_own() -> SelectStatement {
    let visible = Expr::col(("v", "id")).is_not_null();
    let exempt = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lecturer_takeover_exemptions"), "x")
            .and_where(Expr::col(("x", "lecturer_id")).eq(uid()))
            .take(),
    );
    Query::select()
        .columns([
            ("w", "job_id"),
            ("w", "joined_at"),
            ("j", "title"),
            ("j", "status"),
        ])
        .expr_as(visible, "visible")
        .column(("r", "teaching_language"))
        .expr_as(Expr::col(("p", "teaching_languages")), "languages")
        .expr_as(Expr::col(("m", "teaching_languages")), "required")
        .expr_as(
            Expr::col(("m", "qualification_topics")).cast_as("text[]"),
            "qualifications",
        )
        .expr_as(Expr::col(("m", "document_evidence_required")), "evidence")
        .expr_as(exempt, "exempt")
        .from_as(("private", "job_waitlist"), "w")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_teacher_jobs"),
            "u",
            Expr::col(("u", "id")).equals(("w", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("w", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "reader_visible_jobs"),
            "v",
            Expr::col(("v", "id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "lecturer_matching_preferences"),
            "p",
            Expr::col(("p", "user_id")).equals(("w", "user_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_matching_requirements"),
            "m",
            Expr::col(("m", "job_id")).equals(("w", "job_id")),
        )
        .and_where(Expr::col(("w", "user_id")).eq(uid()))
        .take()
}

pub(super) fn waiting_subjects() -> SelectStatement {
    Query::select()
        .columns([("s", "job_id"), ("s", "topic_id")])
        .from_as(("private", "waiting_own"), "w")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_requirements"),
            "s",
            Expr::col(("s", "job_id")).equals(("w", "job_id")),
        )
        .take()
}

pub(super) fn waiting_times() -> SelectStatement {
    Query::select()
        .columns([("t", "job_id"), ("t", "ends_at")])
        .from_as(("private", "waiting_own"), "w")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_sessions"),
            "t",
            Expr::col(("t", "job_id")).equals(("w", "job_id")),
        )
        .take()
}
