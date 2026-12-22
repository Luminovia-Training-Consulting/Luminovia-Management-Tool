mod config {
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
}
mod config_writes {
    use sea_query::extension::postgres::PgExpr;
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    fn exists(query: SelectStatement) -> Expr {
        Expr::exists(query)
    }

    pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
        let claim_scope = Query::select()
            .expr(Expr::val(1))
            .from(("private", "relay_scope"))
            .and_where(Expr::col("operation").eq("claim"))
            .take();
        let target_scope = Query::select()
            .column("target")
            .from(("private", "relay_scope"))
            .and_where(Expr::col("operation").is_in(["claim", "complete"]))
            .take();
        let test_requesters = Query::select()
            .column("requested_by")
            .from(("private", "relay_test"))
            .take();
        let audit_rows = Query::select()
            .columns(["requested_by", "settings_version"])
            .expr(Expr::col("protocol").concatenate("_tested"))
            .from(("private", "relay_test"))
            .and_where(Expr::col("status").is_in(["failed", "succeeded"]))
            .take();
        let activity_scope = Query::select()
            .expr(Expr::val(1))
            .from(("private", "relay_scope"))
            .and_where(Expr::col("operation").eq("activity"))
            .take();

        vec![
            (
                "installation",
                Query::select()
                    .column("singleton")
                    .from(("private", "installation_identity"))
                    .and_where(Expr::col("singleton"))
                    .and_where(exists(claim_scope))
                    .take(),
                "select,update(singleton)",
            ),
            (
                "test",
                Query::select()
                    .columns([
                        "id",
                        "protocol",
                        "requested_by",
                        "status",
                        "settings_version",
                        "expires_at",
                        "finished_at",
                        "error_code",
                    ])
                    .from(("private", "mail_connection_tests"))
                    .and_where(Expr::col("id").in_subquery(target_scope))
                    .take(),
                "select,update(status,error_code,finished_at)",
            ),
            (
                "profile",
                Query::select()
                    .column("id")
                    .from(("public", "profiles"))
                    .and_where(Expr::col("active"))
                    .and_where(Expr::col("id").in_subquery(test_requesters.clone()))
                    .take(),
                "select,update(id)",
            ),
            (
                "roles",
                Query::select()
                    .columns(["role", "user_id"])
                    .from(("public", "user_roles"))
                    .and_where(Expr::col("user_id").in_subquery(test_requesters))
                    .take(),
                "select,update(user_id)",
            ),
            (
                "audit",
                Query::select()
                    .columns(["actor_id", "settings_version", "action", "details"])
                    .from(("private", "mail_configuration_audit"))
                    .and_where(
                        Expr::tuple([
                            Expr::col("actor_id"),
                            Expr::col("settings_version"),
                            Expr::col("action"),
                        ])
                        .in_subquery(audit_rows),
                    )
                    .take(),
                "insert",
            ),
            (
                "activity",
                Query::select()
                    .columns(["id", "action", "created_at"])
                    .from(("private", "administration_activity"))
                    .and_where(exists(activity_scope))
                    .and_where(Expr::col("action").is_in([
                        "mail.auth.accepted",
                        "mail.auth.failed",
                        "mail.auth.uncertain",
                    ]))
                    .take(),
                "insert",
            ),
        ]
    }
}
mod credentials {
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

    fn decrypted(field: &'static str) -> Expr {
        Expr::col(("v", "decrypted_secret"))
            .cast_as("jsonb")
            .binary(PgBinOper::CastJsonField, Expr::val(field))
    }

    fn active_test(protocol: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "mail_connection_tests"), "t")
                .and_where(Expr::col(("t", "id")).equals(("s", "target")))
                .and_where(Expr::col(("t", "settings_version")).equals(("c", "version")))
                .and_where(Expr::col(("t", "status")).eq("running"))
                .and_where(Expr::col(("t", "protocol")).eq(protocol))
                .and_where(Expr::col(("t", "expires_at")).gt(sea_query::Func::cust("now")))
                .take(),
        )
    }

    pub(super) fn statement() -> SelectStatement {
        let admin = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "relay_admin"))
                .take(),
        );
        let mut smtp = Query::select()
            .column(("c", "version"))
            .expr_as(Expr::col(("c", "smtp_host")), "host")
            .expr_as(Expr::col(("c", "smtp_port")), "port")
            .expr_as(Expr::col(("c", "smtp_security")), "security")
            .expr_as(Expr::col(("c", "smtp_sender_email")), "sender_email")
            .expr_as(Expr::col(("c", "smtp_sender_name")), "sender_name")
            .expr_as(decrypted("username"), "username")
            .expr_as(decrypted("password"), "password")
            .from_as(("private", "relay_scope"), "s")
            .join_as(
                JoinType::CrossJoin,
                ("private", "mail_transport_settings"),
                "c",
                Expr::val(true),
            )
            .join_as(
                JoinType::InnerJoin,
                ("vault", "decrypted_secrets"),
                "v",
                Expr::col(("v", "id")).equals(("c", "smtp_secret_id")),
            )
            .and_where(Expr::col(("c", "singleton")))
            .and_where(Expr::col(("c", "smtp_enabled")))
            .and_where(
                Expr::col(("s", "operation"))
                    .eq("transport")
                    .and(Expr::col(("s", "licence")).is_in(["active", "grace"]))
                    .or(Expr::col(("s", "operation"))
                        .eq("claim")
                        .and(
                            Expr::col(("s", "internal"))
                                .or(Expr::col(("s", "licence")).eq("active").and(admin)),
                        )
                        .and(active_test("smtp"))),
            )
            .take();
        let imap = Query::select()
            .column(("c", "version"))
            .expr_as(Expr::col(("c", "imap_host")), "host")
            .expr_as(Expr::col(("c", "imap_port")), "port")
            .expr_as(Expr::col(("c", "imap_security")), "security")
            .expr(Expr::val(None::<String>))
            .expr(Expr::val(None::<String>))
            .expr_as(decrypted("username"), "username")
            .expr_as(decrypted("password"), "password")
            .from_as(("private", "relay_scope"), "s")
            .join_as(
                JoinType::CrossJoin,
                ("private", "mail_transport_settings"),
                "c",
                Expr::val(true),
            )
            .join_as(
                JoinType::InnerJoin,
                ("vault", "decrypted_secrets"),
                "v",
                Expr::col(("v", "id")).equals(("c", "imap_secret_id")),
            )
            .and_where(Expr::col(("c", "singleton")))
            .and_where(Expr::col(("c", "imap_enabled")))
            .and_where(Expr::col(("s", "operation")).eq("claim"))
            .and_where(Expr::col(("s", "internal")))
            .and_where(active_test("imap"))
            .take();
        smtp.union(UnionType::All, imap).take()
    }
}
mod delivery_writes {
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
            .and_where(
                Expr::col(("delivery", "subscription_id")).equals(("push_subscriptions", "id")),
            )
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
}
#[path = "mail_worker/preparation.rs"]
mod preparation;
mod reminder_channels {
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
}
mod reminder_delivery {
    //! Newly inserted reminders stay visible to their creating transaction only.
    use super::{install, reminders::refresh};
    use sea_query::{Expr, ExprTrait, Func, Query};
    use std::io::{self, Write};

    pub(super) fn views(out: &mut impl Write, login: &str) -> io::Result<()> {
        let kinds = Expr::col("kind").is_in([
            "task_due",
            "session_reminder",
            "qualification_expiring",
            "contract_expiring",
            "course_start_lecturer_reminder",
            "course_start_company_reminder",
        ]);
        let operation = refresh(&["refresh_email", "refresh_push"]);
        let recipients = |table: &'static str| {
            Expr::col("user_id").in_subquery(
                Query::select()
                    .column("user_id")
                    .from(("private", table))
                    .take(),
            )
        };
        let insert = Query::select()
            .columns(["user_id", "kind", "resource_id", "id", "created_at"])
            .from(("public", "notifications"))
            .and_where(kinds.clone())
            .and_where(recipients("relay_reminder_email").or(recipients("relay_reminder_push")))
            .and_where(operation.clone())
            .take();
        install(
            out,
            "reminder_insert",
            insert,
            "insert(user_id,kind,resource_id),select(id)",
        )?;
        writeln!(
            out,
            "comment on view private.relay_reminder_insert is 'Luminovia Rust reminders v1 {login}';"
        )?;
        let xid =
            Expr::from(Func::cust("pg_catalog.pg_current_xact_id_if_assigned")).cast_as("xid");
        let due = Query::select()
            .columns(["id", "user_id", "created_at"])
            .from(("public", "notifications"))
            .and_where(Expr::col("xmin").eq(xid))
            .and_where(Expr::col("created_at").eq(Func::cust("pg_catalog.transaction_timestamp")))
            .and_where(
                Expr::custom_keyword("SESSION_USER")
                    .eq(Expr::val(login.to_owned()).cast_as("name")),
            )
            .and_where(
                Expr::custom_keyword("CURRENT_USER").eq(Expr::val("service_role").cast_as("name")),
            )
            .and_where(operation)
            .and_where(kinds)
            .take();
        install(out, "due_rows", due, "select")
    }

    #[test]
    fn reminder_deliveries_are_scoped_to_the_current_transaction_and_device() {
        let mut buffer = Vec::new();
        views(&mut buffer, "fixture_worker").unwrap();
        super::reminder_outbox::views(&mut buffer).unwrap();
        let sql = String::from_utf8(buffer).unwrap();
        for guard in [
            "pg_current_xact_id_if_assigned",
            "transaction_timestamp",
            "SESSION_USER",
            "fixture_worker",
            "refresh_email",
            "refresh_push",
            r#""n"."created_at" = "o"."occurrence_at""#,
            r#""d"."consent_generation" = "o"."subscription_generation""#,
        ] {
            assert!(sql.contains(guard), "missing reminder guard {guard}");
        }
        assert_eq!(sql.matches("with local check option").count(), 3);
    }
}
mod reminder_outbox {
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
            .and_where(
                Expr::col(("d", "consent_generation")).equals(("o", "subscription_generation")),
            )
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
}
mod reminders {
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
}
mod scope {
    use crate::commands::{setting, setting_uuid};
    use crate::worker_login::worker_session;
    use sea_query::JoinType::LeftJoin;
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    pub(super) fn statement(login: &str) -> SelectStatement {
        let internal = Expr::col(("i", "edition")).eq("internal");
        let matches = Expr::col(("v", "terms"))
            .binary(PgBinOper::CastJsonField, "release_commit")
            .eq(Expr::col(("a", "release_commit")));
        let period = setting("luminovia.relay_period");
        let now = || Func::cust("statement_timestamp");
        let active = period
            .clone()
            .eq("active")
            .and(Expr::col(("v", "expires_at")).gt(now()));
        let grace = period
            .clone()
            .eq("grace")
            .and(Expr::col(("v", "expires_at")).lte(now()))
            .and(Expr::col(("v", "grace_until")).gt(now()));
        let external = matches
            .clone()
            .and(Expr::col(("v", "starts_at")).lte(now()))
            .and(active.or(grace));
        Query::select()
            .expr_as(internal.clone(), "internal")
            .expr_as(
                Expr::case(internal, Expr::val("active")).case(external, period),
                "licence",
            )
            .column(("a", "release_commit"))
            .expr_as(setting("luminovia.relay_operation"), "operation")
            .expr_as(setting_uuid("luminovia.relay_target"), "target")
            .expr_as(setting_uuid("luminovia.relay_token"), "token")
            .columns([
                ("v", "starts_at"),
                ("v", "expires_at"),
                ("v", "grace_until"),
            ])
            .expr_as(matches, "release_matches")
            .from_as(("private", "installation_identity"), "i")
            .join_as(
                LeftJoin,
                ("private", "academy_course_access"),
                "a",
                Expr::col(("a", "installation_id")).equals(("i", "installation_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "installation_verified_licence"),
                "v",
                Expr::col(("v", "installation_id")).equals(("i", "installation_id")),
            )
            .and_where(Expr::col(("i", "singleton")))
            .and_where(
                Expr::col(("i", "installation_id"))
                    .eq(setting_uuid("luminovia.relay_installation")),
            )
            .and_where(worker_session(login))
            .take()
    }
}
// Dedicated relay/notification worker. No routes or authenticated grants.
use sea_query::{PostgresQueryBuilder, SelectStatement};
use std::io::{self, Write};

fn install(
    out: &mut impl Write,
    name: &'static str,
    query: SelectStatement,
    grants: &'static str,
) -> io::Result<()> {
    let rows = query.to_string(PostgresQueryBuilder);
    let check = if grants == "select" {
        ""
    } else {
        " with local check option"
    };
    writeln!(
        out,
        "create or replace view private.relay_{name} with (security_barrier=true) as {rows}{check};
revoke all on private.relay_{name} from public,anon,authenticated,service_role;
grant {grants} on private.relay_{name} to service_role;"
    )
}

pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    crate::worker_login::validate_login(login)
        .map_err(|error| io::Error::new(error.kind(), "invalid mail worker login"))?;
    let preflight = crate::worker_login::mail(login);
    writeln!(
        out,
        "begin;
 set local search_path=pg_catalog;
 set local lock_timeout='5s';
 {preflight};"
    )?;
    let reads = [
        ("scope", scope::statement(login)),
        ("config", config::config()),
        ("admin", config::admin()),
        ("credentials", credentials::statement()),
    ];
    for (name, query) in reads {
        install(out, name, query, "select")?;
    }
    for (name, query, grants) in config_writes::statements()
        .into_iter()
        .chain(delivery_writes::statements())
    {
        install(out, name, query, grants)?;
    }
    writeln!(
        out,
        "comment on view private.relay_subscriptions is 'Luminovia Rust push relay v1 {login}';"
    )?;
    preparation::views(out)?;
    reminders::views(out)?;
    reminder_delivery::views(out, login)?;
    reminder_channels::views(out)?;
    reminder_outbox::views(out)?;
    super::delivery_events::install(out, login, true)?;
    super::activity_facts::worker_transitions::install(out, login, true)?;
    writeln!(out, "commit;")
}

#[test]
fn relay_credentials_and_delivery_keep_distinct_authorization() {
    use sea_query::PostgresQueryBuilder;
    let credentials = credentials::statement().to_string(PostgresQueryBuilder);
    let (smtp, imap) = credentials.split_once(" UNION ALL ").unwrap();
    assert!(smtp.contains(r#""private"."relay_admin""#));
    assert!(smtp.contains(r#""t"."protocol" = 'smtp'"#));
    assert!(imap.contains(r#""s"."internal""#));
    assert!(imap.contains(r#""t"."protocol" = 'imap'"#));
    assert!(!imap.contains("'transport'"));

    let writes = delivery_writes::statements();
    let subscriptions = writes[2].1.to_string(PostgresQueryBuilder);
    assert!(subscriptions.contains(
        r#""delivery"."subscription_generation" = "push_subscriptions"."consent_generation""#
    ));
    assert!(subscriptions.contains("'luminovia.relay_advance'"));
    let invalid = service_views(&mut Vec::new(), "service_role").unwrap_err();
    assert_eq!(invalid.to_string(), "invalid mail worker login");
}
