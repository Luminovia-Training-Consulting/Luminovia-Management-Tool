//! Channel preferences and current device consent for scoped reminder rows.
use super::{install, reminders::DEFAULT_ROLES};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query,
    extension::postgres::PgBinOper,
};
use std::io::{self, Write};

pub(super) fn views(out: &mut impl Write) -> io::Result<()> {
    let enabled = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "push_configuration"))
            .and_where(Expr::col("singleton"))
            .and_where(Expr::col("enabled"))
            .take(),
    );
    let recipient = Expr::col(("n", "user_id"));
    let roles = || {
        Query::select()
            .from_as(("public", "user_roles"), "r")
            .and_where(Expr::col(("r", "user_id")).equals(("n", "user_id")))
            .take()
    };
    let default_role = roles()
        .expr(1)
        .and_where(Expr::col(("r", "role")).is_in(DEFAULT_ROLES))
        .take();
    let verified = Query::select()
        .expr(1)
        .from(("auth", "users"))
        .and_where(Expr::col("id").eq(recipient.clone()))
        .and_where(Expr::col("email_confirmed_at").is_not_null())
        .take();
    let active = Query::select()
        .expr(1)
        .from(("public", "profiles"))
        .and_where(Expr::col("id").eq(recipient))
        .and_where(Expr::col("active"))
        .take();
    let channel = |key: &'static str| {
        Expr::col(("p", "delivery_channels"))
            .binary(PgBinOper::GetJsonField, key)
            .binary(PgBinOper::GetJsonField, "reminders")
    };
    let previous = roles()
        .expr(Expr::col(("r", "role")).cast_as("text"))
        .and_where(Expr::col(("d", "version")).eq(1))
        .and_where(crate::commands::distinct(
            Expr::col(("d", "email_enabled")),
            Expr::val(true),
        ))
        .take();
    let choices = Query::select()
        .columns([("n", "id"), ("d", "email_enabled"), ("d", "version")])
        .expr_as(Expr::exists(default_role), "default_role")
        .expr_as(Expr::exists(verified), "verified")
        .expr_as(Expr::exists(active), "active")
        .column(("p", "reminders"))
        .expr_as(enabled.clone(), "push_enabled")
        .expr_as(channel("email"), "email_choice")
        .expr_as(channel("push"), "push_choice")
        .expr_as(
            Func::cust("ARRAY").arg(Expr::SubQuery(None, Box::new(previous.into()))),
            "recipient_roles",
        )
        .from_as(("private", "relay_due_rows"), "n")
        .join_as(
            LeftJoin,
            ("private", "delivery_preferences"),
            "d",
            Expr::col(("d", "user_id")).equals(("n", "user_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "notification_preferences"),
            "p",
            Expr::col(("p", "user_id")).equals(("n", "user_id")),
        )
        .take();
    let devices = Query::select()
        .column(("s", "id"))
        .expr_as(Expr::col(("n", "id")), "notification_id")
        .column(("s", "consent_generation"))
        .from_as(("private", "relay_due_rows"), "n")
        .join_as(
            InnerJoin,
            ("private", "push_subscriptions"),
            "s",
            Expr::col(("s", "user_id"))
                .equals(("n", "user_id"))
                .and(Expr::col(("s", "active")))
                .and(Expr::col(("s", "expires_at")).gt(Func::cust("pg_catalog.now"))),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("n", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(enabled)
        .take();
    install(out, "due_choices", choices, "select")?;
    install(out, "due_devices", devices, "select")
}
