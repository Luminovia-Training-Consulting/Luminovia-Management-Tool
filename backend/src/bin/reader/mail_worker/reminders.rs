//! Only internal installations can run reminder refreshes.
use super::install;
use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Query, SelectStatement};
use std::io::{self, Write};

pub(super) const DEFAULT_ROLES: [&str; 6] = [
    "owner",
    "admin",
    "management",
    "lecturer",
    "senior_lecturer",
    "client",
];

pub(super) fn refresh(operations: &[&str]) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "relay_scope"))
            .and_where(Expr::col("internal"))
            .and_where(Expr::col("operation").is_in(operations.iter().copied()))
            .take(),
    )
}

fn email() -> SelectStatement {
    let confirmed = Query::select()
        .expr(1)
        .from_as(("public", "profiles"), "p")
        .join_as(
            InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).equals(("p", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "notification_preferences"),
            "n",
            Expr::col(("n", "user_id")).equals(("p", "id")),
        )
        .and_where(Expr::col(("p", "id")).equals(("delivery_preferences", "user_id")))
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("u", "email_confirmed_at")).is_not_null())
        .and_where(Expr::col(("n", "reminders")))
        .take();
    let default_role = Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "r")
        .and_where(Expr::col(("r", "user_id")).equals(("delivery_preferences", "user_id")))
        .and_where(Expr::col(("r", "role")).is_in(DEFAULT_ROLES))
        .take();
    Query::select()
        .columns(["user_id", "last_reminder_scan_at"])
        .from(("private", "delivery_preferences"))
        .and_where(refresh(&["refresh_email"]))
        .and_where(Expr::exists(confirmed))
        .and_where(
            Expr::col("email_enabled")
                .or(Expr::col("version").eq(1).and(Expr::exists(default_role))),
        )
        .take()
}

fn push() -> SelectStatement {
    let enabled = Query::select()
        .expr(1)
        .from(("private", "push_configuration"))
        .and_where(Expr::col("enabled"))
        .take();
    let active = Query::select()
        .expr(1)
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "id")).equals(("notification_preferences", "user_id")))
        .and_where(Expr::col(("p", "active")))
        .take();
    Query::select()
        .column("user_id")
        .from(("private", "notification_preferences"))
        .and_where(refresh(&["refresh_push"]))
        .and_where(Expr::col("reminders"))
        .and_where(Expr::exists(enabled))
        .and_where(Expr::exists(active))
        .take()
}

pub(super) fn views(out: &mut impl Write) -> io::Result<()> {
    let eligible = Query::select()
        .column("user_id")
        .from(("private", "relay_reminder_push"))
        .take();
    let devices = Query::select()
        .columns(["user_id", "id", "last_reminder_scan_at"])
        .from(("private", "push_subscriptions"))
        .and_where(Expr::col("active"))
        .and_where(Expr::col("expires_at").gt(Func::cust("pg_catalog.now")))
        .and_where(Expr::col("user_id").in_subquery(eligible))
        .take();
    install(
        out,
        "reminder_email",
        email(),
        "select,update(last_reminder_scan_at)",
    )?;
    install(out, "reminder_push", push(), "select,update(user_id)")?;
    install(
        out,
        "reminder_devices",
        devices,
        "select,update(last_reminder_scan_at)",
    )
}
