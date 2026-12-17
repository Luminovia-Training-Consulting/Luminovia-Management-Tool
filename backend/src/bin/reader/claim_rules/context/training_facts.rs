use crate::reader_scope::grant;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) fn project(query: &mut SelectStatement) {
    let approval = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "training_block_assignment_approvals"), "h")
        .and_where(Expr::col(("h", "job_id")).equals(("a", "job")))
        .and_where(Expr::col(("h", "lecturer_id")).equals(("a", "person")))
        .and_where(Expr::col(("h", "approved_by")).equals(("actor", "id")))
        .and_where(Expr::col(("h", "request_id")).equals(("a", "request_id")))
        .take();
    let commission = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "job_commission_offers"), "o")
        .and_where(Expr::col(("o", "job_id")).equals(("a", "job")))
        .take();
    let occupied = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "job_id")).equals(("a", "job")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take();
    query
        .expr_as(Expr::col(("b", "job_id")).is_not_null(), "training")
        .columns([
            ("b", "authorized_publication"),
            ("b", "provisional"),
            ("j", "claim_deadline"),
        ])
        .expr_as(Expr::col(("q", "state")).cast_as("text"), "qualification")
        .expr_as(
            Expr::col(("actor", "id"))
                .equals(("a", "person"))
                .and(Expr::col(("actor", "teacher"))),
            "self_teacher",
        )
        .expr_as(
            Expr::col(("actor", "manager")).and(grant("courses.manage")),
            "manager",
        )
        .expr_as(Expr::exists(approval), "approved")
        .columns([
            ("a", "job"),
            ("a", "person"),
            ("b", "organisation_id"),
            ("b", "module_key"),
        ])
        .expr_as(Expr::exists(commission), "commissioned")
        .expr_as(Expr::exists(occupied), "occupied");
}
