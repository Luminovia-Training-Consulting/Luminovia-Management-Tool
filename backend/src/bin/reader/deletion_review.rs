#[path = "deletion_review/digest.rs"]
mod digest;
#[path = "deletion_review/preview.rs"]
mod preview;
mod receipts {
    //! Only a single matching operation may be recorded for a plan request.
    use crate::commands::{path, setting_uuid, uid};
    use sea_query::{
        Expr, ExprTrait, Func, JoinType, Query, SelectStatement,
        extension::postgres::{PgBinOper, PgExpr},
    };

    fn source(table: &'static str) -> SelectStatement {
        Query::select()
            .columns([
                "actor_id",
                "request_id",
                "request_digest",
                "operation_receipts",
            ])
            .from_as(("private", table), "r")
            .take()
    }
    pub(super) fn visible(login: &str) -> SelectStatement {
        let internal = Query::select()
            .expr(1)
            .from(("private", "installation_identity"))
            .and_where(Expr::col("singleton"))
            .and_where(Expr::col("edition").eq("internal"))
            .take();
        let manager = Query::select()
            .expr(1)
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id")).equals(("p", "id")),
            )
            .and_where(Expr::col(("p", "active")))
            .and_where(Expr::col(("p", "id")).eq(uid()))
            .and_where(Expr::col(("u", "role")).is_in(["owner", "admin", "management"]))
            .take();
        source("platform_json_plan_receipts")
            .and_where(
                Expr::custom_keyword("SESSION_USER")
                    .eq(Expr::val(login.to_owned()).cast_as("name")),
            )
            .and_where(
                Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")),
            )
            .and_where(Expr::col("actor_id").eq(uid()))
            .and_where(path().eq("/rpc/platform_json_plan"))
            .and_where(Expr::col("request_id").eq(setting_uuid("luminovia.delete_plan_request")))
            .and_where(Expr::exists(internal))
            .and_where(Expr::exists(manager))
            .take()
    }
    pub(super) fn record() -> SelectStatement {
        let receipts = || Expr::col(("r", "operation_receipts"));
        let first = || receipts().get_json_field(0);
        let field = |key| first().cast_json_field(key);
        let operation = Query::select()
            .expr(1)
            .from_as(("private", "deletion_operations"), "o")
            .and_where(Expr::col(("o", "actor_id")).eq(uid()))
            .and_where(
                Expr::col(("o", "request_id")).eq(setting_uuid("luminovia.delete_plan_operation")),
            )
            .and_where(
                Expr::col(("o", "id"))
                    .cast_as("text")
                    .eq(field("operation_id")),
            )
            .and_where(
                Expr::col(("o", "target_id"))
                    .cast_as("text")
                    .eq(field("id")),
            )
            .take();
        let allowed = Expr::val(
            ["id", "revision", "operation_id"]
                .map(String::from)
                .to_vec(),
        )
        .cast_as("text[]");
        source("deletion_plan_receipts")
            .and_where(
                Func::cust("pg_catalog.octet_length")
                    .arg(Expr::col("request_digest"))
                    .eq(32),
            )
            .and_where(
                Func::cust("pg_catalog.jsonb_typeof")
                    .arg(receipts())
                    .eq("array"),
            )
            .and_where(
                Func::cust("pg_catalog.jsonb_array_length")
                    .arg(receipts())
                    .eq(1),
            )
            .and_where(
                Func::cust("pg_catalog.jsonb_typeof")
                    .arg(first())
                    .eq("object"),
            )
            .and_where(first().sub(allowed).eq(Expr::val("{}").cast_as("jsonb")))
            .and_where(field("revision").binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
            .and_where(Expr::exists(operation))
            .take()
    }
}
fn reviewer_check(login: &str) -> String {
    use sea_query::{Expr, Func};
    let allowed = crate::worker_login::removal(login)
        .and_where(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(Expr::col(("r", "oid")))
                .arg("private.deletion_plans")
                .arg("SELECT")
                .into(),
        )
        .take();
    crate::trigger_verification::role_check(login, Expr::exists(allowed))
}
#[path = "deletion_review/execution.rs"]
pub(super) mod execution;
use super::Projection;
mod other {
    //! Offline supplement for the isolated signed deletion reviewer. Neither
    //! ordinary API logins nor workers receive these additional privileges.
    pub(crate) fn install(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
        super::validate(login)?;
        let check = super::reviewer_check(login);
        let other_actor =
            super::preview::other_actor(login).to_string(sea_query::PostgresQueryBuilder);
        let account_target =
            super::preview::account_target().to_string(sea_query::PostgresQueryBuilder);
        let account_audit =
            super::preview::account_audit().to_string(sea_query::PostgresQueryBuilder);
        let account_fence =
            super::preview::account_fence().to_string(sea_query::PostgresQueryBuilder);
        let document_target =
            super::preview::document_target().to_string(sea_query::PostgresQueryBuilder);
        writeln!(
            out,
            r#"
{check};
create or replace view private.deletion_other_actor with(security_barrier=true) as
 {other_actor};
revoke all on private.deletion_other_actor from public,anon,authenticated,service_role;
create or replace view private.deletion_account_target with(security_barrier=true) as
 {account_target};
create or replace view private.deletion_account_audit with(security_barrier=true) as
 {account_audit};
create or replace view private.deletion_account_fence with(security_barrier=true) as
 {account_fence} with local check option;
create or replace view private.deletion_document_target with(security_barrier=true) as
 {document_target};
revoke all on private.deletion_account_target,private.deletion_account_audit,private.deletion_account_fence,private.deletion_document_target
 from public,anon,authenticated,service_role;
grant select on private.deletion_account_target,private.deletion_account_audit,private.deletion_account_fence,private.deletion_document_target to "{login}";
grant update(active) on private.deletion_account_fence to "{login}";
grant insert(target_rank) on private.deletion_operations to "{login}";
-- Account dependencies include private preferences, requests and credentials.
-- Only the reviewed key columns and row hashes cross this connection.
"#
        )?;
        super::locks::audit(out, login)?;
        super::digest::Family::Other.preview(out, login)
    }
}
mod remaining {
    //! Additional deletion preview/confirmation views for the isolated reviewer.
    //! No grants to the ordinary API login, and no new grants on source tables.
    use super::super::{access, audience, chat};
    use std::io::{self, Write};

    use sea_query::{CommonTableExpression, PostgresQueryBuilder, SelectStatement, WithClause};

    mod keys {
        //! Typed key projections used by deletion preview confirmation.
        use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

        fn row_hash() -> Expr {
            Func::cust("pg_catalog.md5")
                .arg(
                    Func::cust("pg_catalog.to_jsonb")
                        .arg(Expr::col("x"))
                        .cast_as("text"),
                )
                .into()
        }

        fn actor_gate(filter: Expr) -> Expr {
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "deletion_review_actor"), "a")
                    .and_where(filter)
                    .take(),
            )
        }

        fn key_view(
            schema: &'static str,
            table: &'static str,
            fields: &'static [&'static str],
            gate: Expr,
        ) -> SelectStatement {
            Query::select()
                .columns(fields.iter().map(|field| ("x", *field)))
                .expr_as(row_hash(), "review_hash")
                .from_as((schema, table), "x")
                .and_where(gate)
                .take()
        }

        pub(super) fn block_label() -> SelectStatement {
            Query::select()
                .expr(Expr::col(("b", "title")).cast_as("text"))
                .from_as(("public", "building_blocks"), "b")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "deletion_review_actor"),
                    "a",
                    Expr::col(("a", "target")).equals(("b", "id")),
                )
                .and_where(Expr::col(("a", "admin")))
                .and_where(Expr::col(("a", "kind")).eq("building_block"))
                .take()
        }

        pub(super) fn keys() -> Vec<(&'static str, SelectStatement)> {
            let wiki = Expr::col(("a", "admin")).and(Expr::col(("a", "kind")).eq("wiki_page"));
            let forum = Expr::col(("a", "admin"))
                .and(Expr::col(("a", "kind")).is_in(["forum_thread", "forum_post"]));
            let saved = Expr::col(("a", "kind"))
                .eq("saved_job_view")
                .and(Expr::col(("x", "id")).equals(("a", "target")))
                .and(Expr::col(("x", "user_id")).equals(("a", "id")));
            vec![
                (
                    "wiki_pages",
                    key_view(
                        "public",
                        "wiki_pages",
                        &["id", "current_version", "published_version"],
                        actor_gate(wiki.clone()),
                    ),
                ),
                (
                    "wiki_revisions",
                    key_view(
                        "public",
                        "wiki_revisions",
                        &["id", "page_id", "version"],
                        actor_gate(wiki),
                    ),
                ),
                (
                    "forum_threads",
                    key_view(
                        "public",
                        "forum_threads",
                        &["id", "accepted_post_id"],
                        actor_gate(forum.clone()),
                    ),
                ),
                (
                    "forum_posts",
                    key_view(
                        "public",
                        "forum_posts",
                        &["id", "thread_id"],
                        actor_gate(forum.clone()),
                    ),
                ),
                (
                    "forum_subscriptions",
                    key_view(
                        "public",
                        "forum_subscriptions",
                        &["thread_id"],
                        actor_gate(forum.clone()),
                    ),
                ),
                (
                    "forum_reports",
                    key_view(
                        "public",
                        "forum_reports",
                        &["id", "post_id"],
                        actor_gate(forum.clone()),
                    ),
                ),
                (
                    "forum_post_revisions",
                    key_view(
                        "public",
                        "forum_post_revisions",
                        &["id", "post_id"],
                        actor_gate(forum),
                    ),
                ),
                (
                    "saved_job_views",
                    key_view("private", "saved_job_views", &["id"], actor_gate(saved)),
                ),
            ]
        }

        #[test]
        fn deletion_key_views_keep_projection_order_hash_and_actor_gates() {
            use sea_query::PostgresQueryBuilder;
            let label = block_label().to_string(PostgresQueryBuilder);
            assert!(label.contains("building_blocks") && label.contains("building_block"));
            let views = keys();
            assert_eq!(views.len(), 8);
            let expected = [
                (
                    "wiki_pages",
                    &["id", "current_version", "published_version"][..],
                ),
                ("wiki_revisions", &["id", "page_id", "version"][..]),
                ("forum_threads", &["id", "accepted_post_id"][..]),
                ("forum_posts", &["id", "thread_id"][..]),
                ("forum_subscriptions", &["thread_id"][..]),
                ("forum_reports", &["id", "post_id"][..]),
                ("forum_post_revisions", &["id", "post_id"][..]),
                ("saved_job_views", &["id"][..]),
            ];
            for ((name, query), (expected_name, fields)) in views.iter().zip(expected) {
                assert_eq!(*name, expected_name);
                let sql = query.to_string(PostgresQueryBuilder);
                assert!(sql.contains("review_hash"), "{name}");
                assert!(sql.contains("deletion_review_actor"), "{name}");
                let mut previous = 0;
                for field in fields {
                    let index = sql[previous..]
                        .find(&format!("\"{field}\""))
                        .unwrap_or_else(|| panic!("{name} missing {field}"))
                        + previous;
                    assert!(index >= previous);
                    previous = index + field.len();
                }
            }
        }
    }
    mod room {
        use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

        pub(super) fn statement() -> SelectStatement {
            let room_id: Expr = Expr::case(
                Expr::col(("a", "kind")).eq("chat_room"),
                Expr::col(("a", "target")),
            )
            .finally(Expr::col(("m", "room_id")))
            .into();
            Query::select()
                .columns([("r", "id"), ("r", "kind")])
                .expr_as(
                    crate::commands::distinct(Expr::col(("r", "owner_id")), Expr::col(("a", "id")))
                        .not(),
                    "owned",
                )
                .expr_as(
                    crate::commands::distinct(
                        Expr::col(("m", "sender_id")),
                        Expr::col(("a", "id")),
                    )
                    .not(),
                    "authored",
                )
                .from_as(("private", "deletion_review_actor"), "a")
                .join_as(
                    JoinType::LeftJoin,
                    ("public", "messages"),
                    "m",
                    Expr::col(("a", "kind"))
                        .eq("message")
                        .and(Expr::col(("m", "id")).equals(("a", "target"))),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "chat_rooms"),
                    "r",
                    Expr::col(("r", "id")).eq(room_id),
                )
                .join_as(
                    JoinType::InnerJoin,
                    "reader_task_rooms",
                    "s",
                    Expr::col(("s", "id")).equals(("r", "id")),
                )
                .and_where(Expr::col(("a", "kind")).is_in(["chat_room", "message"]))
                .take()
        }

        pub(super) fn dashboard_reader() -> SelectStatement {
            Query::select()
                .expr_as(Expr::val(true), "authorized")
                .from(("private", "deletion_review_actor"))
                .take()
        }

        pub(super) fn reader_identity() -> SelectStatement {
            Query::select()
                .column("id")
                .expr_as(Expr::val(true), "operational")
                .from(("private", "deletion_review_actor"))
                .take()
        }

        #[cfg(test)]
        mod tests {
            use super::*;
            use sea_query::PostgresQueryBuilder;

            #[test]
            fn visible_room_keeps_message_and_room_ownership_flags() {
                let sql = statement().to_string(PostgresQueryBuilder);
                assert!(sql.contains(
            r#"CASE WHEN ("a"."kind" = 'chat_room') THEN "a"."target" ELSE "m"."room_id" END"#
        ));
                assert_eq!(sql.matches("IS DISTINCT FROM").count(), 2);
                assert!(sql.contains(r#""s"."id" = "r"."id""#));
                assert!(sql.contains("'chat_room', 'message'"));
                let identity = reader_identity().to_string(PostgresQueryBuilder);
                assert!(identity.contains(r#"TRUE AS "operational""#));
                let dashboard = dashboard_reader().to_string(PostgresQueryBuilder);
                assert!(dashboard.contains(r#"TRUE AS "authorized""#));
            }
        }
    }
    use crate::reader_scope::Source;

    fn sources(source: Source) -> impl Iterator<Item = (&'static str, SelectStatement)> {
        access::room_views(source)
            .chain(audience::room_views(source))
            .chain(chat::room_views(source))
    }

    fn visible_room() -> SelectStatement {
        let identity = [
            ("dashboard_reader", room::dashboard_reader()),
            ("reader_identity", room::reader_identity()),
        ];
        let mut clause = WithClause::new();
        for (name, query) in identity.into_iter().chain(sources(Source::Local)) {
            let mut cte = CommonTableExpression::new();
            cte.table_name(name).query(query);
            clause.cte(cte);
        }
        room::statement().with_cte(clause).take()
    }

    pub(crate) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
        super::validate(login)?;
        let check = super::reviewer_check(login);
        let review_actor =
            super::preview::review_actor(login).to_string(sea_query::PostgresQueryBuilder);
        let block_label = keys::block_label().to_string(PostgresQueryBuilder);
        writeln!(
            out,
            r#"
{check};
create or replace view private.deletion_review_actor with(security_barrier=true) as
 {review_actor};
revoke all on private.deletion_review_actor from public,anon,authenticated,service_role;

create or replace view private.deletion_block_label with(security_barrier=true) as
 {block_label};
revoke all on private.deletion_block_label from public,anon,authenticated,service_role;
grant select on private.deletion_block_label to "{login}";
"#
        )?;
        // Mirror internal room visibility with the same joins as the reader.
        // The original reader's session_user gate stays untouched. Only the
        // requested room and two ownership flags are exposed on this connection.
        let visible = visible_room().to_string(PostgresQueryBuilder);
        writeln!(
            out,
            r#"create or replace view private.deletion_visible_room with(security_barrier=true) as {visible};
revoke all on private.deletion_visible_room from public,anon,authenticated,service_role;
grant select on private.deletion_visible_room to "{login}";"#
        )?;
        for (name, statement) in keys::keys() {
            let rows = statement.to_string(PostgresQueryBuilder);
            writeln!(
                out,
                r#"
create or replace view private.deletion_keys_{name} with(security_barrier=true) as
 {rows};
revoke all on private.deletion_keys_{name} from public,anon,authenticated,service_role;
grant select on private.deletion_keys_{name} to "{login}";"#
            )?;
        }
        super::locks::remaining(out, login)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn preview_uses_the_same_builders_as_the_reader() {
            let registry = access::MEMBERSHIPS
                .iter()
                .chain(audience::PROJECTIONS)
                .chain(chat::PROJECTIONS);
            let mut names = std::collections::BTreeSet::new();
            for (name, query) in sources(Source::Private) {
                assert!(names.insert(name), "{name}");
                let entry = registry
                    .clone()
                    .find(|view| view.name == name)
                    .expect("registered source");
                assert_eq!(
                    query.to_string(PostgresQueryBuilder),
                    entry.rows(),
                    "{name}"
                );
            }
            assert_eq!(names.len(), 13);
        }
        #[test]
        fn reviewer_room_does_not_depend_on_ordinary_reader_views() {
            let sql = visible_room().to_string(PostgresQueryBuilder);
            for prefix in [
                "private.reader_",
                "private.dashboard_",
                r#""private"."reader_"#,
                r#""private"."dashboard_"#,
            ] {
                assert!(
                    !sql.contains(prefix),
                    "unexpected reader dependency {prefix}"
                );
            }
            for (name, _) in sources(Source::Local) {
                assert_eq!(
                    sql.matches(&format!(r#""{name}" AS ("#)).count(),
                    1,
                    "{name}"
                );
            }
            assert!(sql.contains(r#""private"."deletion_review_actor""#));
        }
    }
}
pub(super) use other::install as install_other;
pub(super) use remaining::install as install_remaining;
mod company {
    use crate::{RenderedProjection, commands::path};
    use sea_query::{Expr, ExprTrait, JoinType, Query};
    use std::sync::LazyLock;
    pub(super) static JOBS: LazyLock<RenderedProjection> = LazyLock::new(|| {
        let query = Query::select()
            .columns([("j", "id"), ("j", "title"), ("j", "created_at")])
            .expr_as(Expr::col(("o", "id")), "organisation_id")
            .expr_as(Expr::col(("o", "name")), "organisation_name")
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_job_owners"),
                "w",
                Expr::col(("w", "job_id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "dashboard_memberships"),
                "m",
                Expr::col(("m", "organisation_id")).equals(("w", "organisation_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("m", "organisation_id")),
            )
            .and_where(path().eq("/rpc/company_jobs_for_deletion"))
            .take();
        RenderedProjection::new("deletion_company_jobs", query)
    });
}
pub(super) mod locks {
    //! Installer-only relation locks. The lock view is non-updatable and returns
    //! no rows. Only the base and handover inventories grant source-table reads.
    use sea_query::{
        CommonTableExpression, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query,
        SelectStatement, UnionType, WithClause,
    };
    use std::io::{self, Write};
    mod relations {
        pub(super) const BASE: &[&str] = &[
            "private.academy_course_draft_requests",
            "private.academy_preparation_requests",
            "private.assignment_removal_appeals",
            "private.assignment_withdrawal_commands",
            "private.assignment_withdrawals",
            "private.chat_archive_messages",
            "private.chat_archives",
            "private.chat_content_versions",
            "private.chat_hidden_messages",
            "private.chat_mention_versions",
            "private.chat_message_draft_imports",
            "private.chat_message_replies",
            "private.chat_reply_requests",
            "private.chat_topic_invitations",
            "private.chat_topic_message_pins",
            "private.claim_revenue_ledger",
            "private.client_course_requests",
            "private.client_request_briefs",
            "private.client_request_revisions",
            "private.company_lecturer_decisions",
            "private.course_access_preparation",
            "private.course_assignment_attempts",
            "private.course_assignment_definitions",
            "private.course_assignment_extensions",
            "private.course_assignment_reviews",
            "private.course_assignments",
            "private.course_class_assignments",
            "private.course_closeout_reviews",
            "private.course_completion_policies",
            "private.course_completion_verifications",
            "private.course_content_drafts",
            "private.course_content_revisions",
            "private.course_creator_drafts",
            "private.course_evaluation_revisions",
            "private.course_evaluations",
            "private.course_exam_documents",
            "private.course_exam_preparation",
            "private.course_exam_results",
            "private.course_exam_settings",
            "private.course_exam_time_revisions",
            "private.course_instruction_receipts",
            "private.course_material_metadata_revisions",
            "private.course_meeting_links",
            "private.course_offer_mail_publications",
            "private.course_preparation_items",
            "private.course_prepared_days",
            "private.course_readiness_events",
            "private.course_readiness_settings",
            "private.course_readiness_tasks",
            "private.course_resources",
            "private.course_run_job_requests",
            "private.course_start_alerts",
            "private.course_start_policies",
            "private.course_submission_settings",
            "private.course_submissions",
            "private.course_teaching_outlines",
            "private.course_timed_exams",
            "private.course_weighted_policies",
            "private.course_welcome_revisions",
            "private.course_workspace_settings",
            "private.customer_order_receipts",
            "private.document_organisation",
            "private.emergency_assignment_days",
            "private.job_briefing_requests",
            "private.job_briefings",
            "private.job_commission_offers",
            "private.job_dispatch",
            "private.job_lifecycle_requests",
            "private.job_matching_requirements",
            "private.job_publication_invitees",
            "private.job_publication_plans",
            "private.job_publication_requests",
            "private.job_substitutions",
            "private.job_waitlist",
            "private.notification_email_outbox",
            "private.notification_push_outbox",
            "private.partial_teaching_replacements",
            "private.participant_chat_origins",
            "private.qualification_events",
            "private.qualification_evidence",
            "private.replacement_offers",
            "private.replacement_requests",
            "private.resource_comment_revisions",
            "private.resource_comments",
            "private.teaching_preparation",
            "private.training_assignment_delivery",
            "private.training_control_acknowledgements",
            "private.training_control_escalations",
            "private.training_course_copy_requests",
            "private.training_course_delivery",
            "private.training_offer_creator_drafts",
            "private.training_session_delivery",
            "public.assignment_sessions",
            "public.chat_members",
            "public.chat_message_revisions",
            "public.chat_rooms",
            "public.claim_events",
            "public.course_chat_activity",
            "public.course_runs",
            "public.course_sessions",
            "public.document_versions",
            "public.documents",
            "public.invoice_items",
            "public.invoices",
            "public.job_claims",
            "public.job_requirements",
            "public.job_sessions",
            "public.jobs",
            "public.message_reactions",
            "public.messages",
            "public.notifications",
            "public.profile_avatars",
        ];
    }
    pub(crate) fn role(login: &str) -> String {
        crate::trigger_verification::role_check(
            login,
            Expr::exists(crate::worker_login::removal(login)),
        )
    }
    pub(super) enum Scope {
        All,
        Other,
        Handover,
    }
    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }
    fn reg(name: &'static str) -> Expr {
        Expr::val(name).cast_as("regclass")
    }
    fn roots(names: &[&str]) -> SelectStatement {
        Query::select()
            .expr_as(
                Expr::from(
                    Func::cust("pg_catalog.unnest").arg(
                        Expr::val(names.iter().copied().map(String::from).collect::<Vec<_>>())
                            .cast_as("regclass[]"),
                    ),
                )
                .cast_as("oid"),
                "id",
            )
            .take()
    }
    fn targets(scope: Scope) -> SelectStatement {
        let mut children = Query::select();
        children
            .column(("k", "conrelid"))
            .from_as(("pg_catalog", "pg_constraint"), "k")
            .join_as(
                JoinType::InnerJoin,
                "roots",
                "r",
                c("r", "id").equals(("k", "confrelid")),
            )
            .and_where(c("k", "contype").eq("f"))
            .and_where(
                c("k", "connamespace")
                    .is_in(["public", "private"].map(|v| Expr::val(v).cast_as("regnamespace"))),
            );
        if matches!(scope, Scope::Other) {
            children.and_where(
                c("k", "conrelid")
                    .eq(reg("public.audit_events"))
                    .and(c("k", "conname").eq("audit_events_actor_id_fkey"))
                    .not(),
            );
        }
        let mut ids = match scope {
            Scope::Handover => roots(&[
                "private.company_dispatch_settings",
                "private.course_workspace_settings",
            ]),
            _ => Query::select().column("id").from("roots").take(),
        };
        ids.union(UnionType::Distinct, children).take()
    }
    pub(super) fn catalogue(names: &[&str], scope: Scope) -> WithClause {
        let mut clause = WithClause::new();
        for (name, query) in [("roots", roots(names)), ("targets", targets(scope))] {
            let mut cte = CommonTableExpression::new();
            cte.table_name(name).query(query);
            clause.cte(cte);
        }
        clause
    }

    pub(super) fn append(query: &mut SelectStatement, id: Expr, login: &str) {
        let relation = id.clone().cast_as("regclass");
        let ddl=Func::cust("pg_catalog.format")
        .arg("create or replace view private.deletion_lock_%s with (security_barrier=true) as select distinct 1 as guard from %s where false")
        .arg(id.clone()).arg(relation);
        let restrict = Func::cust("pg_catalog.format")
        .arg("revoke all on private.deletion_lock_%s from public,anon,authenticated,service_role")
        .arg(id.clone());
        let grant = Func::cust("pg_catalog.format")
            .arg("grant update on private.deletion_lock_%s to %I")
            .arg(id)
            .arg(login);
        query.expr(ddl).expr(restrict).expr(grant);
    }

    enum Access {
        Read,
        LockOnly,
    }
    fn emit(
        out: &mut impl Write,
        login: &str,
        clause: WithClause,
        access: Access,
    ) -> io::Result<()> {
        let mut query = Query::select();
        let id = Expr::col("id");
        if matches!(access, Access::Read) {
            query.expr(
                Func::cust("pg_catalog.format")
                    .arg("grant select on %s to %I")
                    .arg(id.clone().cast_as("regclass"))
                    .arg(login),
            );
        }
        append(&mut query, id, login);
        query
            .from("targets")
            .order_by("id", Order::Asc)
            .with_cte(clause);
        writeln!(out, "{}\n\\gexec", query.to_string(PostgresQueryBuilder))
    }
    pub(super) fn base(out: &mut impl Write, login: &str) -> io::Result<()> {
        emit(
            out,
            login,
            catalogue(relations::BASE, Scope::All),
            Access::Read,
        )
    }
    pub(crate) fn handover(out: &mut impl Write, login: &str) -> io::Result<()> {
        emit(
            out,
            login,
            catalogue(&["public.organisation_contacts"], Scope::Handover),
            Access::Read,
        )
    }
    pub(super) fn remaining(out: &mut impl Write, login: &str) -> io::Result<()> {
        emit(
            out,
            login,
            catalogue(
                &[
                    "public.forum_threads",
                    "public.forum_posts",
                    "public.forum_subscriptions",
                    "public.forum_reports",
                    "public.forum_post_revisions",
                    "public.wiki_pages",
                    "public.wiki_revisions",
                    "private.saved_job_views",
                ],
                Scope::All,
            ),
            Access::LockOnly,
        )
    }
    pub(super) fn audit(out: &mut impl Write, login: &str) -> io::Result<()> {
        let mut query = Query::select();
        append(&mut query, reg("public.audit_events").cast_as("oid"), login);
        writeln!(out, "{}\n\\gexec", query.to_string(PostgresQueryBuilder))
    }

    #[test]
    fn lock_only_scopes_never_grant_source_reads() {
        for mode in [remaining as fn(&mut Vec<u8>, &str) -> io::Result<()>, audit] {
            let mut sql = Vec::new();
            mode(&mut sql, "review_login").unwrap();
            let text = String::from_utf8(sql).unwrap();
            assert!(!text.contains("grant select"));
            assert!(text.contains("select distinct 1 as guard"));
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] =
    &[Projection::built("deletion_company_jobs", &company::JOBS)];
// Provision only a separately configured service identity. Do not grant
// table-level UPDATE for relation locks. The installer owns the non-updatable
// lock views. Confirmation verifies the actual locks before recording fences.
pub(super) fn validate(login: &str) -> std::io::Result<()> {
    if login.is_empty()
        || login.len() > 63
        || !login
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        || matches!(
            login,
            "authenticated" | "postgres" | "anon" | "service_role" | "authenticator" | "public"
        )
    {
        return Err(std::io::Error::other("invalid deletion service login"));
    }
    Ok(())
}
pub(super) fn install(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    validate(login)?;
    // Deletion review can be installed before the file worker. Use the same
    // protected document registry even on installations without website intake.
    crate::file_worker::write_website_attachments_ddl(out)?;
    let check = locks::role(login);
    writeln!(
        out,
        r#"
{check};
 grant usage on schema public,private,auth to "{login}";
 grant execute on function auth.uid() to "{login}";
 grant select on
 private.academy_course_draft_requests,
 private.academy_preparation_requests,
 private.assignment_removal_appeals,
 private.assignment_withdrawal_commands,
 private.assignment_withdrawals,
 private.chat_archive_messages,
 private.chat_archives,
 private.chat_content_versions,
 private.chat_hidden_messages,
 private.chat_mention_versions,
 private.chat_message_draft_imports,
 private.chat_message_replies,
 private.chat_reply_requests,
 private.chat_topic_invitations,
 private.chat_topic_message_pins,
 private.claim_revenue_ledger,
 private.client_course_requests,
 private.client_request_briefs,
 private.client_request_revisions,
 private.company_lecturer_decisions,
 private.course_access_preparation,
 private.course_assignment_attempts,
 private.course_assignment_definitions,
 private.course_assignment_extensions,
 private.course_assignment_reviews,
 private.course_assignments,
 private.course_attendance,
 private.course_class_assignments,
 private.course_closeout_reviews,
 private.course_completion_policies,
 private.course_completion_records,
 private.course_completion_verifications,
 private.course_content_drafts,
 private.course_content_revisions,
 private.course_creator_drafts,
 private.course_evaluation_revisions,
 private.course_evaluations,
 private.course_exam_documents,
 private.course_exam_preparation,
 private.course_exam_results,
 private.course_exam_settings,
 private.course_exam_time_revisions,
 private.course_feedback,
 private.course_h5p_packages,
 private.course_instruction_receipts,
 private.course_material_metadata_revisions,
 private.course_meeting_links,
 private.course_offer_mail_publications,
 private.course_preparation_items,
 private.course_prepared_days,
 private.course_quizzes,
 private.course_readiness_events,
 private.course_readiness_settings,
 private.course_readiness_tasks,
 private.course_resources,
 private.course_run_job_requests,
 private.course_scorm_packages,
 private.course_start_alerts,
 private.course_start_policies,
 private.course_submission_settings,
 private.course_submissions,
 private.course_teaching_outlines,
 private.course_text_exam_versions,
 private.course_timed_exams,
 private.course_weighted_exemptions,
 private.course_weighted_policies,
 private.course_weighted_reviews,
 private.course_welcome_revisions,
 private.course_workspace_settings,
 private.customer_order_receipts,
 private.deletion_operations,
 private.deletion_plans,
 private.deletion_storage_fences,
 private.document_organisation,
 private.emergency_assignment_days,
 private.installation_identity,
 private.job_briefing_requests,
 private.job_briefings,
 private.job_commission_offers,
 private.job_dispatch,
 private.job_lifecycle_requests,
 private.job_matching_requirements,
 private.job_publication_invitees,
 private.job_publication_plans,
 private.job_publication_requests,
 private.job_substitutions,
 private.job_waitlist,
 private.learning_program_courses,
 private.lti_course_registrations,
 private.notification_email_outbox,
 private.notification_push_outbox,
 private.partial_teaching_replacements,
 private.participant_chat_origins,
 private.qualification_events,
 private.qualification_evidence,
 private.replacement_offers,
 private.replacement_requests,
 private.resource_comment_revisions,
 private.resource_comments,
 private.support_tickets,
 private.teaching_preparation,
 private.training_assignment_delivery,
 private.training_control_acknowledgements,
 private.training_control_escalations,
 private.training_course_copy_requests,
 private.training_course_delivery,
 private.training_offer_creator_drafts,
 private.training_session_delivery,
 private.website_enquiries,
 public.assignment_sessions,
 public.audit_events,
 public.chat_members,
 public.chat_message_revisions,
 public.chat_rooms,
 public.claim_events,
 public.client_organisation_memberships,
 public.contracts,
 public.course_chat_activity,
 public.course_enrolments,
 public.course_reviews,
 public.course_runs,
 public.course_sessions,
 public.course_templates,
 public.document_versions,
 public.documents,
 public.invoice_items,
 public.invoices,
 public.job_claims,
 public.job_requirements,
 public.job_sessions,
 public.jobs,
 public.message_reactions,
 public.messages,
 public.notifications,
 public.organisations,
 public.payment_records,
 public.profile_avatars,
 public.profiles,
 public.role_permissions,
 public.user_roles to "{login}";
 grant update(id) on public.profiles,public.organisations,public.jobs,public.course_runs,private.deletion_plans to "{login}";
 grant update(user_id) on public.user_roles,public.client_organisation_memberships to "{login}";
 grant update(deleted_at) on public.documents to "{login}";
 grant insert(actor_id,kind,target_id,snapshot) on private.deletion_plans to "{login}";
 grant insert(actor_id,request_id,plan_id,kind,target_id,scope,objects,authority,organisation_id,authorization_context) on private.deletion_operations to "{login}";
 grant insert(bucket,path) on private.deletion_storage_fences to "{login}";
 grant insert(actor_id,action,resource_id,details) on public.audit_events to "{login}";

"#
    )?;
    locks::base(out, login)
}

// Additional installation only on explicit --deletion-platform selection.
// Keep the original review identity. No delete, truncate or source-table
// updates are granted here. Lock-only views are intentionally non-updatable.
pub(super) fn install_platform(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    validate(login)?;
    let visible = receipts::visible(login).to_string(sea_query::PostgresQueryBuilder);
    let record = receipts::record().to_string(sea_query::PostgresQueryBuilder);
    let check = reviewer_check(login);
    writeln!(
        out,
        r#"
{check};

create or replace view private.deletion_plan_receipts with(security_barrier=true) as
 {visible}
 with local check option;
revoke all on private.deletion_plan_receipts from public,anon,authenticated,service_role;
grant select on private.deletion_plan_receipts to "{login}";
create or replace view private.deletion_plan_record with(security_barrier=true) as
 {record}
 with cascaded check option;
revoke all on private.deletion_plan_record from public,anon,authenticated,service_role;
grant insert(actor_id,request_id,request_digest,operation_receipts) on private.deletion_plan_record to "{login}";
grant select(label_de) on public.topics to "{login}";
grant select(retained_at) on private.organisation_contract_files to "{login}";

"#
    )?;
    digest::Family::Platform.preview(out, login)
}
