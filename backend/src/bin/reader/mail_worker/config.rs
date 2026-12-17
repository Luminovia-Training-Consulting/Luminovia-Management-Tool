//! Relay transport settings and administrator connection test scope.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn config() -> SelectStatement {
    Query::select()
        .columns(["version", "smtp_enabled", "imap_enabled"])
        .expr_as(Expr::col("smtp_secret_id").is_not_null(), "configured")
        .from(("private", "mail_transport_settings"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "relay_scope"))
                .take(),
        ))
        .take()
}
pub(super) fn admin() -> SelectStatement {
    Query::select()
        .column(("t", "id"))
        .from_as(("private", "relay_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "mail_connection_tests"),
            "t",
            Expr::col(("t", "id")).equals(("s", "target")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("t", "requested_by"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "email_confirmed_at")).is_not_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "r",
            Expr::col(("r", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("r", "role")).eq("admin")),
        )
        .and_where(Expr::col(("s", "operation")).eq("claim"))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("public", "role_permissions"))
                .and_where(Expr::col("role").eq("admin"))
                .and_where(Expr::col("permission").eq("courses.manage"))
                .take(),
        ))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("public", "role_permissions"))
                .and_where(Expr::col("role").eq("admin"))
                .and_where(Expr::col("permission").eq("mail.settings.manage"))
                .take(),
        ))
        .take()
}
