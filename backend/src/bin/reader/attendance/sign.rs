use crate::commands::{path, setting, setting_uuid};
use crate::reader_scope::grant;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn role(role: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq(role))
            .take(),
    )
}

pub(super) fn att_keys() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("i", "edition"), ("i", "enabled")])
        .expr_as(setting_uuid("luminovia.att_run"), "run_key")
        .expr_as(setting_uuid("luminovia.att_session"), "session_key")
        .expr_as(setting_uuid("luminovia.att_user"), "user_key")
        .expr_as(path(), "route")
        .expr_as(grant("courses.manage"), "manager")
        .expr_as(crate::reader_scope::teaching_role(), "teacher")
        .expr_as(role("admin"), "admin")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "operational")))
        .take()
}

pub(super) fn att_lesson_actor() -> SelectStatement {
    let scope = Query::select()
        .expr_as(setting("luminovia.att_lesson_scope"), "scope")
        .take();
    let scope_name = Expr::col(("x", "scope"));
    Query::select()
        .column(("a", "id"))
        .expr_as(
            Expr::col(("a", "teacher")).and(scope_name.clone().is_in(["own", "detail"])),
            "own",
        )
        .expr_as(
            Expr::col(("a", "manager")).and(scope_name.clone().is_in(["management", "detail"])),
            "management",
        )
        .expr_as(scope_name.clone().is_in(["customer", "detail"]), "customer")
        .from_as(("private", "att_keys"), "a")
        .join_lateral(JoinType::InnerJoin, scope, "x", Expr::val(true))
        .and_where(Expr::col(("a", "edition")).eq("internal"))
        .and_where(Expr::col(("a", "enabled")))
        .and_where(
            Expr::col(("a", "route"))
                .eq("/rpc/course_lesson_log_detail")
                .and(scope_name.clone().eq("detail"))
                .or(Expr::col(("a", "route"))
                    .eq("/rpc/course_lesson_log_list")
                    .and(
                        scope_name
                            .clone()
                            .eq("own")
                            .and(Expr::col(("a", "teacher")))
                            .or(scope_name
                                .clone()
                                .eq("management")
                                .and(Expr::col(("a", "manager"))))
                            .or(scope_name.eq("customer").and(role("client"))),
                    )),
        )
        .take()
}
