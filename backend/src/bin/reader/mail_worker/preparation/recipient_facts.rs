use super::super::reminders::DEFAULT_ROLES;
use sea_query::JoinType::InnerJoin;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn roles() -> SelectStatement {
    Query::select()
        .from_as(("public", "user_roles"), "r")
        .and_where(c("r", "user_id").equals(("n", "user_id")))
        .take()
}
pub(super) fn operational() -> Expr {
    Expr::exists(
        roles()
            .expr(1)
            .and_where(c("r", "role").is_in(DEFAULT_ROLES))
            .take(),
    )
}
pub(super) fn participant() -> Expr {
    Expr::exists(
        roles()
            .expr(1)
            .and_where(c("r", "role").eq("participant"))
            .take(),
    )
    .and(
        Expr::exists(
            roles()
                .expr(1)
                .and_where(c("r", "role").ne("participant"))
                .take(),
        )
        .not(),
    )
}
pub(super) fn owner_invoice() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("public", "invoices"))
            .and_where(Expr::col("id").equals(("n", "resource_id")))
            .and_where(Expr::col("user_id").equals(("n", "user_id")))
            .take(),
    )
}
pub(super) fn unmuted() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "messages"), "m")
            .join_as(
                InnerJoin,
                ("public", "chat_members"),
                "cm",
                c("cm", "room_id")
                    .equals(("m", "room_id"))
                    .and(c("cm", "user_id").equals(("n", "user_id"))),
            )
            .and_where(c("m", "id").equals(("n", "resource_id")))
            .and_where(c("m", "deleted_at").is_null())
            .and_where(c("cm", "removed_at").is_null())
            .and_where(c("cm", "muted").not())
            .take(),
    )
}
pub(super) fn mail_duplicate() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "course_offer_mail_publications"))
            .and_where(Expr::col("job_id").equals(("n", "resource_id")))
            .take(),
    )
}
pub(super) fn push_duplicate() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "notifications"), "pub")
            .join_as(
                InnerJoin,
                ("private", "notification_push_outbox"),
                "delivery",
                c("delivery", "notification_id").equals(("pub", "id")),
            )
            .and_where(c("pub", "user_id").equals(("n", "user_id")))
            .and_where(c("pub", "kind").eq("course_offer_published"))
            .and_where(c("pub", "resource_id").equals(("n", "resource_id")))
            .and_where(c("delivery", "subscription_id").equals(("box", "subscription_id")))
            .take(),
    )
}
pub(super) fn reminder_start() -> Expr {
    Expr::from(
        Query::select()
            .column(("a", "starts_at"))
            .from_as(("public", "assignment_sessions"), "a")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                c("c", "id").equals(("a", "claim_id")),
            )
            .and_where(c("n", "kind").eq("session_reminder"))
            .and_where(c("a", "id").equals(("n", "resource_id")))
            .and_where(c("c", "lecturer_id").equals(("n", "user_id")))
            .and_where(c("c", "status").eq("confirmed"))
            .and_where(c("a", "released_at").is_null())
            .take(),
    )
}
pub(super) fn recipient_roles() -> Expr {
    let query = roles()
        .expr(c("r", "role").cast_as("text"))
        .and_where(c("scope", "internal"))
        .take();
    Func::cust("ARRAY")
        .arg(Expr::SubQuery(None, Box::new(query.into())))
        .into()
}
