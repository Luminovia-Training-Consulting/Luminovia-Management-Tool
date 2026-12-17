//! Scope responsibility names and manager-only IDs independently.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn eligible_person(alias: &'static str, column: &'static str) -> Expr {
    let course_manager = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "x",
            Expr::col(("x", "role")).equals(("u", "role")),
        )
        .and_where(Expr::col(("u", "user_id")).equals((alias, "id")))
        .and_where(Expr::col(("x", "permission")).eq("courses.manage"))
        .take();
    Expr::col((alias, "id"))
        .equals(("s", column))
        .and(Expr::col((alias, "active")))
        .and(Expr::exists(course_manager))
}

pub(super) fn start_policies() -> SelectStatement {
    Query::select()
        .column(("s", "course_run_id"))
        .expr_as(Expr::col(("person", "display_name")), "responsible")
        .expr_as(Expr::col(("backup", "display_name")), "backup")
        .column(("s", "version"))
        .expr_as(
            Expr::case(Expr::col(("a", "manager")), Expr::col(("person", "id"))),
            "responsible_id",
        )
        .expr_as(
            Expr::case(Expr::col(("a", "manager")), Expr::col(("backup", "id"))),
            "backup_id",
        )
        .from_as(("private", "course_start_policies"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "start_allowed"),
            "r",
            Expr::col(("r", "id")).equals(("s", "course_run_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "start_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "profiles"),
            "person",
            eligible_person("person", "responsible_user_id"),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "profiles"),
            "backup",
            eligible_person("backup", "backup_user_id"),
        )
        .take()
}
