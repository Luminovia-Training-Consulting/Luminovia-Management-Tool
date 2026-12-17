//! Bind deliveries to a newly created occurrence and, for push, the exact consent generation.
use super::install;
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

pub(super) fn views(out: &mut impl Write) -> io::Result<()> {
    let occurrence = Query::select()
        .expr(1)
        .from_as(("private", "relay_due_rows"), "n")
        .and_where(Expr::col(("n", "id")).equals(("o", "notification_id")))
        .and_where(Expr::col(("n", "created_at")).equals(("o", "occurrence_at")))
        .take();
    let current_device = Query::select()
        .expr(1)
        .from_as(("private", "relay_due_devices"), "d")
        .and_where(Expr::col(("d", "notification_id")).equals(("o", "notification_id")))
        .and_where(Expr::col(("d", "id")).equals(("o", "subscription_id")))
        .and_where(Expr::col(("d", "consent_generation")).equals(("o", "subscription_generation")))
        .take();
    let mut due = Query::select();
    due.columns(["notification_id", "occurrence_at"])
        .and_where(Expr::exists(occurrence));
    let email = due
        .clone()
        .from_as(("private", "notification_email_outbox"), "o")
        .take();
    let push = due
        .columns(["subscription_id", "subscription_generation"])
        .from_as(("private", "notification_push_outbox"), "o")
        .and_where(Expr::exists(current_device))
        .take();
    install(
        out,
        "due_email",
        email,
        "insert(notification_id,occurrence_at)",
    )?;
    install(
        out,
        "due_push",
        push,
        "insert(notification_id,occurrence_at,subscription_id,subscription_generation)",
    )
}
