//! Emit an atomic, dependency-ordered set of read projections. The schema
//! owner pipes this into psql. The API process has no installation privilege.
// Render typed projections once and reuse them for dependency discovery
// and installation. The name belongs to the static reader registry.
macro_rules! built_view {
    ($name:literal, $statement:expr $(,)?) => {{
        static QUERY: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
            let query: sea_query::SelectStatement = $statement;
            query.to_string(sea_query::PostgresQueryBuilder)
        });
        crate::Projection::built($name, &QUERY)
    }};
}

#[path = "common/exam_papers.rs"]
mod exam_papers;
#[path = "common/outline_dao.rs"]
mod outline_dao;
#[path = "common/training_dao.rs"]
mod training_dao;
#[path = "reader/academy.rs"]
mod academy;
#[path = "reader/academy_profile.rs"]
mod academy_profile;
#[path = "reader/academy_upload.rs"]
mod academy_upload;
#[path = "reader/access.rs"]
mod access;
#[path = "reader/access_files.rs"]
mod access_files;
#[path = "reader/account.rs"]
mod account;
#[path = "reader/accounting.rs"]
mod accounting;
#[path = "reader/activity_facts.rs"]
mod activity_facts;
#[path = "reader/activity_wire.rs"]
mod activity_wire;
#[path = "reader/admin_activity.rs"]
mod admin_activity;
#[path = "reader/allocation.rs"]
mod allocation;
#[path = "reader/analytics.rs"]
mod analytics;
#[path = "reader/api_access.rs"]
mod api_access;
#[path = "reader/appeals.rs"]
mod appeals;
#[path = "reader/archive.rs"]
mod archive;
#[path = "reader/archives.rs"]
mod archives;
#[path = "reader/assessments.rs"]
mod assessments;
#[path = "reader/assistance.rs"]
mod assistance;
#[path = "reader/attendance.rs"]
mod attendance;
#[path = "reader/audience.rs"]
mod audience;
#[path = "reader/audit_producers.rs"]
mod audit_producers;
#[path = "reader/billing_upload.rs"]
mod billing_upload;
#[path = "reader/branding.rs"]
mod branding;
#[path = "reader/calendar_effects.rs"]
mod calendar_effects;
#[path = "reader/catalogue.rs"]
mod catalogue;
#[path = "reader/catalogue_courses.rs"]
mod catalogue_courses;
#[path = "reader/changes.rs"]
mod changes;
#[path = "reader/channels.rs"]
mod channels;
#[path = "reader/chat.rs"]
mod chat;
#[path = "reader/chat_trigger.rs"]
mod chat_trigger;
#[path = "reader/chat_effects.rs"]
mod chat_effects;
#[path = "reader/chat_history.rs"]
mod chat_history;
#[path = "reader/chat_write.rs"]
mod chat_write;
#[path = "reader/claims.rs"]
mod claims;
#[path = "reader/classes.rs"]
mod classes;
#[path = "reader/commands.rs"]
mod commands;
#[path = "reader/comments.rs"]
mod comments;
#[path = "reader/commerce.rs"]
mod commerce;
#[path = "reader/commercial.rs"]
mod commercial;
#[path = "reader/company_changes.rs"]
mod company_changes;
#[path = "reader/consent.rs"]
mod consent;
#[path = "reader/consent_effects.rs"]
mod consent_effects;
#[path = "reader/control.rs"]
mod control;
#[path = "reader/correction.rs"]
mod correction;
#[path = "reader/course_series.rs"]
mod course_series;
#[path = "reader/coursework.rs"]
mod coursework;
#[path = "reader/creation.rs"]
mod creation;
#[path = "reader/creator.rs"]
mod creator;
#[path = "reader/deletion_index.rs"]
mod deletion_index;
#[path = "reader/deletion_review.rs"]
mod deletion_review;
#[path = "reader/delivery.rs"]
mod delivery;
#[path = "reader/delivery_events.rs"]
mod delivery_events;
#[path = "reader/discovery.rs"]
mod discovery;
#[path = "reader/discussions.rs"]
mod discussions;
#[path = "reader/dispatch.rs"]
mod dispatch;
#[path = "reader/edge_users.rs"]
mod edge_users;
#[path = "reader/editor.rs"]
mod editor;
#[path = "reader/emergency.rs"]
mod emergency;
#[path = "reader/enquiries.rs"]
mod enquiries;
#[path = "reader/enrolments.rs"]
mod enrolments;
#[path = "reader/entry_worker.rs"]
mod entry_worker;
#[path = "reader/evaluation.rs"]
mod evaluation;
#[path = "reader/evidence.rs"]
mod evidence;
#[path = "reader/exams.rs"]
mod exams;
#[path = "reader/exchange.rs"]
mod exchange;
#[path = "reader/expenses.rs"]
mod expenses;
#[path = "reader/feed.rs"]
mod feed;
#[path = "reader/feedback.rs"]
mod feedback;
#[path = "reader/file_worker.rs"]
mod file_worker;
#[path = "reader/files_admin.rs"]
mod files_admin;
#[path = "reader/forum.rs"]
mod forum;
#[path = "reader/framework.rs"]
mod framework;
#[path = "reader/grading.rs"]
mod grading;
#[path = "reader/handoffs.rs"]
mod handoffs;
#[path = "reader/handover.rs"]
mod handover;
#[path = "reader/identity.rs"]
mod identity;
#[path = "reader/identity_profiles.rs"]
mod identity_profiles;
#[path = "reader/identity_worker.rs"]
mod identity_worker;
#[path = "reader/import_orders.rs"]
mod import_orders;
#[path = "reader/inbox.rs"]
mod inbox;
#[path = "reader/integration_worker.rs"]
mod integration_worker;
#[path = "reader/integrations.rs"]
mod integrations;
#[path = "reader/invitations.rs"]
mod invitations;
#[path = "reader/invitations_admin.rs"]
mod invitations_admin;
#[path = "reader/invoice_cases.rs"]
mod invoice_cases;
#[path = "reader/jobs.rs"]
mod jobs;
#[path = "reader/knowledge.rs"]
mod knowledge;
#[path = "reader/launch_worker.rs"]
mod launch_worker;
#[path = "reader/launches.rs"]
mod launches;
#[path = "reader/learning.rs"]
mod learning;
#[path = "reader/learning_effects.rs"]
mod learning_effects;
#[path = "reader/learning_files.rs"]
mod learning_files;
#[path = "reader/learning_history.rs"]
mod learning_history;
#[path = "reader/learning_notices.rs"]
mod learning_notices;
#[path = "reader/learning_remaining.rs"]
mod learning_remaining;
#[path = "reader/learning_scan.rs"]
mod learning_scan;
#[path = "reader/lifecycle.rs"]
mod lifecycle;
#[path = "reader/lti.rs"]
mod lti;
#[path = "reader/mail_settings.rs"]
mod mail_settings;
#[path = "reader/mail_worker.rs"]
mod mail_worker;
#[path = "reader/materials.rs"]
mod materials;
#[path = "reader/messaging.rs"]
mod messaging;
#[path = "reader/notice_policy.rs"]
mod notice_policy;
#[path = "reader/notification_create.rs"]
mod notification_create;
#[path = "reader/offer_mail.rs"]
mod offer_mail;
#[path = "reader/orders.rs"]
mod orders;
#[path = "reader/organisations.rs"]
mod organisations;
#[path = "reader/oversight.rs"]
mod oversight;
#[path = "reader/package_upload.rs"]
mod package_upload;
#[path = "reader/packages.rs"]
mod packages;
#[path = "reader/participant_hooks.rs"]
mod participant_hooks;
#[path = "reader/participants.rs"]
mod participants;
#[path = "reader/password_facts.rs"]
mod password_facts;
#[path = "reader/pathways.rs"]
mod pathways;
#[path = "reader/payments.rs"]
mod payments;
#[path = "reader/people.rs"]
mod people;
#[path = "reader/placement.rs"]
mod placement;
#[path = "reader/plan.rs"]
mod plan;
#[path = "reader/plan_catalogue.rs"]
mod plan_catalogue;
#[path = "reader/plan_course_tools.rs"]
mod plan_course_tools;
#[path = "reader/plan_learning.rs"]
mod plan_learning;
#[path = "reader/plan_operations.rs"]
mod plan_operations;
#[path = "reader/plan_preferences.rs"]
mod plan_preferences;
#[path = "reader/planner.rs"]
mod planner;
#[path = "reader/planner_blocks.rs"]
mod planner_blocks;
#[path = "reader/portable.rs"]
mod portable;
#[path = "reader/portal.rs"]
mod portal;
#[path = "reader/preferences.rs"]
mod preferences;
#[path = "reader/pricing.rs"]
mod pricing;
#[path = "reader/profile_handoff.rs"]
mod profile_handoff;
#[path = "reader/profiles.rs"]
mod profiles;
#[path = "reader/progress.rs"]
mod progress;
#[path = "reader/projection_refresh.rs"]
mod projection_refresh;
#[path = "reader/publication.rs"]
mod publication;
#[path = "reader/publication_notices.rs"]
mod publication_notices;
#[path = "reader/pwa.rs"]
mod pwa;
#[path = "reader/qualifications.rs"]
mod qualifications;
#[path = "reader/ratings.rs"]
mod ratings;
#[path = "reader/website_registry.rs"]
mod website_registry;
#[path = "reader/readiness.rs"]
mod readiness;
#[path = "reader/receipts.rs"]
mod receipts;
#[path = "reader/reconciliation.rs"]
mod reconciliation;
#[path = "reader/release.rs"]
mod release;
#[path = "reader/removal.rs"]
mod removal;
#[path = "reader/removal_account.rs"]
mod removal_account;
#[path = "reader/removal_assignment.rs"]
mod removal_assignment;
#[path = "reader/removal_auth.rs"]
mod removal_auth;
#[path = "reader/removal_cleanup.rs"]
mod removal_cleanup;
#[path = "reader/removal_dependents.rs"]
mod removal_dependents;
#[path = "reader/removal_storage.rs"]
mod removal_storage;
#[path = "reader/replacements.rs"]
mod replacements;
#[path = "reader/requests.rs"]
mod requests;
#[path = "reader/reservations.rs"]
mod reservations;
#[path = "reader/retirement.rs"]
mod retirement;
#[path = "reader/retirement_inventory.rs"]
mod retirement_inventory;
#[path = "reader/retirement_private.rs"]
mod retirement_private;
#[path = "reader/revision_compat.rs"]
mod revision_compat;
#[path = "reader/role_admission.rs"]
mod role_admission;
#[path = "reader/roster.rs"]
mod roster;
#[path = "reader/search.rs"]
mod search;
#[path = "reader/series.rs"]
mod series;
#[path = "reader/settlement.rs"]
mod settlement;
#[path = "reader/slot_write.rs"]
mod slot_write;
#[path = "reader/staff_accounts.rs"]
mod staff_accounts;
#[path = "reader/staff_api.rs"]
mod staff_api;
#[path = "reader/submission.rs"]
mod submission;
#[path = "reader/targets.rs"]
mod targets;
#[path = "reader/topics.rs"]
mod topics;
#[path = "reader/training.rs"]
mod training;
#[path = "reader/trigger_inventory.rs"]
mod trigger_inventory;
#[path = "reader/webhook_worker.rs"]
mod webhook_worker;
#[path = "reader/wiki.rs"]
mod wiki;
#[path = "reader/reader_scope.rs"]
mod reader_scope;
#[path = "reader/work.rs"]
mod work;
#[path = "reader/workflow.rs"]
mod workflow;
#[path = "reader/workspace.rs"]
mod workspace;
#[path = "reader/writers.rs"]
mod writers;
use std::io::{self, Write};

#[path = "reader/ordering.rs"]
mod ordering;

enum ProjectionRows {
    Literal(&'static str),
    Built(&'static std::sync::LazyLock<String>),
}
struct Projection {
    name: &'static str,
    source: ProjectionRows,
}
impl Projection {
    const fn new(name: &'static str, rows: &'static str) -> Self {
        Self { name, source: ProjectionRows::Literal(rows) }
    }
    const fn built(name: &'static str, query: &'static std::sync::LazyLock<String>) -> Self {
        Self { name, source: ProjectionRows::Built(query) }
    }
    fn rows(&self) -> &'static str {
        match self.source {
            ProjectionRows::Literal(rows) => rows,
            ProjectionRows::Built(query) => query.as_str(),
        }
    }
    fn emit(&self, out: &mut impl Write, login: &str) -> io::Result<()> {
        self.emit_rows(out, login, self.rows())
    }
    fn emit_rows(&self, out: &mut impl Write, login: &str, rows: &str) -> io::Result<()> {
        // Storage guards must reject untrusted versions before their paths
        // or names cross the database boundary. Use the worker's receipts,
        // keeping the edition restriction explicit in each scoped view.
        let expanded;
        let rows = if rows.contains("__FILE_RECEIPT__") {
            use luminovia_backend::file_verification::{
                ACADEMY_FORMAT, FILE_VALIDATION_RECEIPT, SCANNER_PREFIX,
            };
            let current = format!(
                "v.scanner_version like '{SCANNER_PREFIX}%' or v.scanner_version='{FILE_VALIDATION_RECEIPT}'"
            );
            let legacy = format!("v.scanner_version='{ACADEMY_FORMAT}'");
            expanded = rows
                .replace("__FILE_RECEIPT__", &current)
                .replace("__ACADEMY_RECEIPT__", &legacy);
            expanded.as_str()
        } else {
            rows
        };
        let name = self.name;
        writeln!(
            out,
            "create or replace view private.{name} with (security_barrier=true) as"
        )?;
        // Never allow an ordinary authenticated gateway connection to use the
        // internal projections, including those installed on earlier releases.
        if name == "dashboard_reader" {
            writeln!(
                out,
                "{};",
                rows.replace(":'finance_reader'", &format!("'{login}'"))
            )?;
        } else if let Some(predicate) = revision_compat::predicate(
            name,
            luminovia_backend::invoice_repository::revision_statements(name),
        )? {
            writeln!(
                out,
                "select source.* from ({rows}) source where (select authorized from private.dashboard_reader) and {predicate};"
            )?;
        } else {
            writeln!(
                out,
                "select source.* from ({}) source where (select authorized from private.dashboard_reader);",
                rows
            )?;
        }
        writeln!(
            out,
            "revoke all on private.{name} from public, anon, service_role, authenticated;"
        )?;
        // These intermediates are only consumed through narrower views.
        if name == "timed_student_paper"
            || name == "upload_exam_submitted"
            || name.starts_with("reader_chat_")
            || name.starts_with("reader_ws_")
            || name.starts_with("reader_deletion_")
            || matches!(
                name,
                "forecast_confirmed"
                    | "notice_course_events"
                    | "notice_course_files"
                    | "notice_assignments"
                    | "notice_feedback"
                    | "notice_contacts"
            )
            || matches!(
                name,
                "learning_organisations"
                    | "learning_teachers"
                    | "delivery_scope"
                    | "framework_evidence"
                    | "learning_file_documents"
                    | "learning_file_fences"
                    | "learning_file_context"
                    | "learning_file_resources"
                    | "learning_file_retained_scope"
                    | "reader_materials_scope"
                    | "coursework_roster"
                    | "coursework_attachments"
                    | "integration_authorities"
                    | "integration_hook_facts"
                    | "integration_key_facts"
                    | "search_runs"
                    | "reader_job_links"
                    | "reader_job_owners"
                    | "reader_blocked_jobs"
                    | "reader_company_blocks"
                    | "reader_teacher_jobs"
                    | "reader_task_rooms"
                    | "reader_unblocked_jobs"
                    | "reader_visible_jobs"
                    | "reader_customer_jobs"
                    | "reader_customer_runs"
                    | "reader_fenced_runs"
                    | "reader_mfa"
                    | "portable_clean_files"
            )
        {
            return Ok(());
        }
        writeln!(out, "grant select on private.{name} to authenticated;")
    }
}
#[path = "reader/refresh_plan.rs"]
mod refresh_plan;

fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1).peekable();
    let mut out = io::BufWriter::new(io::stdout().lock());
    if args.len() == 1 && args.peek().map(String::as_str) == Some("--refresh-plan") {
        return refresh_plan::run(&mut out);
    }
    emit(args, &mut out)?;
    out.flush()
}

fn valid(v: &String) -> bool {
    !v.is_empty()
        && v.len() <= 63
        && v.starts_with(|c: char| c.is_ascii_lowercase())
        && v.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !matches!(
            v.as_str(),
            "anon"
                | "postgres"
                | "supabase_admin"
                | "authenticated"
                | "authenticator"
                | "service_role"
        )
}

fn emit(mut args: impl Iterator<Item = String>, mut out: impl Write) -> io::Result<()> {
    let first = args.next();
    if let Some(mode @ ("--trigger-inventory" | "--trigger-status")) = first.as_deref() {
        if args.next().is_some() {
            return Err(io::Error::other("unexpected trigger inventory argument"));
        }
        return if mode == "--trigger-inventory" {
            trigger_inventory::query(&mut out)
        } else {
            trigger_inventory::status(&mut out)
        };
    }
    // Same source as the package metadata. This command emits no DDL.
    if first.as_deref() == Some("--projection-inventory") {
        if args.next().is_some() {
            return Err(io::Error::other("unexpected inventory argument"));
        }
        return out.write_all(include_bytes!("reader/projection-inventory.json"));
    }
    if matches!(
        first.as_deref(),
        Some("--removal-worker" | "--removal-account-worker" | "--removal-pin")
    ) {
        let usage = || {
            io::Error::other(
                "expected --removal-worker REVIEW EXECUTOR or --removal-account-worker REVIEW EXECUTOR or --removal-pin EXECUTOR SOCKET DATABASE",
            )
        };
        let login = args.next().filter(valid).ok_or_else(usage)?;
        if first.as_deref() == Some("--removal-pin") {
            let socket = args.next().ok_or_else(usage)?;
            let database = args
                .next()
                .filter(|_| args.next().is_none())
                .ok_or_else(usage)?;
            return removal::pin(&login, &socket, &database);
        }
        let worker = args
            .next()
            .filter(valid)
            .filter(|_| args.next().is_none())
            .ok_or_else(usage)?;
        let accounts = first.as_deref() == Some("--removal-account-worker");
        return removal::install(&mut out, &login, &worker, accounts);
    }
    if matches!(
        first.as_deref(),
        Some("--retirement-inventory" | "--retirement-queue" | "--retirement-status")
    ) {
        if args.next().is_some() {
            return Err(retirement::reject());
        }
        return if first.as_deref() == Some("--retirement-inventory") {
            retirement_inventory::query(&mut out)
        } else {
            retirement_inventory::queue(&mut out, first.as_deref() == Some("--retirement-status"))
        };
    }
    if first.as_deref() == Some("--private-retirement-catalogue") {
        let names = args
            .next()
            .filter(|_| args.next().is_none())
            .ok_or_else(|| io::Error::other("Expected sorted private business RPC names"))?;
        return retirement_private::catalogue(&mut out, &names);
    }
    if first.as_deref() == Some("--private-retirement-plan") {
        let (Some(catalogue), Some(review), Some(pin), None) =
            (args.next(), args.next(), args.next(), args.next())
        else {
            return Err(io::Error::other(
                "Expected catalogue, reviewed manifest and manifest SHA-256",
            ));
        };
        return retirement_private::plan(&mut out, &catalogue, &review, &pin);
    }
    if first.as_deref() == Some("--retirement-catalogue") {
        let names = args
            .next()
            .filter(|_| args.next().is_none())
            .ok_or_else(|| io::Error::other("Expected sorted RPC names"))?;
        return retirement::catalogue(&mut out, &names);
    }
    if first.as_deref() == Some("--retirement-plan") {
        let (Some(catalogue), Some(review), Some(pin), None) =
            (args.next(), args.next(), args.next(), args.next())
        else {
            return Err(io::Error::other(
                "Expected catalogue, reviewed manifest and manifest SHA-256",
            ));
        };
        return retirement::plan(&mut out, &catalogue, &review, &pin);
    }
    if first.as_deref() == Some("--profile-handoff") {
        let login = args
            .next()
            .filter(valid)
            .ok_or_else(|| io::Error::other("expected dedicated identity worker login"))?;
        let installation = args
            .next()
            .filter(|_| args.next().is_none())
            .ok_or_else(|| io::Error::other("expected installation UUID"))?;
        return profile_handoff::emit(&mut out, &login, &installation);
    }
    if first.as_deref() == Some("--webhook-worker") {
        let login = args
            .next()
            .filter(valid)
            .filter(|_| args.next().is_none())
            .ok_or_else(|| io::Error::other("Expected dedicated webhook worker login"))?;
        writeln!(out, "begin; set local search_path=pg_catalog;")?;
        webhook_worker::install(&mut out, &login)?;
        return writeln!(out, "commit;");
    }
    if first.as_deref() == Some("--retire-aggregates") && args.next().is_none() {
        writeln!(out, "begin; set local search_path=pg_catalog;")?;
        chat_history::retire_aggregates(&mut out)?;
        writeln!(
            out,
            "drop view if exists private.ws_catalogue_courses,private.ws_course_scope,
             private.ws_contacts,private.ws_sessions,private.progress_closeout_people,
             private.progress_quiz,private.ws_best,private.organisation_schedule_course,private.organisation_schedule_facts,
             private.change_offers,private.change_source_v2,private.change_source_v3,
             private.correction_assignments_v2,private.series_claims_v2,
             private.discovery_confirmation,private.discovery_confirmation_fee,private.discovery_confirmation_place,
             private.discovery_contracts,private.discovery_owned,private.organisation_schedule_jobs,
             private.timed_schedule_facts,private.timed_allowance_facts,private.timed_roster,
             private.learning_decisions,private.plan_tool_run,private.handover_qualifications,
             private.att_lessons,private.att_sign_current,private.progress_reviews,
             private.assessment_text_people,private.assessment_timed,private.assessment_text_extra,
             private.ws_catalogue_runs,private.ws_course_facts,
             private.learning_file_current,private.learning_file_framework,
             private.start_runs,private.start_meeting_candidate,
             private.notice_grades,
             private.assessment_text_review,
             private.training_settings,private.timed_preparation,
             private.assessment_papers,private.assessment_files,
             private.correction_assignment_terms,private.evidence_records,private.block_prior,private.block_eligibility,private.claim_rule_facts,
             private.notice_claims,
             private.history_room_list,
             private.ws_repeat,private.ws_prompt_facts,private.ws_draw,private.staff_finance_base,private.forecast_versions,private.forecast_base,private.forecast_claim_starts,private.forecast_offer_inputs,private.control_jobs,private.analytics_jobs,
             private.start_run_index,private.learning_runs,private.academy_archive_start,private.target_catalogue_fields_v2,private.paths_runs,private.reader_release_inputs,private.organisation_course_jobs,
             private.assessment_quiz_shape,private.library_offers,private.intake_jobs,private.intake_courses,private.release_items,private.swap_assignments,private.release_claims,
             private.analytics_claims,private.analytics_claim_amounts,private.commission_claim_inputs,private.earning_claim_inputs,private.grading_work,private.paths_attempts,private.reservation_latest,private.learning_grades,private.learning_submissions,private.materials_sources,private.passport_entries,private.learning_pin_heads,private.staff_finance_claims,private.forecast_claim_inputs,private.reconcile_claims,private.ws_catalogue_facts,private.ws_details restrict;"
        )?;
        writeln!(
            out,
            "drop view if exists private.workflow_template_count,private.plan_ops_template_count,private.reservation_rate,private.academy_capacity_facts,private.academy_staff_conflicts,private.academy_publish_facts,private.academy_staff_chat_references,private.np_optional,private.np_busy,private.upload_package_status restrict; commit;"
        )?;
        return Ok(());
    }
    if first.as_deref() == Some("--mail-worker") {
        let login = args
            .next()
            .filter(valid)
            .filter(|_| args.next().is_none())
            .ok_or_else(|| io::Error::other("Expected dedicated mail login"))?;
        return mail_worker::service_views(&mut out, &login);
    }
    if let Some(
        flag @ ("--billing-worker"
        | "--files-worker"
        | "--entry-worker"
        | "--integration-worker"
        | "--launch-worker"
        | "--identity-worker"
        | "--identity-worker-profiles"
        | "--identity-worker-no-profiles"),
    ) = first.as_deref()
    {
        let login = args
            .next()
            .filter(valid)
            .filter(|_| args.next().is_none())
            .ok_or_else(|| io::Error::other("Expected dedicated worker login"))?;
        writeln!(out, "begin; set local search_path=pg_catalog;")?;
        if flag == "--identity-worker" {
            projection_refresh::identity(&mut out, &login)?;
        } else if matches!(
            flag,
            "--identity-worker-profiles" | "--identity-worker-no-profiles"
        ) {
            let provision_profiles = flag == "--identity-worker-profiles";
            identity_worker::service_views(&mut out, &login, provision_profiles)?;
            if provision_profiles {
                identity_profiles::install(&mut out, &login)?;
            }
        } else {
            writeln!(out,"select (case when exists(select from pg_roles r where r.rolname='{login}' and r.rolcanlogin
             and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication or r.rolbypassrls)
             and pg_has_role(r.oid,'service_role','SET')
             and not exists(select from pg_auth_members m where m.member=r.oid and (m.roleid<>'service_role'::regrole or m.inherit_option or m.admin_option)))
             then '{login}' else '' end)::regrole;")?;
            match flag {
                "--integration-worker" => integration_worker::service_views(&mut out, &login)?,
                "--entry-worker" => entry_worker::service_views(&mut out, &login)?,
                "--launch-worker" => launch_worker::service_views(&mut out, &login)?,
                "--files-worker" => {
                    file_worker::service_views(&mut out, &login)?;
                    learning_scan::service_views(&mut out, &login)?;
                    billing_upload::service_views(&mut out, &login)?;
                }
                _ => billing_upload::service_views(&mut out, &login)?,
            }
            if matches!(flag, "--files-worker" | "--billing-worker") {
                admin_activity::upload(&mut out, &login)?;
            }
        }
        if flag != "--entry-worker" {
            match flag {
                "--files-worker" => {
                    audit_producers::FILES.mark(&mut out, &login)?;
                    audit_producers::BILLING.mark(&mut out, &login)?;
                }
                "--billing-worker" => audit_producers::BILLING.mark(&mut out, &login)?,
                "--launch-worker" => audit_producers::LAUNCH.mark(&mut out, &login)?,
                "--integration-worker" => audit_producers::INTEGRATION.target(&mut out, &login)?,
                _ => {
                    audit_producers::IDENTITY.target(&mut out, &login)?;
                    activity_facts::worker_transitions::install(&mut out, &login, false)?;
                }
            }
            audit_producers::install(&mut out, &login)?;
        }
        return writeln!(out, "commit;");
    }
    if matches!(
        first.as_deref(),
        Some(
            "--deletion"
                | "--deletion-platform"
                | "--deletion-accounts"
                | "--deletion-all"
                | "--deletion-review-only"
                | "--mail-writer"
        )
    ) {
        let login = args
            .next()
            .filter(valid)
            .filter(|_| args.next().is_none())
            .ok_or_else(|| io::Error::other("Expected exactly one login name"))?;
        writeln!(out, "begin; set local search_path=pg_catalog;")?;
        if first.as_deref() != Some("--mail-writer") {
            // Only an explicit operator reset may overwrite a paired review.
            let reset = first.as_deref() == Some("--deletion-review-only");
            if !reset {
                projection_refresh::review(&mut out, &login)?;
            }
            deletion_review::install(&mut out, &login)?;
            handover::install(&mut out, &login)?;
            audit_producers::REVIEW.target(&mut out, &login)?;
            audit_producers::install(&mut out, &login)?;
            if reset
                || matches!(
                    first.as_deref(),
                    Some("--deletion-platform" | "--deletion-accounts" | "--deletion-all")
                )
            {
                deletion_review::install_platform(&mut out, &login)?;
                if reset
                    || matches!(
                        first.as_deref(),
                        Some("--deletion-accounts" | "--deletion-all")
                    )
                {
                    deletion_review::install_other(&mut out, &login)?;
                    if reset || first.as_deref() == Some("--deletion-all") {
                        deletion_review::install_remaining(&mut out, &login)?;
                    }
                }
            }
            if !reset {
                writeln!(out, r"\endif")?;
            }
        } else {
            mail_settings::writer(&mut out, &login)?;
        }
        return writeln!(out, "commit;");
    }
    if matches!(
        first.as_deref(),
        Some("--removal-storage" | "--removal-account-storage")
    ) {
        let login = args
            .next()
            .filter(valid)
            .filter(|login| luminovia_backend::invoice_repository::removal::fence::valid(login))
            .filter(|_| args.next().is_none())
            .ok_or_else(|| {
                io::Error::other(
                    "Usage: luminovia-reader --removal-storage dedicated_removal_login",
                )
            })?;
        return removal_storage::install(
            &mut out,
            &login,
            first.as_deref() == Some("--removal-account-storage"),
        );
    }
    if first.as_deref() == Some("--xapi-key") {
        if let Some(login) = args.next().filter(valid).filter(|_| args.next().is_none()) {
            return lti::key(&mut out, &login);
        }
        return Err(io::Error::other(
            "Usage: luminovia-reader --xapi-key dedicated_login",
        ));
    }
    if first.as_deref() == Some("--chat-keys") {
        if let Some(login) = args.next().filter(valid).filter(|_| args.next().is_none()) {
            return chat::keys(&mut out, &login);
        }
        return Err(io::Error::other(
            "Usage: luminovia-reader --chat-keys dedicated_login",
        ));
    }
    if first.as_deref() == Some("--calendar") {
        if let Some(login) = args.next().filter(valid).filter(|_| args.next().is_none()) {
            return feed::emit(&mut out, &login);
        }
        eprintln!("Usage: luminovia-reader --calendar feed_login");
        std::process::exit(2)
    }
    let reader = first.filter(valid);
    let writer = args.next();
    let Some(login) = reader
        .filter(|r| writer.as_ref().is_none_or(|w| valid(w) && w != r) && args.next().is_none())
    else {
        eprintln!("Usage: luminovia-reader dedicated_login [command_login]");
        std::process::exit(2)
    };
    writeln!(
        out,
        "begin;\nset local lock_timeout='5s';\nset local search_path=pg_catalog;"
    )?;
    // Casting to regrole fails before any change for a missing login.
    for login in std::iter::once(&login).chain(writer.iter()) {
        writeln!(out, "select '{login}'::regrole;")?;
        writeln!(out, "select (case when exists(select from pg_roles r where r.rolname='{login}'
      and r.rolcanlogin and not (r.rolsuper or r.rolinherit or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
      and pg_has_role(r.oid,'authenticated','SET')
      and not exists(select from pg_auth_members m where m.member=r.oid and
      (m.roleid<>'authenticated'::regrole or m.admin_option or m.inherit_option))) then '{login}' else '' end)::regrole;")?;
    }
    // Keep view dependency order explicit without a nested iterator type
    // whose trait resolution grows with every additional feature.
    let groups: &[&[Projection]] = &[
        access::LOGIN,
        identity::PROJECTIONS,
        access::MEMBERSHIPS,
        audience::PROJECTIONS,
        chat::PROJECTIONS,
        chat::SEARCH,
        exchange::PROJECTIONS,
        framework::PROJECTIONS,
        commercial::PROJECTIONS,
        portable::PROJECTIONS,
        access::PROJECTIONS,
        analytics::PROJECTIONS,
        settlement::PROJECTIONS,
        accounting::PROJECTIONS,
        expenses::PROJECTIONS,
        evidence::PROJECTIONS,
        reconciliation::PROJECTIONS,
        learning::PROJECTIONS,
        work::PROJECTIONS,
        editor::PROJECTIONS,
        delivery::PROJECTIONS,
        control::PROJECTIONS,
        training::PROJECTIONS,
        pricing::PROJECTIONS,
        jobs::PROJECTIONS,
        release::PROJECTIONS,
        emergency::PROJECTIONS,
        appeals::PROJECTIONS,
        publication::PROJECTIONS,
        roster::PROJECTIONS,
        feedback::PROJECTIONS,
        evaluation::PROJECTIONS,
        preferences::PROJECTIONS,
        invitations::PROJECTIONS,
        invoice_cases::PROJECTIONS,
        series::PROJECTIONS,
        receipts::PROJECTIONS,
        inbox::PROJECTIONS,
        inbox::GENERAL,
        inbox::LEARNING,
        inbox::ASSIGNMENTS,
        inbox::REPLACEMENTS,
        channels::PROJECTIONS,
        planner::PROJECTIONS,
        allocation::PROJECTIONS,
        dispatch::PROJECTIONS,
        discovery::PROJECTIONS,
        handoffs::PROJECTIONS,
        creation::PROJECTIONS,
        catalogue::PROJECTIONS,
        classes::PROJECTIONS,
        creator::PROJECTIONS,
        placement::PROJECTIONS,
        ratings::PROJECTIONS,
        account::PROJECTIONS,
        qualifications::PROJECTIONS,
        requests::PROJECTIONS,
        catalogue_courses::PROJECTIONS,
        changes::PROJECTIONS,
        correction::PROJECTIONS,
        replacements::PROJECTIONS,
        pwa::PROJECTIONS,
        portal::PROJECTIONS,
        integrations::PROJECTIONS,
        planner_blocks::PROJECTIONS,
        progress::PROJECTIONS,
        materials::PROJECTIONS,
        assessments::PROJECTIONS,
        readiness::PROJECTIONS,
        learning_files::PROJECTIONS,
        workspace::PROJECTIONS,
        lti::PROJECTIONS,
        exams::PROJECTIONS,
        coursework::PROJECTIONS,
        knowledge::PROJECTIONS,
        attendance::PROJECTIONS,
        academy::PROJECTIONS,
        academy_profile::PROJECTIONS,
        pathways::PROJECTIONS,
        enrolments::PROJECTIONS,
        grading::PROJECTIONS,
        assistance::PROJECTIONS,
        forum::PROJECTIONS,
        participants::PROJECTIONS,
        messaging::PROJECTIONS,
        topics::PROJECTIONS,
        branding::PROJECTIONS,
        targets::PROJECTIONS,
        packages::PROJECTIONS,
        claims::PROJECTIONS,
        comments::PROJECTIONS,
        course_series::PROJECTIONS,
        profiles::PROJECTIONS,
        import_orders::PROJECTIONS,
        oversight::PROJECTIONS,
        organisations::PROJECTIONS,
        files_admin::PROJECTIONS,
        people::PROJECTIONS,
        search::PROJECTIONS,
        chat_history::PROJECTIONS,
        discussions::PROJECTIONS,
        chat_write::PROJECTIONS,
        archives::PROJECTIONS,
        wiki::PROJECTIONS,
        workflow::PROJECTIONS,
        submission::PROJECTIONS,
        plan_catalogue::PROJECTIONS,
        plan_course_tools::PROJECTIONS,
        plan_learning::PROJECTIONS,
        plan_operations::PROJECTIONS,
        plan_preferences::PROJECTIONS,
        plan::PROJECTIONS,
        staff_api::PROJECTIONS,
        access_files::PROJECTIONS,
        staff_accounts::PROJECTIONS,
        launches::PROJECTIONS,
        academy_upload::PROJECTIONS,
        reservations::PROJECTIONS,
        package_upload::PROJECTIONS,
        billing_upload::PROJECTIONS,
        invitations_admin::PROJECTIONS,
        mail_settings::PROJECTIONS,
        deletion_review::PROJECTIONS,
        handover::PROJECTIONS,
        deletion_index::PROJECTIONS,
        edge_users::PROJECTIONS,
        learning_scan::PROJECTIONS,
        learning_notices::PROJECTIONS,
        learning_remaining::PROJECTIONS,
        learning_history::PROJECTIONS,
    ];
    let ordered = ordering::ordered(groups)?;
    projection_refresh::close_previous_shapes(&mut out, writer.is_some())?;
    projection_refresh::alert_papers(&mut out)?;
    for &view in &ordered {
        if view.name == "reader_identity" {
            identity::factors(&mut out, &login)?;
        }
        if view.name == "academy_staff_boundaries" {
            view.emit_rows(
                &mut out,
                &login,
                &view
                    .rows()
                    .replace("__BOUNDARY_PREDICATE__", &slot_write::academy_predicate()?),
            )?;
            continue;
        }
        if view.name == "placement_session" {
            lti::session(&mut out, &login)?;
            continue;
        }
        if view.name == "dashboard_reader"
            && let Some(writer) = &writer
        {
            view.emit_rows(
                &mut out,
                &login,
                &format!("select session_user in ('{login}'::name,'{writer}'::name) as authorized"),
            )?;
        } else if view.name == "notice_enquiries" {
            writeln!(
                out,
                r"select to_regclass('private.website_enquiries') is not null as website_relation \gset
\if :website_relation"
            )?;
            view.emit(&mut out, &login)?;
            writeln!(out, r"\else")?;
            view.emit_rows(&mut out, &login, &website_registry::empty_enquiries())?;
            writeln!(out, r"\endif")?;
        } else if matches!(
            view.name,
            "training_outlines"
                | "portable_clean_files"
                | "learning_file_documents"
                | "materials_resources"
                | "timed_exam_source"
                | "enrol_welcome_files"
                | "academy_exam_candidates"
                | "ws_exam_files"
                | "book_documents"
                | "filing_visible"
                | "filing_shared"
                | "filing_delivery"
                | "filing_evidence"
                | "comment_teaching_outline"
                | "access_file_exam"
                | "notice_course_files"
        ) {
            writeln!(
                out,
                r"select to_regclass('private.website_enquiry_attachments') is not null as website_registry \gset
\if :website_registry"
            )?;
            view.emit_rows(
                &mut out,
                &login,
                &website_registry::excluding_attachments(view.rows()),
            )?;
            writeln!(out, r"\else")?;
            view.emit(&mut out, &login)?;
            writeln!(out, r"\endif")?;
        } else {
            view.emit(&mut out, &login)?;
        }
    }
    api_access::install(&mut out, &login)?;
    enquiries::install(&mut out, &login, writer.as_deref())?;
    let mut access = commands::Commands::new(&mut out, writer.as_deref());
    for view in ordered {
        access.reserve(view.name)?;
    }
    pricing::commands(&mut access)?;
    accounting::commands(&mut access)?;
    api_access::commands(&mut access)?;
    expenses::commands(&mut access)?;
    evidence::commands(&mut access)?;
    account::commands(&mut access)?;
    qualifications::commands(&mut access)?;
    payments::commands(&mut access)?;
    delivery::commands(&mut access)?;
    exchange::commands(&mut access)?;
    editor::commands(&mut access)?;
    framework::commands(&mut access)?;
    commercial::commands(&mut access)?;
    roster::commands(&mut access)?;
    evaluation::commands(&mut access)?;
    preferences::commands(&mut access)?;
    invitations::commands(&mut access)?;
    invoice_cases::commands(&mut access)?;
    series::commands(&mut access)?;
    receipts::commands(&mut access)?;
    inbox::commands(&mut access)?;
    channels::commands(&mut access)?;
    planner::commands(&mut access)?;
    jobs::commands(&mut access)?;
    allocation::commands(&mut access)?;
    release::commands(&mut access)?;
    emergency::commands(&mut access)?;
    appeals::commands(&mut access)?;
    dispatch::commands(&mut access)?;
    lifecycle::commands(&mut access)?;
    creation::commands(&mut access)?;
    catalogue::commands(&mut access)?;
    knowledge::commands(&mut access)?;
    classes::commands(&mut access)?;
    creator::commands(&mut access)?;
    deletion_index::commands(&mut access)?;
    mail_settings::commands(&mut access)?;
    pwa::commands(&mut access)?;
    package_upload::commands(&mut access)?;
    academy_upload::commands(&mut access)?;
    billing_upload::commands(&mut access)?;
    reservations::commands(&mut access)?;
    invitations_admin::commands(&mut access)?;
    launches::commands(&mut access)?;
    staff_accounts::commands(&mut access)?;
    access_files::commands(&mut access)?;
    branding::commands(&mut access)?;
    archives::commands(&mut access)?;
    discussions::commands(&mut access)?;
    chat_write::commands(&mut access)?;
    chat_history::commands(&mut access)?;
    chat_effects::commands(&mut access)?;
    claims::commands(&mut access)?;
    comments::commands(&mut access)?;
    portal::commands(&mut access)?;
    profiles::commands(&mut access)?;
    course_series::commands(&mut access)?;
    import_orders::commands(&mut access)?;
    organisations::commands(&mut access)?;
    oversight::commands(&mut access)?;
    files_admin::commands(&mut access)?;
    people::commands(&mut access)?;
    workspace::commands(&mut access)?;
    academy_profile::commands(&mut access)?;
    lti::commands(&mut access)?;
    integrations::commands(&mut access)?;
    assessments::commands(&mut access)?;
    enrolments::commands(&mut access)?;
    exams::commands(&mut access)?;
    coursework::commands(&mut access)?;
    planner_blocks::commands(&mut access)?;
    progress::commands(&mut access)?;
    materials::commands(&mut access)?;
    readiness::commands(&mut access)?;
    learning_files::commands(&mut access)?;
    attendance::commands(&mut access)?;
    topics::commands(&mut access)?;
    wiki::commands(&mut access)?;
    workflow::commands(&mut access)?;
    submission::commands(&mut access)?;
    plan_catalogue::commands(&mut access)?;
    plan_course_tools::commands(&mut access)?;
    plan_learning::commands(&mut access)?;
    plan_operations::commands(&mut access)?;
    plan_preferences::commands(&mut access)?;
    plan::commands(&mut access)?;
    staff_api::commands(&mut access)?;
    packages::commands(&mut access)?;
    academy::commands(&mut access)?;
    pathways::commands(&mut access)?;
    grading::commands(&mut access)?;
    assistance::commands(&mut access)?;
    forum::commands(&mut access)?;
    participants::commands(&mut access)?;
    messaging::commands(&mut access)?;
    archive::commands(&mut access)?;
    placement::commands(&mut access)?;
    ratings::commands(&mut access)?;
    requests::commands(&mut access)?;
    catalogue_courses::commands(&mut access)?;
    changes::commands(&mut access)?;
    company_changes::commands(&mut access)?;
    consent::commands(&mut access)?;
    correction::commands(&mut access)?;
    orders::commands(&mut access)?;
    handoffs::commands(&mut access)?;
    replacements::commands(&mut access)?;
    learning_effects::commands(&mut access)?;
    learning_notices::commands(&mut access)?;
    learning_remaining::commands(&mut access)?;
    notification_create::commands(&mut access)?;
    activity_facts::commands(&mut access)?;
    calendar_effects::commands(&mut access)?;
    if let Some(writer) = writer.as_deref() {
        chat_write::hooks(&mut out, writer)?;
        chat_effects::install(&mut out, writer)?;
        writers::install(&mut out, writer)?;
        slot_write::install(&mut out, writer)?;
        activity_facts::install(&mut out, writer)?;
        admin_activity::commands(&mut out, writer)?;
        calendar_effects::install(&mut out, writer)?;
        commerce::install(&mut out, writer)?;
        learning_effects::install(&mut out, writer)?;
        learning_notices::install(&mut out, writer)?;
        learning_remaining::install(&mut out, writer)?;
        learning_history::install(&mut out, writer)?;
        publication_notices::install(&mut out, writer)?;
        receipts::separate_writers(&mut out, writer)?;
        channels::separate_writers(&mut out, writer)?;
        consent_effects::install(&mut out, writer)?;
        orders::separate_writers(&mut out, writer)?;
    }
    writeln!(out, "commit;")?;
    out.flush()
}
