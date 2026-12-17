use crate::commands::setting;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

fn permission(predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "relay_scope"), "s")
            .and_where(predicate)
            .take(),
    )
}
fn update_outbox(table: &'static str, extra: &[&'static str], gate: Expr) -> SelectStatement {
    Query::select()
        .columns([
            "id",
            "state",
            "available_at",
            "attempts",
            "lease_token",
            "lease_until",
            "last_outcome",
            "finished_at",
            "error_code",
        ])
        .columns(extra.iter().copied())
        .from(("private", table))
        .and_where(gate)
        .take()
}
pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
    let operation = Expr::col(("s", "operation"));
    let internal = Expr::col(("s", "internal"));
    let config = Query::select()
        .expr(1)
        .from(("private", "relay_config"))
        .and_where(Expr::col("smtp_enabled"))
        .and_where(Expr::col("configured"))
        .take();
    let email_lease = operation.clone().eq("lease_email").and(
        internal.clone().or(Expr::col(("s", "licence"))
            .eq("active")
            .and(Expr::col(("s", "release_commit")).is_not_null())
            .and(Expr::exists(config))),
    );
    let email_existing = operation
        .clone()
        .is_in(["finish_email", "prepare_email", "authorize_email"])
        .and(Expr::col(("notification_email_outbox", "id")).equals(("s", "target")))
        .and(Expr::col(("notification_email_outbox", "lease_token")).equals(("s", "token")));
    let push_existing = operation
        .clone()
        .is_in(["finish_push", "prepare_push"])
        .and(Expr::col(("notification_push_outbox", "id")).equals(("s", "target")))
        .and(Expr::col(("notification_push_outbox", "lease_token")).equals(("s", "token")));
    let push = internal.and(operation.clone().eq("lease_push").or(push_existing));
    let subscription = Query::select()
        .expr(1)
        .from_as(("private", "relay_push"), "delivery")
        .and_where(Expr::col(("delivery", "state")).eq("sending"))
        .and_where(Expr::col(("delivery", "subscription_id")).equals(("push_subscriptions", "id")))
        .and_where(
            Expr::col(("delivery", "subscription_generation"))
                .equals(("push_subscriptions", "consent_generation"))
                .or(Expr::col(("push_subscriptions", "active")).not().and(
                    Expr::col(("push_subscriptions", "consent_generation"))
                        .cast_as("text")
                        .eq(setting("luminovia.relay_advance")),
                )),
        )
        .take();
    vec![
        (
            "email",
            update_outbox(
                "notification_email_outbox",
                &["academy_release_commit", "academy_authorized_at"],
                permission(email_lease.or(email_existing)),
            ),
            "select,update(state,available_at,attempts,lease_token,lease_until,last_outcome,finished_at,error_code,academy_authorized_at)",
        ),
        (
            "push",
            update_outbox(
                "notification_push_outbox",
                &["subscription_id", "subscription_generation"],
                permission(push),
            ),
            "select,update(state,available_at,attempts,lease_token,lease_until,last_outcome,finished_at,error_code)",
        ),
        (
            "subscriptions",
            Query::select()
                .columns(["id", "active", "updated_at", "consent_generation"])
                .from(("private", "push_subscriptions"))
                .and_where(permission(operation.eq("finish_push")))
                .and_where(Expr::exists(subscription))
                .take(),
            "select,update(active,updated_at,consent_generation)",
        ),
    ]
}
