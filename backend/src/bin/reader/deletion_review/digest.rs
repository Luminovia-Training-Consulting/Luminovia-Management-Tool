//! The reviewer owns key grants and lock views. Execution only extends
//! existing digest views for a confirmed operation in the current session.
use crate::commands::uid;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, QueryBuilder,
    SelectStatement, extension::postgres::PgBinOper,
};
use std::io::{self, Write};
mod inventory {
    //! Both installers must discover the same keys, without granting access to
    //! credential material or to unrelated foreign-key columns.
    use super::super::locks::{self, Scope};
    use super::{Family, relations};
    use sea_query::{
        BinOper, CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, SelectStatement,
        WithClause,
        extension::postgres::{PgBinOper, PgFunc},
    };

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }
    fn reg(name: &'static str) -> Expr {
        Expr::val(name).cast_as("regclass")
    }
    pub(super) fn root() -> Expr {
        c("t", "id").in_subquery(Query::select().column("id").from("roots").take())
    }
    fn constrained(relation: &'static str, columns: &'static str, kind: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("pg_catalog", "pg_constraint"), "k")
                .and_where(c("k", relation).equals(("t", "id")))
                .and_where(kind)
                .and_where(c("a", "attnum").eq(PgFunc::any(c("k", columns))))
                .take(),
        )
    }
    fn fields(family: Family) -> SelectStatement {
        let kind = || c("k", "contype");
        let child = constrained(
            "conrelid",
            "conkey",
            kind().eq("f").and(
                c("k", "confrelid").in_subquery(Query::select().column("id").from("roots").take()),
            ),
        );
        let referenced = constrained("confrelid", "confkey", kind().eq("f"));
        let id = || c("t", "id");
        let name = || c("a", "attname");
        let source = match family {
            Family::Platform => constrained("conrelid", "conkey", kind().is_in(["p", "f"]))
                .or(id()
                    .eq(reg("private.organisation_contract_files"))
                    .and(name().eq("retained_at"))),
            Family::Other => constrained("conrelid", "conkey", kind().eq("p"))
                .or(id()
                    .is_in(
                        [
                            "private.notification_email_outbox",
                            "private.notification_push_outbox",
                        ]
                        .map(reg),
                    )
                    .and(name().eq("state")))
                .or(id()
                    .eq(reg("private.course_resources"))
                    .and(name().eq("removed_at")))
                .or(id()
                    .eq(reg("public.notifications"))
                    .and(name().is_in(["kind", "resource_id"]))),
        };
        Query::select().columns([("t","id"),("a","attname")]).from_as("targets","t")
        .join_as(JoinType::InnerJoin,("pg_catalog","pg_attribute"),"a",c("a","attrelid").equals(("t","id")))
        .and_where(c("a","attnum").gt(0)).and_where(c("a","attisdropped").not())
        .and_where(child.or(root().and(source.or(referenced))))
        .and_where(name().binary(PgBinOper::RegexCaseInsensitive,"(password|credential|secret|token_hash|nonce_hash|hint_hash|private_key|ciphertext)").not())
        .take()
    }
    fn projections() -> SelectStatement {
        // The pinned SeaQuery release lacks per-aggregate ordering.
        let delimiter = Expr::val(",").binary(BinOper::Custom("ORDER BY"), Expr::col("attname"));
        let columns = Func::cust("pg_catalog.string_agg")
            .arg(Func::cust("pg_catalog.quote_ident").arg(Expr::col("attname")))
            .arg(delimiter);
        Query::select()
            .column("id")
            .expr_as(columns, "cols")
            .from("fields")
            .group_by_col("id")
            .take()
    }
    pub(super) fn catalogue(family: Family) -> WithClause {
        let mut clause = match family {
            Family::Other => locks::catalogue(relations::OTHER, Scope::Other),
            Family::Platform => locks::catalogue(relations::PLATFORM, Scope::All),
        };
        for (name, query) in [("fields", fields(family)), ("projections", projections())] {
            let mut cte = CommonTableExpression::new();
            cte.table_name(name).query(query);
            clause.cte(cte);
        }
        clause
    }
}
mod relations {
    pub(super) const PLATFORM: &[&str] = &[
        "private.academy_account_requests",
        "private.academy_course_instructors",
        "private.academy_course_material_intake",
        "private.academy_customer_settings",
        "private.academy_instructor_release_requests",
        "private.academy_organisation_requests",
        "private.account_organisation_creations",
        "private.announcement_acknowledgements",
        "private.announcement_publications",
        "private.announcement_revisions",
        "private.assignment_change_requests",
        "private.company_class_notes",
        "private.company_course_webhook_deliveries",
        "private.company_course_webhooks",
        "private.company_dispatch_settings",
        "private.company_integration_keys",
        "private.company_invoice_intake_claims",
        "private.company_invoice_intakes",
        "private.company_lecturer_blocks",
        "private.company_lecturers",
        "private.company_participant_activity",
        "private.company_participant_invitation_dispatches",
        "private.company_participant_link_requests",
        "private.company_participant_membership_commands",
        "private.company_participant_memberships",
        "private.company_premium_commands",
        "private.company_premium_settings",
        "private.company_rejection_finance_resolutions",
        "private.course_assignment_team_members",
        "private.course_assignment_teams",
        "private.course_attendance",
        "private.course_attendance_audit",
        "private.course_attendance_evidence",
        "private.course_bank_question_revisions",
        "private.course_bank_questions",
        "private.course_chat_protection_settings",
        "private.course_classes",
        "private.course_completion_records",
        "private.course_curriculum_reviews",
        "private.course_feedback",
        "private.course_gradebook_policies",
        "private.course_gradebook_revisions",
        "private.course_h5p_packages",
        "private.course_h5p_progress",
        "private.course_notebooks",
        "private.course_questions",
        "private.course_quiz_answer_drafts",
        "private.course_quiz_attempts",
        "private.course_quiz_bank_sources",
        "private.course_quiz_pool_blueprints",
        "private.course_quiz_pool_draws",
        "private.course_quiz_versions",
        "private.course_quizzes",
        "private.course_resource_acknowledgements",
        "private.course_scorm_packages",
        "private.course_template_planning_budgets",
        "private.course_text_exam_attempts",
        "private.course_text_exam_reviews",
        "private.course_text_exam_time_revisions",
        "private.course_text_exam_versions",
        "private.course_weighted_releases",
        "private.course_weighted_reviews",
        "private.course_xapi_delivery_status",
        "private.delivery_records",
        "private.expense_receipt_reservations",
        "private.internal_course_revenue",
        "private.invoice_exception_approvals",
        "private.invoice_review_requests",
        "private.invoice_series_approvals",
        "private.invoice_series_corrections",
        "private.invoice_series_credits",
        "private.invoice_series_repayments",
        "private.learning_portfolio_evidence",
        "private.learning_portfolio_shares",
        "private.learning_portfolio_uploads",
        "private.learning_program_courses",
        "private.learning_program_curriculum_revisions",
        "private.learning_program_members",
        "private.learning_program_path_exceptions",
        "private.learning_programs",
        "private.lecturer_expense_commands",
        "private.lecturer_expenses",
        "private.lms_competency_decisions",
        "private.lms_competency_framework_revisions",
        "private.lms_competency_frameworks",
        "private.lms_course_competency_pins",
        "private.lms_peer_entries",
        "private.lms_peer_matches",
        "private.lms_peer_rounds",
        "private.lti_ags_lineitems",
        "private.lti_ags_results",
        "private.lti_course_registrations",
        "private.lti_deep_link_selections",
        "private.lti_resource_links",
        "private.lti_subjects",
        "private.organisation_assignment_customer_policies",
        "private.organisation_contract_files",
        "private.organisation_takeover_exemptions",
        "private.portal_announcements",
        "private.qualification_states",
        "private.staff_assignment_requirement_overrides",
        "private.support_attachments",
        "private.teaching_timesheet_history",
        "private.teaching_timesheets",
        "private.training_block_assignment_approvals",
        "private.training_block_imports",
        "private.training_block_responses",
        "private.training_commercial_presets",
        "private.training_operational_presets",
        "private.training_venues",
        "private.wiki_revision_attachments",
        "private.wiki_revision_course_templates",
        "private.work_task_history",
        "private.work_tasks",
        "public.building_block_sources",
        "public.building_blocks",
        "public.client_organisation_memberships",
        "public.contract_acceptances",
        "public.contracts",
        "public.course_enrolments",
        "public.course_reviews",
        "public.course_template_topics",
        "public.course_templates",
        "public.global_events",
        "public.invitation_requests",
        "public.lecturer_availability",
        "public.organisation_contacts",
        "public.organisation_private_details",
        "public.organisations",
        "public.payment_records",
        "public.personal_events",
        "public.topics",
    ];
    pub(super) const OTHER: &[&str] = &[
        "private.academy_course_instructors",
        "private.academy_course_material_intake",
        "private.academy_instructor_release_requests",
        "private.academy_management_delegations",
        "private.account_api_access",
        "private.account_api_tokens",
        "private.account_creation_requests",
        "private.account_ui_preferences",
        "private.announcement_acknowledgements",
        "private.announcement_requests",
        "private.assignment_change_requests",
        "private.assignment_removal_appeals",
        "private.assignment_withdrawal_commands",
        "private.assignment_withdrawals",
        "private.attention_preferences",
        "private.calendar_json_command_receipts",
        "private.calendar_subscriptions",
        "private.chat_archive_messages",
        "private.chat_archives",
        "private.chat_content_versions",
        "private.chat_hidden_messages",
        "private.chat_mention_requests",
        "private.chat_mention_versions",
        "private.chat_message_draft_imports",
        "private.chat_message_replies",
        "private.chat_reply_requests",
        "private.chat_topic_invitations",
        "private.chat_topic_message_pins",
        "private.claim_revenue_ledger",
        "private.company_class_notes",
        "private.company_lecturer_blocks",
        "private.company_lecturer_decisions",
        "private.company_lecturers",
        "private.company_participant_invitation_dispatches",
        "private.company_participant_memberships",
        "private.company_rejection_finance_resolutions",
        "private.course_access_preparation",
        "private.course_assignment_attempts",
        "private.course_assignment_extensions",
        "private.course_assignment_reviews",
        "private.course_assignment_team_members",
        "private.course_attendance",
        "private.course_attendance_audit",
        "private.course_attendance_evidence",
        "private.course_catalogue_json_receipts",
        "private.course_completion_records",
        "private.course_completion_verifications",
        "private.course_evaluation_revisions",
        "private.course_evaluations",
        "private.course_exam_documents",
        "private.course_exam_preparation",
        "private.course_exam_results",
        "private.course_exam_time_revisions",
        "private.course_feedback",
        "private.course_gradebook_revisions",
        "private.course_h5p_packages",
        "private.course_h5p_progress",
        "private.course_instruction_receipts",
        "private.course_json_import_receipts",
        "private.course_material_metadata_revisions",
        "private.course_notebooks",
        "private.course_prepared_days",
        "private.course_quiz_answer_drafts",
        "private.course_quiz_attempts",
        "private.course_quiz_pool_draws",
        "private.course_resource_acknowledgements",
        "private.course_resources",
        "private.course_scorm_packages",
        "private.course_submissions",
        "private.course_teaching_outlines",
        "private.course_weighted_releases",
        "private.course_weighted_reviews",
        "private.customer_order_receipts",
        "private.dashboard_preferences",
        "private.delivery_preferences",
        "private.delivery_records",
        "private.document_organisation",
        "private.emergency_assignment_days",
        "private.expense_receipt_reservations",
        "private.global_event_requests",
        "private.invoice_exception_approvals",
        "private.invoice_review_requests",
        "private.invoice_series_approvals",
        "private.invoice_series_corrections",
        "private.invoice_series_credits",
        "private.job_briefing_requests",
        "private.job_direct_edit_receipts",
        "private.job_publication_invitees",
        "private.job_substitutions",
        "private.job_waitlist",
        "private.learning_portfolio_evidence",
        "private.learning_portfolio_uploads",
        "private.learning_program_members",
        "private.learning_program_path_exceptions",
        "private.lecturer_compensation",
        "private.lecturer_expense_commands",
        "private.lecturer_expenses",
        "private.lecturer_matching_preferences",
        "private.lecturer_takeover_exemptions",
        "private.lms_competency_decisions",
        "private.lms_peer_entries",
        "private.lms_peer_matches",
        "private.lti_ags_results",
        "private.lti_subjects",
        "private.notification_email_outbox",
        "private.notification_preferences",
        "private.notification_push_outbox",
        "private.partial_teaching_replacements",
        "private.participant_chat_origins",
        "private.person_ratings",
        "private.personal_event_series",
        "private.personal_favourites",
        "private.platform_json_plan_receipts",
        "private.push_subscriptions",
        "private.qualification_events",
        "private.qualification_evidence",
        "private.qualification_requests",
        "private.qualification_states",
        "private.replacement_offers",
        "private.saved_job_views",
        "private.staff_assignment_requirement_overrides",
        "private.staff_contact_visibility",
        "private.teaching_preparation",
        "private.teaching_timesheet_history",
        "private.teaching_timesheets",
        "private.training_assignment_delivery",
        "private.training_block_assignment_approvals",
        "private.training_block_responses",
        "private.training_course_copy_requests",
        "private.training_offer_creator_drafts",
        "private.user_login_aliases",
        "private.welcome_progress",
        "private.work_task_history",
        "private.work_tasks",
        "private.work_template_runs",
        "public.assignment_sessions",
        "public.chat_members",
        "public.chat_message_revisions",
        "public.claim_events",
        "public.client_organisation_memberships",
        "public.contract_acceptances",
        "public.contracts",
        "public.course_enrolments",
        "public.course_reviews",
        "public.document_versions",
        "public.documents",
        "public.forum_reports",
        "public.forum_subscriptions",
        "public.invitation_requests",
        "public.invoice_items",
        "public.invoices",
        "public.job_claims",
        "public.lecturer_availability",
        "public.lecturer_topics",
        "public.message_reactions",
        "public.messages",
        "public.notifications",
        "public.personal_events",
        "public.profile_avatars",
        "public.profile_details",
        "public.profiles",
        "public.user_roles",
    ];
}
#[derive(Clone, Copy)]
pub(super) enum Family {
    Platform,
    Other,
}

fn id() -> Expr {
    Expr::col(("t", "id"))
}
fn relation() -> Expr {
    id().cast_as("regclass")
}
fn cols() -> Expr {
    Expr::col(("p", "cols"))
}
fn source(name: &'static str) -> SelectStatement {
    Query::select().expr(1).from(("private", name)).take()
}

impl Family {
    fn name(self) -> &'static str {
        match self {
            Self::Platform => "digest",
            Self::Other => "other_digest",
        }
    }
    fn reviewed(self) -> Expr {
        let authorized = match self {
            Self::Other => Expr::exists(source("deletion_account_target"))
                .or(Expr::exists(source("deletion_document_target"))),
            Self::Platform => Expr::exists(
                source("installation_identity")
                    .and_where(Expr::col("singleton"))
                    .and_where(Expr::col("edition").eq("internal"))
                    .take(),
            )
            .and(Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("public", "profiles"), "a")
                    .and_where(Expr::col(("a", "id")).eq(uid()))
                    .and_where(Expr::col(("a", "active")))
                    .take(),
            )),
        };
        Expr::custom_keyword("SESSION_USER")
            .eq(Expr::custom_keyword("%L").cast_as("name"))
            .and(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
            .and(authorized)
    }
    fn executing(self, accounts: bool) -> Expr {
        let eligible = |kind, table| {
            Expr::col(("e", "kind")).eq(kind).and(Expr::exists(
                source(table)
                    .and_where(Expr::col("id").equals(("e", "target")))
                    .take(),
            ))
        };
        let gate = match self {
            Self::Platform => Expr::col(("e", "kind")).is_not_in(["document", "account"]),
            Self::Other if accounts => eligible("document", "deletion_document_target")
                .or(eligible("account", "deletion_account_target")),
            Self::Other => eligible("document", "deletion_document_target"),
        };
        let scope = Expr::col(("e", "scope")).binary(
            PgBinOper::Contains,
            Func::cust("pg_catalog.jsonb_build_array").arg(
                Func::cust("pg_catalog.jsonb_build_object")
                    .arg("table")
                    .arg(Expr::custom_keyword("%L").cast_as("text")),
            ),
        );
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "deletion_execution_context"), "e")
                .and_where(Expr::col(("e", "applied")).not())
                .and_where(gate)
                .and_where(scope)
                .take(),
        )
    }
    fn query(self, preview: bool) -> SelectStatement {
        Query::select()
            .from_as(if preview { "targets" } else { "roots" }, "t")
            .join_as(
                JoinType::InnerJoin,
                "projections",
                "p",
                Expr::col(("p", "id")).equals(("t", "id")),
            )
            .order_by(("t", "id"), Order::Asc)
            .with_cte(inventory::catalogue(self))
            .take()
    }
    fn views(self, reviewer: &str, executor: Option<(&str, bool)>) -> [Expr; 3] {
        let mut gate = self.reviewed();
        if let Some((_, accounts)) = executor {
            gate = gate.or(self.executing(accounts));
        }
        let mut condition = String::new();
        PostgresQueryBuilder.prepare_expr(&gate, &mut condition);
        let name = format!("private.deletion_{}_%s", self.name());
        let template = format!(
            "create or replace view {name} with (security_barrier=true) as select %s,pg_catalog.md5(pg_catalog.to_jsonb(row_data)::text) review_hash from %s row_data where {condition}"
        );
        let mut view = Func::cust("pg_catalog.format")
            .arg(template)
            .arg(id())
            .arg(cols())
            .arg(relation())
            .arg(reviewer);
        let login = if let Some((worker, _)) = executor {
            view = view.arg(relation().cast_as("text"));
            worker
        } else {
            reviewer
        };
        [
            view.into(),
            Func::cust("pg_catalog.format")
                .arg(format!(
                    "revoke all on {name} from public,anon,authenticated,service_role"
                ))
                .arg(id())
                .into(),
            Func::cust("pg_catalog.format")
                .arg(format!("grant select on {name} to %I"))
                .arg(id())
                .arg(login)
                .into(),
        ]
    }
    pub(super) fn preview(self, out: &mut impl Write, login: &str) -> io::Result<()> {
        let mut query = self.query(true);
        query.expr(
            Func::cust("pg_catalog.format")
                .arg("grant select(%s) on %s to %I")
                .arg(cols())
                .arg(relation())
                .arg(login),
        );
        super::locks::append(&mut query, id(), login);
        for expr in self.views(login, None) {
            query.expr(Expr::case(inventory::root(), expr));
        }
        writeln!(out, "{}\n\\gexec", query.to_string(PostgresQueryBuilder))
    }
    pub(super) fn executor(
        self,
        out: &mut impl Write,
        reviewer: &str,
        worker: &str,
        accounts: bool,
    ) -> io::Result<()> {
        let privilege = |login: &str, table: Expr| {
            Expr::from(
                Func::cust("pg_catalog.has_table_privilege")
                    .arg(login.to_owned())
                    .arg(table)
                    .arg("SELECT"),
            )
        };
        let mut query = self.query(false);
        for expr in self.views(reviewer, Some((worker, accounts))) {
            query.expr(expr);
        }
        query
            .and_where(privilege(
                reviewer,
                Func::cust("pg_catalog.format")
                    .arg(format!("private.deletion_{}_%s", self.name()))
                    .arg(id())
                    .into(),
            ))
            .and_where(privilege(worker, id()).not());
        if matches!(self, Self::Other) && !accounts {
            query.and_where(relation().cast_as("text").is_in([
                "public.documents",
                "public.document_versions",
                "public.profile_avatars",
                "private.document_organisation",
                "private.qualification_evidence",
                "private.qualification_events",
                "private.course_submissions",
                "private.course_exam_results",
                "private.course_resources",
                "private.course_assignment_attempts",
                "private.course_assignment_reviews",
                "public.notifications",
                "private.notification_email_outbox",
                "private.customer_order_receipts",
            ]));
        }
        writeln!(out, "{}\n\\gexec", query.to_string(PostgresQueryBuilder))
    }
}

#[cfg(test)]
mod tests {
    use super::{Family, relations};
    use std::collections::BTreeSet;

    #[test]
    fn root_sets_are_unique_and_schema_qualified() {
        for names in [relations::PLATFORM, relations::OTHER] {
            assert_eq!(names.len(), names.iter().collect::<BTreeSet<_>>().len());
            assert!(
                names
                    .iter()
                    .all(|n| n.starts_with("private.") || n.starts_with("public."))
            );
        }
    }

    #[test]
    fn execution_never_copies_source_grants_or_lock_privileges() {
        for family in [Family::Platform, Family::Other] {
            let mut buffer = Vec::new();
            family.preview(&mut buffer, "review_login").unwrap();
            let preview = String::from_utf8(buffer).unwrap();
            assert!(preview.contains("grant select(%s)"));
            assert!(!preview.contains("deletion_execution_context"));
            for accounts in [true, false] {
                let mut out = Vec::new();
                family
                    .executor(&mut out, "review_login", "remove_login", accounts)
                    .unwrap();
                let sql = String::from_utf8(out).unwrap();
                assert!(!sql.contains("grant select(%s)"));
                assert!(!sql.contains("grant update"));
                for expected in [
                    "deletion_execution_context",
                    "has_table_privilege",
                    "token_hash",
                    "private_key",
                    "ciphertext",
                    "~*",
                ] {
                    assert!(sql.contains(expected), "{expected}");
                }
                assert_eq!(
                    sql.contains("audit_events_actor_id_fkey"),
                    matches!(family, Family::Other)
                );
            }
        }
    }
}
