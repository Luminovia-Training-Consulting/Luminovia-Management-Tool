//! Readiness task reminder recipient, gated to the task just saved.
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn learning_readiness_recipient() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("t", "id")), "id")
        .expr_as(Expr::col(("t", "responsible_user_id")), "user_id")
        .from_as(("private", "start_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "start_allowed"),
            "c",
            Expr::col(("c", "id")).equals(("a", "target")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_readiness_tasks"),
            "t",
            Expr::col(("t", "course_run_id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("t", "responsible_user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "notification_preferences"),
            "pref",
            Expr::col(("pref", "user_id")).equals(("p", "id")),
        )
        .and_where(crate::commands::path().eq("/rpc/save_readiness_task"))
        .and_where(
            Expr::col(("a", "internal"))
                .and(Expr::col(("a", "manager")).or(Expr::col(("a", "client")))),
        )
        .and_where(Expr::col(("t", "id")).eq(crate::commands::setting_uuid(
            "luminovia.readiness_notice_task",
        )))
        .and_where(Expr::col(("t", "archived_at")).is_null())
        .and_where(Expr::col(("t", "completed_at")).is_null())
        .and_where(Expr::from(Func::coalesce([
            Expr::col(("pref", "reminders")),
            Expr::val(true),
        ])))
        .take()
}
