//! Privileged administration activity and mail diagnostics. Neither secret
//! UUIDs nor connection credentials are projected, including during writes.
use super::{Projection, commands::Commands};
use crate::commands::{path, scalar_field, setting};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
use std::io::{self, Write};

mod actor {
    //! Typed privileged activity actor facts.
    use crate::reader_scope::grant;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .take()
    }

    fn roles(roles: &[&'static str]) -> Expr {
        Expr::exists(
            one("private", "reader_roles", "r")
                .and_where(Expr::col(("r", "role")).is_in(roles.iter().copied()))
                .take(),
        )
    }

    fn administrator_permission(permission: &'static str) -> Expr {
        Expr::exists(
            one("public", "role_permissions", "r")
                .and_where(Expr::col(("r", "role")).eq("admin"))
                .and_where(Expr::col(("r", "permission")).eq(permission))
                .take(),
        )
    }

    pub(super) fn oversight_actor() -> SelectStatement {
        let can_clear = grant("audit.clear")
            .and(roles(&["owner", "admin"]))
            .and(Expr::col(("a", "writable")));
        let mail_access = grant("mail.settings.manage").and(
            Expr::col(("a", "edition"))
                .eq("internal")
                .or(roles(&["admin"])
                    .and(administrator_permission("courses.manage"))
                    .and(administrator_permission("mail.settings.manage"))),
        );
        let external = Expr::exists(
            one("auth", "users", "u")
                .and_where(Expr::col(("u", "id")).equals(("a", "id")))
                .and_where(Expr::col(("u", "email_confirmed_at")).is_not_null())
                .take(),
        )
        .and(Expr::exists(
            one("private", "reader_roles", "r")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "role_permissions"),
                    "p",
                    Expr::col(("p", "role")).equals(("r", "role")),
                )
                .and_where(Expr::col(("r", "role")).is_in(["admin", "management"]))
                .and_where(Expr::col(("p", "permission")).eq("courses.manage"))
                .take(),
        ));
        Query::select()
            .columns([("a", "id"), ("a", "edition"), ("a", "writable")])
            .expr_as(grant("audit.read"), "legacy")
            .expr_as(grant("audit.activity.read"), "activity")
            .expr_as(can_clear, "can_clear")
            .expr_as(grant("finance.manage"), "finance")
            .expr_as(grant("finance.gross.read"), "gross")
            .expr_as(grant("users.manage"), "users")
            .expr_as(grant("users.roles.manage"), "roles")
            .expr_as(roles(&["admin"]), "admin")
            .expr_as(roles(&["management"]), "management")
            .expr_as(mail_access, "mail")
            .from_as(("private", "paths_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_identity"),
                "i",
                Expr::col(("i", "id"))
                    .equals(("a", "id"))
                    .and(Expr::col(("i", "operational"))),
            )
            .and_where(Expr::col(("a", "edition")).eq("internal").or(external))
            .take()
    }

    #[test]
    fn oversight_actor_keeps_permission_and_external_license_role_requirements() {
        use sea_query::PostgresQueryBuilder;
        let sql = oversight_actor().to_string(PostgresQueryBuilder);
        for permission in [
            "audit.read",
            "audit.activity.read",
            "audit.clear",
            "finance.manage",
            "finance.gross.read",
            "users.manage",
            "users.roles.manage",
            "mail.settings.manage",
            "courses.manage",
        ] {
            assert!(sql.contains(permission), "missing permission {permission}");
        }
        assert!(sql.contains("email_confirmed_at"));
        assert!(sql.contains("paths_actor") && sql.contains("reader_identity"));
        assert!(sql.contains("writable") && sql.contains("can_clear"));
    }
}
mod failures {
    use crate::commands::scalar_field;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn oversight_failures() -> SelectStatement {
        let confirmed = Expr::col(("u", "email_confirmed_at")).is_not_null();
        let recipient: Expr = Expr::case(
            Expr::col(("p", "active")).and(confirmed.clone()),
            Expr::col(("u", "email")),
        )
        .finally(Expr::val(Option::<String>::None))
        .into();
        Query::select()
            .columns([
                ("d", "id"),
                ("d", "state"),
                ("d", "created_at"),
                ("d", "finished_at"),
                ("d", "error_code"),
                ("n", "kind"),
                ("p", "active"),
            ])
            .expr_as(confirmed, "confirmed")
            .expr_as(recipient, "recipient")
            .expr_as(
                Expr::col(("n", "created_at")).equals(("d", "occurrence_at")),
                "same_occurrence",
            )
            .from_as(("private", "notification_email_outbox"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("public", "notifications"),
                "n",
                Expr::col(("n", "id")).equals(("d", "notification_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("n", "user_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id")).equals(("p", "id")),
            )
            .and_where(Expr::col(("d", "state")).is_in(["failed", "uncertain"]))
            .and_where(Expr::col(("d", "finished_at")).is_not_null())
            .and_where(scalar_field("oversight_actor", "mail"))
            .and_where(Expr::col(("n", "kind")).is_in(crate::channels::course_mail_kinds()))
            .take()
    }

    pub(super) fn oversight_retries() -> SelectStatement {
        Query::select()
            .column(("r", "outbox_id"))
            .from_as(("private", "course_mail_delivery_retries"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "oversight_failures"),
                "f",
                Expr::col(("f", "id")).equals(("r", "outbox_id")),
            )
            .take()
    }

    #[test]
    fn failure_recipient_requires_an_active_confirmed_user() {
        let sql = oversight_failures().to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.contains(r#"(CASE WHEN ("p"."active" AND "u"."email_confirmed_at" IS NOT NULL) THEN "u"."email" ELSE NULL END) AS "recipient""#), "{sql}");
        assert!(sql.contains(r#"LEFT JOIN "auth"."users""#));
        assert!(sql.contains(r#"SELECT "mail" FROM "private"."oversight_actor""#));
    }
}
mod invites {
    //! Stale invitation delivery cases visible to mail oversight.
    use crate::commands::setting;
    use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Query, SelectStatement};

    fn stale() -> Expr {
        let cutoff = Expr::from(
            Func::cust("NULLIF")
                .arg(setting("luminovia.invite_stale_before"))
                .arg(""),
        )
        .cast_as("timestamptz");
        Expr::col(("i", "created_at")).lt(cutoff)
    }

    fn actor_gate(internal: bool) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "oversight_actor"))
                .and_where(Expr::col("mail"))
                .and_where(if internal {
                    Expr::col("edition").eq("internal")
                } else {
                    Expr::col("edition").ne("internal")
                })
                .take(),
        )
    }

    pub(super) fn oversight_invites() -> SelectStatement {
        Query::select()
            .columns([
                ("i", "id"),
                ("i", "email"),
                ("i", "created_at"),
                ("i", "completed_at"),
                ("i", "delivery_rejected"),
            ])
            .expr_as(Expr::col(("i", "auth_user_id")).is_null(), "unclaimed")
            .columns([("i", "requested_role"), ("i", "organisation_id")])
            .from_as(("public", "invitation_requests"), "i")
            .and_where(Expr::col(("i", "superseded_at")).is_null())
            .and_where(
                Expr::col(("i", "status"))
                    .eq("failed")
                    .or(Expr::col(("i", "status")).eq("reserved").and(stale())),
            )
            .and_where(actor_gate(true))
            .take()
    }

    pub(super) fn oversight_dispatch() -> SelectStatement {
        Query::select()
            .column(("i", "id"))
            .columns([("d", "status"), ("d", "delivery_class_bound")])
            .expr_as(Expr::col(("d", "class_id")).is_not_null(), "placed")
            .from_as(("private", "oversight_invites"), "i")
            .join_as(
                InnerJoin,
                ("private", "company_participant_invitation_dispatches"),
                "d",
                Expr::col(("d", "invitation_id"))
                    .equals(("i", "id"))
                    .and(Expr::col(("d", "organisation_id")).equals(("i", "organisation_id"))),
            )
            .and_where(Expr::col(("i", "requested_role")).eq("participant"))
            .take()
    }

    pub(super) fn oversight_academy() -> SelectStatement {
        let current_course = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "course_runs"), "c")
                .and_where(Expr::col(("c", "id")).equals(("i", "delivery_course_id")))
                .and_where(Expr::col(("c", "organisation_id")).equals(("i", "organisation_id")))
                .and_where(Expr::col(("c", "archived_at")).is_null())
                .take(),
        );
        let retried = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "academy_account_requests"), "later")
                .and_where(Expr::col(("later", "retry_of")).equals(("i", "id")))
                .take(),
        );
        Query::select()
            .columns([
                ("i", "id"),
                ("i", "email"),
                ("i", "created_at"),
                ("i", "delivery_rejected"),
                ("i", "status"),
            ])
            .expr_as(Expr::col(("i", "user_id")).is_null(), "unclaimed")
            .columns([("i", "company_invitation"), ("i", "delivery_course_bound")])
            .expr_as(current_course, "current_course")
            .from_as(("private", "academy_account_requests"), "i")
            .and_where(Expr::col(("i", "mode")).eq("invite"))
            .and_where(
                Expr::col(("i", "status"))
                    .is_in(["failed", "cleanup"])
                    .or(Expr::col(("i", "status")).eq("reserved").and(stale())),
            )
            .and_where(retried.not())
            .and_where(actor_gate(false))
            .take()
    }

    #[test]
    fn oversight_invites_keep_staleness_retry_and_edition_boundaries() {
        use sea_query::PostgresQueryBuilder;
        let invites = oversight_invites().to_string(PostgresQueryBuilder);
        let dispatch = oversight_dispatch().to_string(PostgresQueryBuilder);
        let academy = oversight_academy().to_string(PostgresQueryBuilder);
        assert!(invites.contains("luminovia.invite_stale_before"));
        assert!(invites.contains(r#""i"."created_at" <"#));
        assert!(invites.contains("superseded_at"));
        assert!(invites.contains("edition"));
        assert!(dispatch.contains("organisation_id"));
        assert!(dispatch.contains("participant"));
        assert!(academy.contains("retry_of"));
        assert!(academy.contains("archived_at"));
        assert!(academy.contains("edition"));
        assert!(academy.contains("cleanup"));
    }
}
mod payments {
    use crate::commands::scalar_field;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

    fn payment_records() -> SelectStatement {
        Query::select()
            .columns([("e", "id"), ("p", "amount"), ("p", "currency")])
            .from_as(("private", "oversight_activity"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("public", "payment_records"),
                "p",
                Expr::col(("p", "id")).equals(("e", "resource_id")),
            )
            .and_where(
                Expr::col(("e", "action"))
                    .is_in(["invoice.payment_recorded", "invoice.payment_voided"]),
            )
            .and_where(scalar_field("oversight_actor", "finance"))
            .take()
    }

    fn series_repayments() -> SelectStatement {
        Query::select()
            .columns([("e", "id"), ("r", "amount"), ("c", "currency")])
            .from_as(("private", "oversight_activity"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "invoice_series_repayments"),
                "r",
                Expr::col(("r", "id")).equals(("e", "resource_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "invoice_series_corrections"),
                "c",
                Expr::col(("c", "id")).equals(("r", "correction_id")),
            )
            .and_where(Expr::col(("e", "action")).is_in([
                "invoice.series_repayment_recorded",
                "invoice.series_repayment_voided",
            ]))
            .and_where(scalar_field("oversight_actor", "finance"))
            .take()
    }

    fn customer_payments() -> SelectStatement {
        Query::select()
            .columns([("e", "id"), ("p", "amount"), ("i", "currency")])
            .from_as(("private", "oversight_activity"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "accounting_customer_payments"),
                "p",
                Expr::col(("p", "id")).equals(("e", "resource_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "accounting_customer_invoices"),
                "i",
                Expr::col(("i", "id")).equals(("p", "invoice_id")),
            )
            .and_where(Expr::col(("e", "action")).is_in([
                "accounting.customer_payment_recorded",
                "accounting.customer_payment_reversed",
            ]))
            .and_where(scalar_field("oversight_actor", "gross"))
            .take()
    }

    fn customer_refunds() -> SelectStatement {
        Query::select()
            .columns([("e", "id"), ("r", "amount"), ("i", "currency")])
            .from_as(("private", "oversight_activity"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "accounting_customer_refunds"),
                "r",
                Expr::col(("r", "id")).equals(("e", "resource_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "accounting_customer_invoices"),
                "i",
                Expr::col(("i", "id")).equals(("r", "invoice_id")),
            )
            .and_where(Expr::col(("e", "action")).is_in([
                "accounting.customer_refund_recorded",
                "accounting.customer_refund_reversed",
            ]))
            .and_where(scalar_field("oversight_actor", "gross"))
            .take()
    }

    pub(super) fn oversight_payments() -> SelectStatement {
        payment_records()
            .union(UnionType::All, series_repayments())
            .union(UnionType::All, customer_payments())
            .union(UnionType::All, customer_refunds())
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn oversight_payment_union_keeps_finance_and_gross_split() {
            let sql = oversight_payments().to_string(PostgresQueryBuilder);
            assert_eq!(sql.matches("UNION ALL").count(), 3);
            assert_eq!(sql.matches("oversight_actor").count(), 4);
            for action in [
                "invoice.payment_recorded",
                "invoice.payment_voided",
                "invoice.series_repayment_recorded",
                "invoice.series_repayment_voided",
                "accounting.customer_payment_recorded",
                "accounting.customer_payment_reversed",
                "accounting.customer_refund_recorded",
                "accounting.customer_refund_reversed",
            ] {
                assert!(sql.contains(action), "missing {action}");
            }
            assert!(sql.contains("finance") && sql.contains("gross"));
        }
    }
}
mod transport {
    use crate::commands::scalar_field;
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    pub(super) fn oversight_transport() -> SelectStatement {
        Query::select()
            .columns([
                "version",
                "smtp_enabled",
                "smtp_host",
                "smtp_port",
                "smtp_security",
                "smtp_sender_email",
                "smtp_sender_name",
            ])
            .expr_as(Expr::col("smtp_secret_id").is_not_null(), "smtp_configured")
            .columns(["imap_enabled", "imap_host", "imap_port", "imap_security"])
            .expr_as(Expr::col("imap_secret_id").is_not_null(), "imap_configured")
            .from(("private", "mail_transport_settings"))
            .and_where(Expr::col("singleton"))
            .and_where(scalar_field("oversight_actor", "mail"))
            .take()
    }

    pub(super) fn oversight_tests() -> SelectStatement {
        Query::select()
            .columns([
                ("t", "protocol"),
                ("t", "status"),
                ("t", "error_code"),
                ("t", "created_at"),
                ("t", "finished_at"),
            ])
            .from_as(("private", "mail_connection_tests"), "t")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("private", "oversight_transport"),
                "c",
                Expr::col(("c", "version")).equals(("t", "settings_version")),
            )
            .and_where(Expr::col(("t", "protocol")).is_in(["smtp", "imap"]))
            .take()
    }

    #[test]
    fn transport_exposes_only_credential_presence() {
        let sql = oversight_transport().to_string(sea_query::PostgresQueryBuilder);
        for protocol in ["smtp", "imap"] {
            let marker =
                format!(r#""{protocol}_secret_id" IS NOT NULL AS "{protocol}_configured""#);
            assert!(sql.contains(&marker), "{sql}");
            assert_eq!(
                sql.matches(&format!(r#""{protocol}_secret_id""#)).count(),
                1
            );
        }
        assert!(sql.contains(r#"SELECT "mail" FROM "private"."oversight_actor""#));
    }
}
mod system {
    //! Redacted installation, storage, queue, and entity counts for admins/owners.
    use crate::commands::path;
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    fn system_admin() -> Expr {
        let operational = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_identity"), "ri")
            .and_where(Expr::col(("ri", "operational")))
            .take();
        let privileged = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_roles"), "rr")
            .and_where(Expr::col(("rr", "role")).is_in(["admin", "owner"]))
            .take();
        path()
            .eq("/rpc/platform_system_overview")
            .and(Expr::exists(operational))
            .and(Expr::exists(privileged))
    }

    fn count_of(schema: &'static str, table: &'static str, filter: Option<Expr>) -> Expr {
        let mut query = Query::select();
        query
            .expr(
                Expr::from(Func::cust("pg_catalog.count").arg(Expr::col(("t", "id"))))
                    .cast_as("bigint"),
            )
            .from_as((schema, table), "t");
        if let Some(cond) = filter {
            query.and_where(cond);
        }
        Expr::from(query.take())
    }

    pub(super) fn oversight_installation() -> SelectStatement {
        Query::select()
            .columns([
                ("i", "edition"),
                ("i", "installed_release"),
                ("i", "licensed_release"),
            ])
            .expr_as(
                Func::coalesce([Expr::col(("i", "enabled")), Expr::val(false)]),
                "lms_enabled",
            )
            .expr_as(Func::cust("pg_catalog.now"), "server_time")
            .from_as(("private", "reader_installation"), "i")
            .and_where(system_admin())
            .take()
    }

    pub(super) fn oversight_storage() -> SelectStatement {
        let base = Query::select()
            .columns([
                ("d", "id"),
                ("d", "kind"),
                ("d", "status"),
                ("d", "size_bytes"),
            ])
            .expr_as(Expr::col(("d", "deleted_at")).is_not_null(), "archived")
            .from_as(("public", "documents"), "d")
            .and_where(system_admin())
            .take();
        Query::select()
            .columns([("s", "kind"), ("s", "status"), ("s", "archived")])
            .expr_as(
                Expr::from(Func::cust("pg_catalog.count").arg(Expr::col(("s", "id"))))
                    .cast_as("bigint"),
                "document_count",
            )
            .expr_as(
                Expr::from(Func::coalesce([
                    Expr::from(Func::cust("pg_catalog.sum").arg(Expr::col(("s", "size_bytes")))),
                    Expr::val(0_i64),
                ]))
                .cast_as("bigint"),
                "total_bytes",
            )
            .from_subquery(base, "s")
            .group_by_columns([("s", "kind"), ("s", "status"), ("s", "archived")])
            .take()
    }

    pub(super) fn oversight_storage_versions() -> SelectStatement {
        let version_count = count_of("public", "document_versions", None);
        let total_bytes = Expr::from(
            Query::select()
                .expr(
                    Expr::from(Func::coalesce([
                        Expr::from(
                            Func::cust("pg_catalog.sum").arg(Expr::col(("v", "size_bytes"))),
                        ),
                        Expr::val(0_i64),
                    ]))
                    .cast_as("bigint"),
                )
                .from_as(("public", "document_versions"), "v")
                .take(),
        );
        Query::select()
            .expr_as(version_count, "version_count")
            .expr_as(total_bytes, "total_bytes")
            .from_as(("private", "reader_installation"), "i")
            .and_where(system_admin())
            .take()
    }

    pub(super) fn oversight_entities() -> SelectStatement {
        let lecturer_role = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "r")
                .and_where(Expr::col(("r", "user_id")).equals(("t", "id")))
                .and_where(Expr::col(("r", "role")).is_in(["lecturer", "senior_lecturer"]))
                .take(),
        );
        let latest_audit = Expr::from(
            Query::select()
                .expr(Func::cust("pg_catalog.max").arg(Expr::col(("t", "created_at"))))
                .from_as(("public", "audit_events"), "t")
                .take(),
        );
        Query::select()
            .expr_as(
                count_of("public", "profiles", Some(Expr::col(("t", "active")))),
                "profiles",
            )
            .expr_as(
                count_of(
                    "public",
                    "profiles",
                    Some(Expr::col(("t", "active")).and(lecturer_role)),
                ),
                "lecturers",
            )
            .expr_as(
                count_of(
                    "public",
                    "organisations",
                    Some(Expr::col(("t", "archived_at")).is_null()),
                ),
                "organisations",
            )
            .expr_as(
                count_of(
                    "public",
                    "course_templates",
                    Some(Expr::col(("t", "archived_at")).is_null()),
                ),
                "course_templates",
            )
            .expr_as(
                count_of(
                    "public",
                    "course_runs",
                    Some(Expr::col(("t", "archived_at")).is_null()),
                ),
                "course_runs",
            )
            .expr_as(
                count_of(
                    "public",
                    "jobs",
                    Some(Expr::col(("t", "status")).eq("published")),
                ),
                "jobs_published",
            )
            .expr_as(
                count_of(
                    "public",
                    "jobs",
                    Some(Expr::col(("t", "status")).eq("filled")),
                ),
                "jobs_filled",
            )
            .expr_as(
                count_of(
                    "private",
                    "support_tickets",
                    Some(Expr::col(("t", "status")).is_in([
                        "open",
                        "in_progress",
                        "waiting_for_user",
                    ])),
                ),
                "support_tickets_open",
            )
            .expr_as(
                count_of(
                    "private",
                    "notification_email_outbox",
                    Some(Expr::col(("t", "state")).is_in(["pending", "leased", "sending"])),
                ),
                "mail_outbox_pending",
            )
            .expr_as(
                count_of(
                    "private",
                    "notification_email_outbox",
                    Some(Expr::col(("t", "state")).is_in(["failed", "uncertain"])),
                ),
                "mail_outbox_failed",
            )
            .expr_as(
                count_of("public", "audit_events", None),
                "audit_events_total",
            )
            .expr_as(latest_audit, "latest_audit_at")
            .from_as(("private", "reader_installation"), "i")
            .and_where(system_admin())
            .take()
    }

    #[test]
    fn system_views_are_strictly_scoped_to_operational_admins_and_owners() {
        use sea_query::PostgresQueryBuilder;
        let views = [
            oversight_installation().to_string(PostgresQueryBuilder),
            oversight_storage().to_string(PostgresQueryBuilder),
            oversight_storage_versions().to_string(PostgresQueryBuilder),
            oversight_entities().to_string(PostgresQueryBuilder),
        ];
        for sql in &views {
            assert!(sql.contains("/rpc/platform_system_overview"), "{sql}");
            assert!(sql.contains(r#""private"."reader_identity""#), "{sql}");
            assert!(sql.contains(r#""private"."reader_roles""#), "{sql}");
            assert!(sql.contains("'admin'") && sql.contains("'owner'"), "{sql}");
            for forbidden in ["secret", "password", "token", "vault"] {
                assert!(
                    !sql.to_ascii_lowercase().contains(forbidden),
                    "unexpected {forbidden} in {sql}"
                );
            }
        }
        assert!(views[0].contains("pg_catalog.now()"));
        assert!(views[1].contains("GROUP BY"));
        assert!(views[2].contains(r#""public"."document_versions""#));
        assert!(views[3].contains(r#""private"."support_tickets""#));
        assert!(views[3].contains(r#""private"."notification_email_outbox""#));
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("oversight_actor", actor::oversight_actor()),
    built_view!("oversight_activity", activity()),
    built_view!("oversight_payments", payments::oversight_payments()),
    built_view!("oversight_transport", transport::oversight_transport()),
    built_view!("oversight_tests", transport::oversight_tests()),
    built_view!("oversight_invites", invites::oversight_invites()),
    built_view!("oversight_dispatch", invites::oversight_dispatch()),
    built_view!("oversight_academy", invites::oversight_academy()),
    built_view!("oversight_failures", failures::oversight_failures()),
    built_view!("oversight_retries", failures::oversight_retries()),
    built_view!("oversight_installation", system::oversight_installation()),
    built_view!("oversight_storage", system::oversight_storage()),
    built_view!(
        "oversight_storage_versions",
        system::oversight_storage_versions()
    ),
    built_view!("oversight_entities", system::oversight_entities()),
];

fn activity() -> SelectStatement {
    // Without an actor-bound cutoff the timestamp comparison cannot pass.
    let cutoff = Expr::from(
        Func::cust("NULLIF")
            .arg(setting("luminovia.audit_floor"))
            .arg(""),
    )
    .cast_as("timestamptz");
    Query::select()
        .columns([
            ("e", "id"),
            ("p", "display_name"),
            ("e", "action"),
            ("e", "resource_id"),
            ("e", "created_at"),
            ("e", "resource_kind"),
            ("e", "changed_fields"),
        ])
        .from_as(("private", "administration_activity"), "e")
        .join_as(
            JoinType::LeftJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("e", "actor_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "oversight_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("e", "created_at")).gt(cutoff))
        .and_where(
            Expr::col(("a", "legacy")).or(Expr::col(("a", "activity")).and(
                Expr::col(("e", "action")).is_not_in([
                    "course.chat_inspected",
                    "course.retained_attendance_inspected",
                    "course.retained_files_inspected",
                    "course.retained_file_download_authorized",
                    "course_submissions.review_accessed",
                ]),
            )),
        )
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "oversight_write_",
        path()
            .eq("/rpc/clear_administration_activity")
            .and(scalar_field("oversight_actor", "can_clear")),
        &[(
            "activity",
            "id",
            "private.administration_activity",
            Expr::col("id").is_not_null(),
            "select,delete",
        )],
    )
}

#[test]
fn oversight_activity_keeps_cutoff_and_privileged_clear_scope() {
    let sql = activity().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains("luminovia.audit_floor") && sql.contains("timestamptz"));
    assert!(sql.contains("course.retained_file_download_authorized"));
    let mut buffer = Vec::new();
    commands(&mut Commands::new(&mut buffer, Some("reader_fixture"))).unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    assert!(sql.contains("/rpc/clear_administration_activity"));
    assert!(sql.contains(r#"SELECT "can_clear" FROM "private"."oversight_actor""#));
    assert!(sql.contains("grant select,delete on private.oversight_write_activity"));
}
