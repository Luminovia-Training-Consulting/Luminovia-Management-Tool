//! Push device credentials scoped to a leased relay message.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn statement() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "device_token"),
            ("s", "endpoint"),
            ("s", "p256dh"),
            ("s", "auth_secret"),
        ])
        .from_as(("private", "relay_message"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("private", "notification_push_outbox"),
            "b",
            Expr::col(("b", "id")).equals(("m", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "push_subscriptions"),
            "s",
            Expr::col(("s", "id")).equals(("b", "subscription_id")).and(
                Expr::col(("s", "active")).and(
                    Expr::col(("s", "consent_generation")).equals(("b", "subscription_generation")),
                ),
            ),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "notifications"),
            "n",
            Expr::col(("n", "id"))
                .equals(("m", "notification_id"))
                .and(Expr::col(("n", "user_id")).equals(("s", "user_id"))),
        )
        .and_where(
            Expr::col(("s", "expires_at"))
                .is_null()
                .or(Expr::col(("s", "expires_at")).gt(sea_query::Func::cust("now"))),
        )
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "push_configuration"))
                .and_where(Expr::col("enabled"))
                .take(),
        ))
        .take()
}
