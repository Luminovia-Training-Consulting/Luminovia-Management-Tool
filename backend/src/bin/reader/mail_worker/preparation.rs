use std::io::{self, Write};

mod device {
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
                        Expr::col(("s", "consent_generation"))
                            .equals(("b", "subscription_generation")),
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
}
mod heading {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

    pub(super) fn statement() -> SelectStatement {
        let mut assignment_change = Query::select()
            .column(("j", "title"))
            .expr_as(Expr::val(None::<String>).cast_as("uuid"), "job_id")
            .from_as(("private", "relay_recipient"), "n")
            .join_as(
                JoinType::InnerJoin,
                ("private", "assignment_change_requests"),
                "x",
                Expr::col(("x", "id")).equals(("n", "resource_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("x", "claim_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .and_where(Expr::col(("n", "kind")).eq("assignment_change"))
            .and_where(Expr::col(("n", "assignment_change_state")).is_not_null())
            .take();
        let enrolled_course = Query::select()
            .column(("t", "title"))
            .expr(Expr::val(None::<String>).cast_as("uuid"))
            .from_as(("private", "relay_recipient"), "n")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("n", "resource_id"))
                    .and(Expr::col(("r", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_enrolments"),
                "e",
                Expr::col(("e", "course_run_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("e", "user_id")).equals(("n", "user_id")))
                    .and(Expr::col(("e", "status")).eq("enrolled")),
            )
            .and_where(
                Expr::col(("n", "kind"))
                    .is_in(["academy_course_enrolled", "course_schedule_changed"]),
            )
            .take();
        let claim_job = Query::select()
            .column(("j", "title"))
            .column(("j", "id"))
            .from_as(("private", "relay_recipient"), "n")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "lecturer_id")).equals(("n", "user_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .and_where(
                Expr::col(("n", "kind"))
                    .is_in(["claim_confirmed", "claim_cancelled"])
                    .and(Expr::col(("c", "id")).equals(("n", "resource_id")))
                    .or(Expr::col(("n", "kind"))
                        .eq("session_reminder")
                        .and(Expr::exists(
                            Query::select()
                                .expr(Expr::val(1))
                                .from_as(("public", "assignment_sessions"), "a")
                                .and_where(Expr::col(("a", "id")).equals(("n", "resource_id")))
                                .and_where(Expr::col(("a", "claim_id")).equals(("c", "id")))
                                .take(),
                        ))),
            )
            .take();
        let matching_job = Query::select()
            .column(("j", "title"))
            .column(("j", "id"))
            .from_as(("private", "relay_recipient"), "n")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("n", "resource_id")),
            )
            .and_where(Expr::col(("n", "kind")).is_in(["job_matching", "job_reopened"]))
            .take();
        assignment_change
            .union(UnionType::All, enrolled_course)
            .union(UnionType::All, claim_job)
            .union(UnionType::All, matching_job)
            .take()
    }
}
mod message {
    use sea_query::JoinType::InnerJoin;
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement, UnionType};

    fn delivery(table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .columns([
                (alias, "id"),
                (alias, "notification_id"),
                (alias, "occurrence_at"),
            ])
            .from_as(("private", "relay_scope"), "s")
            .join_as(
                InnerJoin,
                ("private", table),
                alias,
                Expr::col((alias, "id"))
                    .equals(("s", "target"))
                    .and(Expr::col((alias, "lease_token")).equals(("s", "token"))),
            )
            .and_where(Expr::col((alias, "lease_until")).gt(Func::cust("now")))
            .take()
    }
    pub(super) fn statement() -> SelectStatement {
        let operation = Expr::col(("s", "operation"));
        let mut email = delivery("notification_email_outbox", "e");
        email
            .columns([
                ("e", "academy_release_commit"),
                ("e", "assignment_change_state"),
            ])
            .expr_as(
                Expr::val(Option::<String>::None).cast_as("uuid"),
                "subscription_id",
            )
            .and_where(
                operation
                    .clone()
                    .eq("prepare_email")
                    .and(Expr::col(("e", "state")).eq("leased"))
                    .or(operation
                        .clone()
                        .eq("authorize_email")
                        .and(Expr::col(("s", "internal")).not())
                        .and(Expr::col(("e", "state")).eq("sending"))
                        .and(Expr::col(("e", "academy_authorized_at")).is_null())),
            );
        let push = delivery("notification_push_outbox", "p")
            .expr(Expr::val(Option::<String>::None))
            .expr(Expr::val(Option::<String>::None))
            .column(("p", "subscription_id"))
            .and_where(Expr::col(("s", "internal")))
            .and_where(operation.eq("prepare_push"))
            .and_where(Expr::col(("p", "state")).eq("leased"))
            .take();
        email.union(UnionType::All, push).take()
    }
}
mod recipient {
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
}
mod recipient_facts {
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
}
pub(super) fn views(out: &mut impl Write) -> io::Result<()> {
    for (name, query) in [
        ("message", message::statement()),
        ("recipient", recipient::statement()),
        ("device", device::statement()),
        ("heading", heading::statement()),
    ] {
        super::install(out, name, query, "select")?;
    }
    Ok(())
}

#[test]
fn preparation_keeps_legacy_placeholders_and_exact_message_scope() {
    use sea_query::PostgresQueryBuilder;
    let recipient = recipient::statement().to_string(PostgresQueryBuilder);
    for expected in [
        r#"FALSE AS "upcoming", FALSE AS "expiring""#,
        r#"FALSE AS "available""#,
        r#"AS "contract_end""#,
        r#"AS "contract_start_at""#,
        r#"AS "contract_expires_at""#,
        r#""n"."created_at" = "box"."occurrence_at""#,
        r#""scope"."internal""#,
    ] {
        assert!(recipient.contains(expected), "missing {expected}");
    }
    let message = message::statement().to_string(PostgresQueryBuilder);
    assert_eq!(message.matches(" UNION ALL ").count(), 1);
    assert!(message.contains(r#""e"."academy_authorized_at" IS NULL"#));
    let heading = heading::statement().to_string(PostgresQueryBuilder);
    assert_eq!(heading.matches(" UNION ALL ").count(), 3);
    assert!(heading.contains(r#"AS "job_id""#));
}
