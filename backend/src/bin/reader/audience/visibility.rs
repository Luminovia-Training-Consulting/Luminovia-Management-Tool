//! Lecturer job visibility and the combined jobs.manage/teacher projection.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

use crate::commands::uid;
use crate::reader_scope::{grant, teaching_role};

pub(super) fn reader_teacher_jobs() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "course_run_id"),
            ("j", "status"),
            ("j", "urgent_reopened_at"),
        ])
        .from_as(("private", "reader_unblocked_jobs"), "j")
        .and_where(teaching_role())
        .take()
}
pub(super) fn reader_visible_jobs() -> SelectStatement {
    let mut manager = Query::select()
        .column(("j", "id"))
        .from_as(("public", "jobs"), "j")
        .and_where(grant("jobs.manage"))
        .take();
    let emergency = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "emergency_assignment_days"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("e", "source_claim_id")),
        )
        .and_where(Expr::col(("e", "job_id")).equals(("j", "id")))
        .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
        .take();
    let confirmed = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "a")
        .and_where(Expr::col(("a", "job_id")).equals(("j", "id")))
        .and_where(Expr::col(("a", "status")).eq("confirmed"))
        .take();
    let own_claim = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
        .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
        .and_where(
            Expr::col(("c", "status"))
                .eq("confirmed")
                .or(Expr::exists(confirmed).not()),
        )
        .take();
    let teacher = Query::select()
        .column(("j", "id"))
        .from_as(("private", "reader_teacher_jobs"), "j")
        .and_where(grant("jobs.manage").not())
        .and_where(
            Expr::col(("j", "urgent_reopened_at"))
                .is_null()
                .or(Expr::exists(emergency).not()),
        )
        .and_where(
            Expr::col(("j", "status"))
                .eq("published")
                .or(Expr::exists(own_claim)),
        )
        .take();
    manager.union(UnionType::All, teacher).take()
}
