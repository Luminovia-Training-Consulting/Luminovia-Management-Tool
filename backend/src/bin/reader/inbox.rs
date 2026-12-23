//! Notification ownership is independent of permission to open a target.
//! Read-state changes can touch only this actor's rows.
use super::{Projection, commands::Commands};
mod general {
    use super::{Projection, permission};

    mod company {
        //! Company finance and order notice projections.
        use super::permission;
        use sea_query::extension::postgres::PgBinOper;
        use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

        pub(super) fn notice_invoices() -> SelectStatement {
            Query::select()
                .columns([("i", "id"), ("i", "number"), ("i", "status")])
                .expr_as(Expr::col(("i", "user_id")).equals(("a", "id")), "mine")
                .from_as(("public", "invoices"), "i")
                .join_as(
                    JoinType::CrossJoin,
                    ("private", "notice_actor"),
                    "a",
                    Expr::val(true),
                )
                .and_where(Expr::col(("a", "edition")).eq("internal"))
                .and_where(Expr::col(("a", "participant")).eq(false))
                .and_where(
                    Expr::col(("i", "user_id"))
                        .equals(("a", "id"))
                        .or(Expr::col(("i", "status"))
                            .eq("submitted")
                            .and(permission("finance.manage"))),
                )
                .take()
        }

        pub(super) fn notice_contacts() -> SelectStatement {
            Query::select()
                .column(("m", "organisation_id"))
                .from_as(("public", "client_organisation_memberships"), "m")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "organisations"),
                    "o",
                    Expr::col(("o", "id"))
                        .equals(("m", "organisation_id"))
                        .and(Expr::col(("o", "archived_at")).is_null()),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "notice_actor"),
                    "a",
                    Expr::col(("a", "id"))
                        .equals(("m", "user_id"))
                        .and(Expr::col(("a", "edition")).eq("internal")),
                )
                .and_where(Expr::col(("m", "removed_at")).is_null())
                .and_where(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from(("private", "reader_roles"))
                        .and_where(Expr::col("role").eq("client"))
                        .take(),
                ))
                .take()
        }

        pub(super) fn notice_orders() -> SelectStatement {
            let email_ok = Func::cust("pg_catalog.length")
                .arg(Expr::col(("u", "email")))
                .lte(254)
                .and(Expr::col(("u", "email")).binary(
                    PgBinOper::Regex,
                    "^[^[:space:]<>@,;]+@[^[:space:]<>@,;]+\\.[^[:space:]<>@,;]+$",
                ));
            Query::select()
                .column(("n", "id"))
                .expr_as(Expr::col(("x", "id")), "request_id")
                .expr_as(
                    Expr::col(("x", "payload")).binary(PgBinOper::CastJsonField, "title"),
                    "request_title",
                )
                .expr_as(Expr::col(("j", "title")), "job_title")
                .expr_as(Expr::col(("linked", "id")), "linked_id")
                .expr_as(Expr::col(("j", "status")), "job_status")
                .expr_as(Expr::col(("c", "status")), "assignment_status")
                .from_as(("private", "customer_order_receipts"), "r")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "notice_items"),
                    "n",
                    Expr::col(("n", "id"))
                        .equals(("r", "notification_id"))
                        .or(Expr::col(("n", "kind"))
                            .eq("customer_order_lecturer_confirmed")
                            .and(Expr::col(("n", "resource_id")).equals(("r", "claim_id")))),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "notice_contacts"),
                    "m",
                    Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("auth", "users"),
                    "u",
                    Expr::col(("u", "id"))
                        .eq(crate::commands::uid())
                        .and(Expr::col(("u", "email_confirmed_at")).is_not_null()),
                )
                .join_as(
                    JoinType::LeftJoin,
                    ("private", "client_course_requests"),
                    "x",
                    Expr::col(("x", "id")).equals(("r", "request_id")),
                )
                .join_as(
                    JoinType::LeftJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "id")).equals(("r", "claim_id")),
                )
                .join_as(
                    JoinType::LeftJoin,
                    ("public", "jobs"),
                    "j",
                    Expr::col(("j", "id")).equals(("c", "job_id")),
                )
                .join_as(
                    JoinType::LeftJoin,
                    ("private", "reader_job_owners"),
                    "owner",
                    Expr::col(("owner", "job_id")).equals(("j", "id")),
                )
                .join_as(
                    JoinType::LeftJoin,
                    ("private", "client_course_requests"),
                    "linked",
                    Expr::col(("linked", "job_id")).equals(("j", "id")).and(
                        Expr::col(("linked", "organisation_id")).equals(("r", "organisation_id")),
                    ),
                )
                .and_where(Expr::col(("r", "organisation_id")).eq(Func::coalesce([
                    Expr::col(("x", "organisation_id")),
                    Expr::col(("owner", "organisation_id")),
                ])))
                .and_where(email_ok)
                .take()
        }

        #[test]
        fn company_notices_keep_permissions_and_confirmed_email_fences() {
            use sea_query::PostgresQueryBuilder;
            let invoices = notice_invoices().to_string(PostgresQueryBuilder);
            let contacts = notice_contacts().to_string(PostgresQueryBuilder);
            let orders = notice_orders().to_string(PostgresQueryBuilder);
            assert!(invoices.contains("finance.manage") && invoices.contains("submitted"));
            assert!(invoices.contains("participant") && invoices.contains("mine"));
            assert!(contacts.contains("client_organisation_memberships"));
            assert!(contacts.contains("archived_at") && contacts.contains("reader_roles"));
            assert!(orders.contains("email_confirmed_at") && orders.contains("length"));
            assert!(orders.contains("client_course_requests") && orders.contains("job_claims"));
            assert!(orders.contains("organisation_id") && orders.contains("request_title"));
            assert!(orders.contains(r#""j"."title" AS "job_title""#));
            assert!(orders.contains("customer_order_lecturer_confirmed"));
            assert!(orders.contains(r#""n"."resource_id" = "r"."claim_id""#));
        }
    }
    mod content {
        use crate::commands::{scalar_field, uid};
        use sea_query::extension::postgres::PgFunc;
        use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

        pub(super) fn notice_contracts() -> SelectStatement {
            Query::select()
                .columns([("contracts", "id"), ("contracts", "title")])
                .from(("public", "contracts"))
                .and_where(Expr::col(("contracts", "user_id")).eq(uid()))
                .take()
        }

        pub(super) fn notice_announcements() -> SelectStatement {
            let publication = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "announcement_publications"), "p")
                .and_where(Expr::col(("p", "revision_id")).equals(("r", "id")))
                .take();
            let audience = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_roles"), "x")
                .and_where(
                    Expr::col(("x", "role")).eq(PgFunc::any(Expr::col(("r", "audience_roles")))),
                )
                .take();
            Query::select()
                .columns([
                    ("r", "id"),
                    ("r", "title_en"),
                    ("r", "title_de"),
                    ("r", "starts_at"),
                    ("r", "ends_at"),
                ])
                .from_as(("private", "announcement_revisions"), "r")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "portal_announcements"),
                    "a",
                    Expr::col(("a", "published_revision_id")).equals(("r", "id")),
                )
                .and_where(Expr::col(("a", "archived_at")).is_null())
                .and_where(Expr::exists(publication))
                .and_where(
                    Expr::col(("r", "audience_roles"))
                        .eq("{}")
                        .or(Expr::exists(audience)),
                )
                .take()
        }

        pub(super) fn notice_topics() -> SelectStatement {
            Query::select()
                .columns([
                    ("t", "id"),
                    ("t", "label_en"),
                    ("t", "label_de"),
                    ("l", "valid_until"),
                ])
                .from_as(("public", "lecturer_topics"), "l")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "topics"),
                    "t",
                    Expr::col(("t", "id")).equals(("l", "topic_id")),
                )
                .and_where(Expr::col(("l", "user_id")).eq(uid()))
                .and_where(Expr::col(("l", "verified")))
                .and_where(Expr::col(("l", "valid_until")).is_not_null())
                .take()
        }

        pub(super) fn notice_support() -> SelectStatement {
            Query::select()
                .columns([("support_tickets", "id"), ("support_tickets", "title")])
                .from(("private", "support_tickets"))
                .and_where(
                    Expr::col(("support_tickets", "requester_id"))
                        .eq(uid())
                        .or(super::permission("support.manage")),
                )
                .take()
        }

        pub(super) fn notice_forum() -> SelectStatement {
            Query::select()
                .columns([("forum_threads", "id"), ("forum_threads", "title")])
                .from(("public", "forum_threads"))
                .and_where(scalar_field("personal_capabilities", "staff"))
                .and_where(
                    Expr::col("archived")
                        .not()
                        .or(Expr::col("owner_id").eq(uid()))
                        .or(super::permission("forum.moderate")),
                )
                .take()
        }

        #[cfg(test)]
        mod tests {
            use super::*;
            use sea_query::PostgresQueryBuilder;

            #[test]
            fn notice_content_keeps_authority_and_audience_filters() {
                let announcements = notice_announcements().to_string(PostgresQueryBuilder);
                assert!(announcements.contains("announcement_publications"));
                assert!(announcements.contains("= ANY("));
                assert!(announcements.contains("'{}'"));
                assert!(
                    notice_contracts()
                        .to_string(PostgresQueryBuilder)
                        .contains("auth.uid()")
                );
                let topics = notice_topics().to_string(PostgresQueryBuilder);
                assert!(topics.contains(r#""valid_until" IS NOT NULL"#));
                assert!(
                    notice_support()
                        .to_string(PostgresQueryBuilder)
                        .contains("support.manage")
                );
                let forum = notice_forum().to_string(PostgresQueryBuilder);
                assert!(forum.contains("personal_capabilities"));
                assert!(forum.contains("forum.moderate"));
            }
        }
    }
    mod invites {
        use crate::commands::uid;
        use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

        pub(super) fn notice_invites() -> SelectStatement {
            Query::select()
                .columns([("e", "id"), ("e", "ends_at")])
                .from_as(("private", "invite_events"), "e")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "invite_roster"),
                    "r",
                    Expr::col(("r", "event_id")).equals(("e", "id")),
                )
                .and_where(Expr::col(("r", "recipient_id")).eq(uid()))
                .and_where(Expr::col(("r", "withdrawn")).not())
                .take()
        }

        #[test]
        fn invite_notice_is_bound_to_the_recipient_and_not_withdrawn() {
            let sql = notice_invites().to_string(sea_query::PostgresQueryBuilder);
            assert!(sql.contains(r#""r"."event_id" = "e"."id""#));
            assert!(sql.contains(r#""r"."recipient_id" = auth.uid()"#));
            assert!(sql.contains(r#"NOT "r"."withdrawn""#));
        }
    }
    mod work {
        //! Work and delivery notification facts.
        use super::permission;
        use sea_query::{
            Expr, ExprTrait,
            JoinType::{InnerJoin, LeftJoin},
            Query, SelectStatement,
        };

        pub(super) fn notice_tasks() -> SelectStatement {
            let escalation = Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("private", "training_control_escalations"), "x")
                    .and_where(Expr::col(("x", "task_id")).equals(("t", "id")))
                    .take(),
            );
            Query::select()
                .columns([("t", "id"), ("t", "title")])
                .expr_as(escalation, "escalation")
                .from_as(("private", "work_visible"), "t")
                .take()
        }

        pub(super) fn notice_preparation() -> SelectStatement {
            Query::select()
                .columns([("t", "id"), ("t", "course_run_id"), ("t", "title")])
                .from_as(("private", "course_readiness_tasks"), "t")
                .join_as(
                    InnerJoin,
                    ("private", "readiness_runs"),
                    "r",
                    Expr::col(("r", "id")).equals(("t", "course_run_id")),
                )
                .and_where(Expr::col(("t", "archived_at")).is_null())
                .and_where(Expr::col(("t", "responsible_user_id")).eq(crate::commands::uid()))
                .take()
        }

        pub(super) fn notice_timesheets() -> SelectStatement {
            Query::select()
                .columns([
                    ("t", "id"),
                    ("j", "title"),
                    ("t", "starts_at"),
                    ("p", "time_zone"),
                ])
                .from_as(("private", "teaching_timesheets"), "t")
                .join_as(
                    InnerJoin,
                    ("public", "assignment_sessions"),
                    "s",
                    Expr::col(("s", "id")).equals(("t", "session_id")),
                )
                .join_as(
                    InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "id")).equals(("s", "claim_id")),
                )
                .join_as(
                    InnerJoin,
                    ("public", "jobs"),
                    "j",
                    Expr::col(("j", "id")).equals(("c", "job_id")),
                )
                .join_as(
                    InnerJoin,
                    ("public", "profiles"),
                    "p",
                    Expr::col(("p", "id")).eq(crate::commands::uid()),
                )
                .and_where(
                    Expr::col(("t", "lecturer_id"))
                        .equals(("p", "id"))
                        .or(permission("finance.manage")),
                )
                .take()
        }

        pub(super) fn notice_delivery() -> SelectStatement {
            let grants = Query::select()
                .expr(1)
                .from(("private", "reader_grants"))
                .and_where(Expr::col("permission").is_in(["courses.manage", "finance.manage"]))
                .take();
            Query::select()
                .column(("e", "id"))
                .expr_as(Expr::col(("s", "id")), "session_id")
                .expr_as(Expr::col(("j", "title")), "title")
                .from_as(("private", "delivery_events"), "e")
                .join_as(
                    InnerJoin,
                    ("public", "assignment_sessions"),
                    "s",
                    Expr::col(("s", "id")).equals(("e", "session_id")),
                )
                .join_as(
                    InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "id")).equals(("s", "claim_id")),
                )
                .join_as(
                    InnerJoin,
                    ("public", "jobs"),
                    "j",
                    Expr::col(("j", "id")).equals(("c", "job_id")),
                )
                .join_as(
                    LeftJoin,
                    ("public", "course_runs"),
                    "r",
                    Expr::col(("r", "id")).equals(("j", "course_run_id")),
                )
                .join_as(
                    InnerJoin,
                    ("private", "delivery_records"),
                    "d",
                    Expr::col(("d", "session_id")).equals(("s", "id")),
                )
                .and_where(
                    Expr::col(("c", "lecturer_id"))
                        .eq(crate::commands::uid())
                        .or(Expr::exists(grants))
                        .or(Expr::col(("d", "status")).eq("confirmed").and(Expr::exists(
                            Query::select()
                                .expr(1)
                                .from_as(("private", "notice_contacts"), "m")
                                .and_where(
                                    Expr::col(("m", "organisation_id"))
                                        .equals(("r", "organisation_id")),
                                )
                                .take(),
                        ))),
                )
                .take()
        }

        #[test]
        fn work_notifications_keep_actor_and_delivery_scope() {
            use sea_query::PostgresQueryBuilder;
            let tasks = notice_tasks().to_string(PostgresQueryBuilder);
            let preparation = notice_preparation().to_string(PostgresQueryBuilder);
            let timesheets = notice_timesheets().to_string(PostgresQueryBuilder);
            let delivery = notice_delivery().to_string(PostgresQueryBuilder);
            assert!(tasks.contains("training_control_escalations"));
            assert!(preparation.contains("responsible_user_id"));
            assert!(preparation.contains(r#""archived_at" IS NULL"#));
            assert!(timesheets.contains("finance.manage"));
            assert!(delivery.contains("courses.manage"));
            assert!(delivery.contains("finance.manage"));
            assert!(delivery.contains("notice_contacts"));
            assert!(delivery.contains(r#""s"."id" AS "session_id""#));
            assert!(delivery.contains("confirmed"));
        }
    }
    pub(crate) const GENERAL: &[Projection] = &[
        built_view!("notice_invites", invites::notice_invites()),
        built_view!("notice_invoices", company::notice_invoices()),
        built_view!("notice_contacts", company::notice_contacts()),
        built_view!("notice_orders", company::notice_orders()),
        built_view!("notice_contracts", content::notice_contracts()),
        built_view!("notice_announcements", content::notice_announcements()),
        built_view!("notice_topics", content::notice_topics()),
        built_view!("notice_support", content::notice_support()),
        built_view!("notice_forum", content::notice_forum()),
        built_view!("notice_tasks", work::notice_tasks()),
        built_view!("notice_preparation", work::notice_preparation()),
        built_view!("notice_timesheets", work::notice_timesheets()),
        built_view!("notice_delivery", work::notice_delivery()),
    ];
}
pub(super) use general::GENERAL;
mod replacement {
    //! Offer access is scoped to the marketplace or an actor-owned receipt.
    //! A receipt alone never establishes eligibility to take the assignment.
    use super::{Projection, permission};
    use crate::{
        commands::{path, uid},
        reader_scope::teaching_role,
    };
    use sea_query::{
        Expr, ExprTrait,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement, UnionType,
        extension::postgres::PgFunc,
    };

    pub(crate) const REPLACEMENTS: &[Projection] = &[
        built_view!("notice_replacements", offers()),
        built_view!("notice_replacement_slots", slots()),
        built_view!("notice_busy", busy()),
        built_view!("notice_teacher", teacher()),
        built_view!("notice_agreements", agreements()),
    ];

    fn job_member(view: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", view))
                .and_where(Expr::col("id").equals(("j", "id")))
                .take(),
        )
    }
    fn assigned() -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "job_claims"), "own")
                .and_where(Expr::col(("own", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("own", "lecturer_id")).eq(uid()))
                .and_where(Expr::col(("own", "status")).eq("confirmed"))
                .take(),
        )
    }
    fn rejected() -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "company_lecturer_decisions"), "d")
                .join_as(
                    InnerJoin,
                    ("public", "job_claims"),
                    "orig",
                    Expr::col(("orig", "id")).equals(("d", "claim_id")),
                )
                .and_where(Expr::col(("orig", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("orig", "lecturer_id")).eq(uid()))
                .and_where(Expr::col(("d", "decision")).eq("rejected"))
                .and_where(Expr::col(("d", "rejection_released_at")).is_null())
                .take(),
        )
    }

    fn receipt() -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "notice_items"), "n")
                .and_where(Expr::col(("n", "resource_id")).equals(("o", "id")))
                .and_where(
                    Expr::col(("n", "kind"))
                        .is_in(["replacement_available", "replacement_completed"]),
                )
                .take(),
        )
    }

    fn offers() -> SelectStatement {
        let involved = uid().is_in([
            Expr::col(("c", "lecturer_id")),
            Expr::col(("repl", "lecturer_id")),
        ]);
        let manager = permission("jobs.manage");
        let invited = Expr::col(("o", "mode"))
            .eq("open")
            .or(uid().eq(PgFunc::any(Expr::col(("o", "invited_user_ids")))));
        let candidate = Expr::col(("o", "status"))
            .eq("open")
            .and(invited.clone())
            .and(job_member("reader_teacher_jobs"));
        let market = path()
            .is_in(["/rpc/replacement_marketplace", "/rpc/claim_replacement"])
            .and(involved.clone().or(manager.clone()).or(candidate));
        let invoiced = Expr::exists(
            Query::select()
                .expr(1)
                .from(("public", "invoice_items"))
                .and_where(Expr::col("claim_id").equals(("c", "id")))
                .take(),
        );
        let emergency = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "emergency_assignment_days"))
                .and_where(Expr::col("source_claim_id").equals(("c", "id")))
                .take(),
        );
        Query::select()
            .columns([("o", "id"), ("j", "title"), ("o", "status")])
            .expr_as(Expr::col(("c", "status")), "assignment")
            .expr_as(Expr::col(("j", "status")), "job_status")
            .columns([("j", "lifecycle_version"), ("o", "job_version")])
            .expr_as(involved, "involved")
            .expr_as(manager, "manager")
            .expr_as(teaching_role(), "teacher")
            .expr_as(job_member("reader_unblocked_jobs"), "unblocked")
            .expr_as(invited, "invited")
            .expr_as(invoiced, "invoiced")
            .expr_as(assigned(), "assigned")
            .expr_as(emergency, "emergency")
            .expr_as(rejected(), "rejected")
            .from_as(("private", "replacement_offers"), "o")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("o", "original_claim_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                LeftJoin,
                ("public", "job_claims"),
                "repl",
                Expr::col(("repl", "id")).equals(("o", "replacement_claim_id")),
            )
            .and_where(market.or(receipt()))
            .take()
    }

    fn slots() -> SelectStatement {
        Query::select()
            .columns([("o", "id"), ("s", "starts_at"), ("s", "ends_at")])
            .from_as(("private", "notice_replacements"), "o")
            .join_as(
                InnerJoin,
                ("private", "replacement_offers"),
                "src",
                Expr::col(("src", "id")).equals(("o", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("src", "original_claim_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "job_sessions"),
                "s",
                Expr::col(("s", "job_id")).equals(("c", "job_id")),
            )
            .take()
    }

    fn busy() -> SelectStatement {
        let own = |table: &'static str, column: &'static str| {
            Query::select()
                .columns(["starts_at", "ends_at"])
                .from(("public", table))
                .and_where(Expr::col(column).eq(uid()))
                .take()
        };
        let unavailable = own("lecturer_availability", "user_id")
            .and_where(Expr::col("kind").eq("unavailable"))
            .take();
        own("assignment_sessions", "lecturer_id")
            .and_where(Expr::col("released_at").is_null())
            .union(UnionType::All, own("personal_events", "user_id"))
            .union(UnionType::All, unavailable)
            .take()
    }

    fn teacher() -> SelectStatement {
        let exemption = Query::select()
            .expr(1)
            .from(("private", "lecturer_takeover_exemptions"))
            .and_where(Expr::col("lecturer_id").eq(uid()))
            .take();
        let cv = Query::select()
            .expr(1)
            .from_as(("public", "documents"), "d")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "document_id"))
                    .equals(("d", "id"))
                    .and(Expr::col(("v", "id")).equals(("d", "current_version_id"))),
            )
            .and_where(Expr::col(("d", "owner_id")).eq(uid()))
            .and_where(Expr::col(("d", "kind")).eq("cv"))
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .take();
        Query::select()
            .expr_as(Expr::exists(exemption), "exempt")
            .expr_as(Expr::exists(cv), "cv")
            .take()
    }
    fn agreements() -> SelectStatement {
        Query::select()
            .columns([
                "id",
                "version",
                "parent_contract_id",
                "effective_from",
                "expires_at",
                "status",
                "revoked_at",
            ])
            .from(("public", "contracts"))
            .and_where(Expr::col("user_id").eq(uid()))
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;
        #[test]
        fn marketplace_and_receipt_paths_stay_distinct() {
            let sql = offers().to_string(PostgresQueryBuilder);
            for marker in [
                "replacement_marketplace",
                "claim_replacement",
                "reader_teacher_jobs",
                "jobs.manage",
                "notice_items",
                "replacement_available",
                "replacement_completed",
            ] {
                assert!(sql.contains(marker));
            }
        }
        #[test]
        fn busy_includes_unreleased_assignments_and_explicit_unavailability() {
            let sql = busy().to_string(PostgresQueryBuilder);
            assert_eq!(sql.matches("UNION ALL").count(), 2);
            assert_eq!(sql.matches("auth.uid()").count(), 3);
            assert!(sql.contains("unavailable") && sql.contains("released_at"));
        }
    }
}
pub(super) use replacement::REPLACEMENTS;
#[path = "inbox/assignments.rs"]
mod assignments;
pub(super) use assignments::ASSIGNMENTS;
#[path = "inbox/learning.rs"]
mod learning;
use crate::{
    commands::{scalar_field, uid},
    reader_scope::grant as permission,
};
pub(super) use learning::LEARNING;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("notice_actor", actor()),
    built_view!("notice_items", items()),
];

fn actor() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "participant"),
            ("i", "edition"),
            ("p", "locale"),
        ])
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "operational")).or(Expr::col(("a", "participant"))))
        .take()
}
fn items() -> SelectStatement {
    Query::select()
        .columns(["id", "kind", "resource_id", "created_at", "read_at"])
        .from(("public", "notifications"))
        .and_where(Expr::col("user_id").eq(scalar_field("notice_actor", "id")))
        .take()
}
pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let scope = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "notice_actor"))
            .take(),
    );
    access.install_built(
        "notice_write_",
        scope,
        &[
            (
                "items",
                "id,read_at",
                "public.notifications",
                Expr::col("user_id").eq(uid()),
                "select,update(read_at)",
            ),
            (
                "identity",
                "singleton",
                "private.installation_identity",
                Expr::col("singleton"),
                "select,update(singleton)",
            ),
        ],
    )
}

#[test]
fn notice_writes_expose_only_read_state() {
    let mut out = Vec::new();
    commands(&mut Commands::new(&mut out, Some("writer"))).unwrap();
    let sql = String::from_utf8(out).unwrap();
    assert!(
        sql.contains(
            "grant select,update(read_at) on private.notice_write_items to authenticated;"
        )
    );
    assert!(sql.contains(r#""user_id" = auth.uid()"#));
    assert!(!sql.contains("resource_id"));
}
