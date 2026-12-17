use crate::commands::{path, uid};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement, TableRef};

fn saved_followups(alias: &'static str) -> TableRef {
    TableRef::FunctionCall(
        Func::cust("pg_catalog.jsonb_each_text").arg(Expr::col((alias, "followups"))),
        "x".into(),
    )
}
pub(super) fn progress_staff() -> SelectStatement {
    let route = Query::select()
        .expr(Expr::val(1))
        .from(("private", "progress_context"))
        .and_where(
            Expr::col("route").is_in(["/rpc/course_closeout", "/rpc/confirm_course_closeout"]),
        )
        .take();
    let permissions = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "x",
            Expr::col(("x", "role")).equals(("r", "role")),
        )
        .and_where(Expr::col(("r", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("x", "permission")).eq("courses.manage"))
        .take();
    let staff = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "r")
        .and_where(Expr::col(("r", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("r", "role")).is_in([
            "admin",
            "owner",
            "management",
            "senior_lecturer",
            "lecturer",
        ]))
        .take();
    Query::select()
        .expr_as(Expr::col(("p", "id")), "id")
        .expr_as(Expr::col(("p", "display_name")), "name")
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")).eq(true))
        .and_where(Expr::exists(route))
        .and_where(Expr::exists(permissions))
        .and_where(Expr::exists(staff))
        .take()
}
pub(super) fn progress_saved() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "review_token"),
            ("r", "reviewed_at"),
            ("r", "reviewed_by"),
            ("r", "followups"),
        ])
        .from_as(("private", "course_closeout_reviews"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "progress_context"),
            "c",
            Expr::col(("c", "id")).equals(("r", "course_run_id")),
        )
        .and_where(
            Expr::col(("c", "route"))
                .is_in(["/rpc/course_closeout", "/rpc/confirm_course_closeout"]),
        )
        .take()
}
pub(super) fn progress_visible_tasks() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("x", "key")), "kind")
        .expr_as(Expr::col(("t", "id")), "task_id")
        .columns([("t", "state")])
        .expr_as(Expr::col(("t", "display_name")), "name")
        .from_as(("private", "progress_saved"), "s")
        .cross_join(saved_followups("s"))
        .join_as(
            JoinType::InnerJoin,
            ("private", "work_visible"),
            "t",
            Expr::col(("t", "id")).eq(Expr::col(("x", "value")).cast_as("uuid")),
        )
        .take()
}
pub(super) fn progress_original_tasks() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("x", "key")), "kind")
        .expr_as(
            Expr::col(("t", "request_payload")).binary(PgBinOper::CastJsonField, "assignee_id"),
            "original",
        )
        .from_as(("private", "progress_saved"), "s")
        .cross_join(saved_followups("s"))
        .join_as(
            JoinType::LeftJoin,
            ("private", "work_tasks"),
            "t",
            Expr::col(("t", "id")).eq(Expr::col(("x", "value")).cast_as("uuid")),
        )
        .and_where(path().eq("/rpc/confirm_course_closeout"))
        .and_where(Expr::col(("s", "reviewed_by")).eq(uid()))
        .take()
}
pub(super) fn progress_own_tasks() -> SelectStatement {
    let context = Query::select()
        .expr(Expr::val(1))
        .from(("private", "progress_context"))
        .and_where(Expr::col("route").eq("/rpc/confirm_course_closeout"))
        .take();
    Query::select()
        .columns([("t", "id"), ("t", "assignee_id")])
        .from_as(("private", "work_tasks"), "t")
        .and_where(Expr::col(("t", "creator_id")).eq(uid()))
        .and_where(Expr::exists(context))
        .take()
}
