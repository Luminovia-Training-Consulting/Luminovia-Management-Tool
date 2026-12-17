use crate::commands::scalar_field;
use crate::reader_scope::grant;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn planner_access() -> SelectStatement {
    Query::select()
        .columns([("p", "id"), ("p", "staff")])
        .expr_as(grant("courses.manage"), "manager")
        .from_as(("private", "personal_capabilities"), "p")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("i", "edition")).eq("internal"))
        .take()
}

pub(super) fn planner_links() -> SelectStatement {
    Query::select()
        .columns([
            "id",
            "label",
            "include_private",
            "expires_at",
            "revoked_at",
            "version",
            "created_at",
        ])
        .from(("private", "calendar_subscriptions"))
        .and_where(Expr::col("user_id").eq(scalar_field("planner_access", "id")))
        .take()
}
