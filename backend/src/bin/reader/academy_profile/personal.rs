use crate::commands::path;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn academy_personal_actor() -> SelectStatement {
    let expires =
        Expr::from(Func::cust("pg_catalog.statement_timestamp")).lt(Expr::col(("a", "expires_at")));
    Query::select()
        .column(("a", "id"))
        .from_as(("private", "academy_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).equals(("a", "id")),
        )
        .and_where(Expr::col(("u", "email_confirmed_at")).is_not_null())
        .and_where(
            Func::cust("nullif")
                .arg(Expr::col(("u", "email")))
                .arg("")
                .is_not_null(),
        )
        .and_where(
            path().eq("/rpc/academy_personal_settings").or(path()
                .is_in([
                    "/rpc/academy_save_display_name",
                    "/rpc/academy_save_appearance",
                ])
                .and(expires)),
        )
        .take()
}

pub(super) fn academy_personal_current() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "display_name"),
            ("p", "locale"),
            ("u", "theme"),
            ("u", "version"),
        ])
        .from_as(("private", "academy_personal_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "account_ui_preferences"),
            "u",
            Expr::col(("u", "user_id")).equals(("p", "id")),
        )
        .take()
}
