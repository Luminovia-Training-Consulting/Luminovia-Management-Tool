use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn statement() -> SelectStatement {
    Query::select()
        .columns([
            ("n", "id"),
            ("n", "user_id"),
            ("n", "resource_id"),
            ("n", "kind"),
            ("p", "locale"),
            ("u", "email"),
            ("box", "assignment_change_state"),
            ("d", "time_zone"),
            ("d", "quiet_start"),
            ("d", "quiet_end"),
            ("d", "email_enabled"),
            ("d", "version"),
        ])
        .expr_as(Expr::col(("f", "user_id")).is_not_null(), "has_preferences")
        .columns([
            ("f", "delivery_channels"),
            ("f", "chat"),
            ("f", "events"),
            ("f", "invoices"),
            ("f", "reminders"),
            ("f", "forum"),
            ("f", "job_updates"),
            ("box", "academy_release_commit"),
            ("scope", "release_commit"),
            ("scope", "licence"),
        ])
        .expr_as(super::recipient_facts::operational(), "operational")
        .expr_as(super::recipient_facts::participant(), "participant")
        .expr_as(super::recipient_facts::owner_invoice(), "owner_invoice")
        .expr_as(Expr::val(false), "upcoming")
        .expr_as(Expr::val(false), "expiring")
        .expr_as(super::recipient_facts::unmuted(), "unmuted")
        .expr_as(Expr::val(false), "available")
        .expr_as(super::recipient_facts::mail_duplicate(), "mail_duplicate")
        .expr_as(super::recipient_facts::push_duplicate(), "push_duplicate")
        .expr_as(Expr::val(None::<String>).cast_as("text"), "contract_end")
        .expr_as(super::recipient_facts::reminder_start(), "reminder_start")
        .expr_as(Expr::col(("offer", "id")).is_not_null(), "published_offer")
        .expr_as(Expr::col(("offer", "claim_deadline")), "offer_deadline")
        .expr_as(
            Expr::col(("agreement", "effective_from")).cast_as("text"),
            "contract_start_at",
        )
        .expr_as(
            Expr::col(("agreement", "expires_at")).cast_as("text"),
            "contract_expires_at",
        )
        .expr_as(super::recipient_facts::recipient_roles(), "recipient_roles")
        .from_as(("private", "relay_message"), "box")
        .join_as(
            JoinType::InnerJoin,
            ("public", "notifications"),
            "n",
            Expr::col(("n", "id"))
                .equals(("box", "notification_id"))
                .and(Expr::col(("n", "created_at")).equals(("box", "occurrence_at"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "contracts"),
            "agreement",
            Expr::col(("n", "kind"))
                .eq("contract_expiring")
                .and(Expr::col(("agreement", "id")).equals(("n", "resource_id")))
                .and(Expr::col(("agreement", "user_id")).equals(("n", "user_id")))
                .and(Expr::col(("agreement", "status")).eq("active"))
                .and(Expr::col(("agreement", "revoked_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "jobs"),
            "offer",
            Expr::col(("n", "kind"))
                .is_in(["job_matching", "job_reopened"])
                .and(Expr::col(("offer", "id")).equals(("n", "resource_id")))
                .and(Expr::col(("offer", "status")).eq("published")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("n", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "email_confirmed_at")).is_not_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "delivery_preferences"),
            "d",
            Expr::col(("d", "user_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "notification_preferences"),
            "f",
            Expr::col(("f", "user_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "relay_scope"),
            "scope",
            Expr::val(true),
        )
        .take()
}
