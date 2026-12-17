use crate::commands::scalar_field;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

pub(super) fn block_native() -> SelectStatement {
    let course = Query::select()
        .columns([("x", "starts_at"), ("x", "ends_at")])
        .from_as(("public", "course_sessions"), "x")
        .and_where(Expr::col(("j", "id")).is_null())
        .and_where(Expr::col(("x", "course_run_id")).equals(("r", "id")))
        .take();
    let slots = Query::select()
        .columns([("s", "starts_at"), ("s", "ends_at")])
        .from_as(("public", "job_sessions"), "s")
        .and_where(Expr::col(("s", "job_id")).equals(("j", "id")))
        .union(UnionType::All, course)
        .take();
    let imported = Query::select()
        .expr(1)
        .from_as(("private", "training_block_imports"), "b")
        .and_where(Expr::col(("b", "course_run_id")).equals(("r", "id")))
        .take();
    Query::select()
        .column(("r", "organisation_id"))
        .expr_as(Expr::col(("r", "id")), "run_id")
        .expr_as(Expr::col(("j", "id")), "job_id")
        .column(("t", "title"))
        .expr_as(Expr::col(("j", "title")), "job_title")
        .columns([("slot", "starts_at"), ("slot", "ends_at")])
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id")).equals(("r", "id")),
        )
        .join_lateral(JoinType::InnerJoin, slots, "slot", Expr::val(true))
        .and_where(scalar_field("block_actor", "manager"))
        .and_where(Expr::exists(imported).not())
        .take()
}
