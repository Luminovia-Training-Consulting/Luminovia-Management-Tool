//! Emit an atomic, dependency-ordered set of read projections. The schema
//! owner pipes this into psql. The API process has no installation privilege.
// Render typed projections once and reuse them for dependency discovery
// and installation. The name belongs to the static reader registry.
macro_rules! built_view {
    ($name:literal, $statement:expr $(,)?) => {{
        static QUERY: std::sync::LazyLock<crate::RenderedProjection> =
            std::sync::LazyLock::new(|| crate::RenderedProjection::new($name, $statement));
        crate::Projection::built($name, &QUERY)
    }};
}

// Each scope declares its room dependencies once, in dependency order.
// Extra projections belong only to the ordinary reader.
macro_rules! room_registry {
    ($registry:ident, { $($name:literal => $builder:path),+ $(,)? } $(, $other:expr)* $(,)?) => {
        pub(super) const $registry: &[crate::Projection] = &[
            $(built_view!($name, $builder(crate::reader_scope::Source::Private))),+
            $(, $other)*
        ];

        pub(super) fn room_views(source: crate::reader_scope::Source)
            -> impl Iterator<Item = (&'static str, sea_query::SelectStatement)> {
            [$(($name, $builder(source))),+].into_iter()
        }
    };
}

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
#[path = "reader/chat_effects.rs"]
mod chat_effects;
#[path = "reader/chat_history.rs"]
mod chat_history;
#[path = "reader/chat_trigger.rs"]
mod chat_trigger;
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
#[path = "common/exam_papers.rs"]
mod exam_papers;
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
#[path = "reader/file_receipts.rs"]
mod file_receipts;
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
#[path = "reader/learning_hook.rs"]
mod learning_hook;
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
#[path = "common/outline_dao.rs"]
mod outline_dao;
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
#[path = "reader/reader_dao.rs"]
mod reader_dao;
#[path = "reader/reader_scope.rs"]
mod reader_scope;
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
#[path = "common/statement_digest.rs"]
mod statement_digest;
#[path = "reader/submission.rs"]
mod submission;
#[path = "reader/targets.rs"]
mod targets;
#[path = "reader/topics.rs"]
mod topics;
#[path = "reader/training.rs"]
mod training;
#[path = "common/training_dao.rs"]
mod training_dao;
#[path = "reader/trigger_catalogue.rs"]
mod trigger_catalogue;
#[path = "reader/trigger_inventory.rs"]
mod trigger_inventory;
#[path = "reader/trigger_verification.rs"]
mod trigger_verification;
#[path = "reader/webhook_worker.rs"]
mod webhook_worker;
#[path = "reader/website_registry.rs"]
mod website_registry;
#[path = "reader/wiki.rs"]
mod wiki;
#[path = "reader/work.rs"]
mod work;
#[path = "reader/worker_login.rs"]
mod worker_login;
#[path = "reader/workflow.rs"]
mod workflow;
#[path = "reader/workspace.rs"]
mod workspace;
#[path = "reader/writers.rs"]
mod writers;
use std::io::{self, Write};

#[path = "reader/ordering.rs"]
mod ordering;

// Render both installation profiles from one statement. Adding the guard to the
// AST keeps it outside disjunctions and before any ordering or limit clauses.
struct RenderedProjection {
    base: String,
    guarded: Option<String>,
}

impl RenderedProjection {
    fn new(name: &str, mut query: sea_query::SelectStatement) -> Self {
        let base = query.to_string(sea_query::PostgresQueryBuilder);
        let guarded = website_registry::protects(name).then(|| {
            query
                .and_where(website_registry::attachment_guard())
                .to_string(sea_query::PostgresQueryBuilder)
        });
        Self { base, guarded }
    }
}

struct Projection {
    name: &'static str,
    source: &'static std::sync::LazyLock<RenderedProjection>,
}
impl Projection {
    const fn built(
        name: &'static str,
        source: &'static std::sync::LazyLock<RenderedProjection>,
    ) -> Self {
        Self { name, source }
    }
    fn rows(&self) -> &'static str {
        &self.source.base
    }
    fn excluding_attachments(&self) -> Option<&'static str> {
        self.source.guarded.as_deref()
    }
    fn emit(&self, out: &mut impl Write) -> io::Result<()> {
        self.emit_rows(out, self.rows())
    }
    fn emit_rows(&self, out: &mut impl Write, rows: &str) -> io::Result<()> {
        let name = self.name;
        // Never allow an ordinary authenticated gateway connection to use the
        // internal projections, including those installed on earlier releases.
        let predicate = revision_compat::predicate(
            name,
            luminovia_backend::invoice_repository::revision_statements(name),
        )?;
        reader_dao::write_projection_header_and_revoke(out, name, rows, predicate.as_deref())?;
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
        reader_dao::write_projection_grant(out, name)
    }
}
#[path = "reader/cutover.rs"]
mod cutover;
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

fn valid(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 63
        && v.starts_with(|c: char| c.is_ascii_lowercase())
        && v.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !matches!(
            v,
            "anon"
                | "postgres"
                | "supabase_admin"
                | "authenticated"
                | "authenticator"
                | "service_role"
        )
}

const PROJECTION_GROUPS: &[&[Projection]] = &[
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

fn parse_single_login(
    args: &mut impl Iterator<Item = String>,
    message: &str,
) -> io::Result<String> {
    args.next()
        .filter(|s| valid(s))
        .filter(|_| args.next().is_none())
        .ok_or_else(|| io::Error::other(message))
}

fn emit_removal_command(
    flag: &str,
    args: &mut impl Iterator<Item = String>,
    out: &mut impl Write,
) -> io::Result<()> {
    let usage = || {
        io::Error::other(
            "expected --removal-worker REVIEW EXECUTOR or --removal-account-worker REVIEW EXECUTOR or --removal-pin EXECUTOR SOCKET DATABASE",
        )
    };
    let login = args.next().filter(|s| valid(s)).ok_or_else(usage)?;
    if flag == "--removal-pin" {
        let socket = args.next().ok_or_else(usage)?;
        let database = args
            .next()
            .filter(|_| args.next().is_none())
            .ok_or_else(usage)?;
        return removal::pin(&login, &socket, &database);
    }
    let worker = args
        .next()
        .filter(|s| valid(s))
        .filter(|_| args.next().is_none())
        .ok_or_else(usage)?;
    removal::install(out, &login, &worker, flag == "--removal-account-worker")
}

fn emit_retirement_command(
    flag: &str,
    args: &mut impl Iterator<Item = String>,
    out: &mut impl Write,
) -> io::Result<()> {
    match flag {
        "--retirement-inventory" | "--retirement-queue" | "--retirement-status" => {
            if args.next().is_some() {
                return Err(retirement::reject());
            }
            if flag == "--retirement-inventory" {
                retirement_inventory::query(out)
            } else {
                retirement_inventory::queue(out, flag == "--retirement-status")
            }
        }
        "--private-retirement-catalogue" | "--retirement-catalogue" => {
            let private = flag == "--private-retirement-catalogue";
            let message = if private {
                "Expected sorted private business RPC names"
            } else {
                "Expected sorted RPC names"
            };
            let names = args
                .next()
                .filter(|_| args.next().is_none())
                .ok_or_else(|| io::Error::other(message))?;
            if private {
                retirement_private::catalogue(out, &names)
            } else {
                retirement::catalogue(out, &names)
            }
        }
        _ => {
            let (Some(catalogue), Some(review), Some(pin), None) =
                (args.next(), args.next(), args.next(), args.next())
            else {
                return Err(io::Error::other(
                    "Expected catalogue, reviewed manifest and manifest SHA-256",
                ));
            };
            if flag == "--private-retirement-plan" {
                retirement_private::plan(out, &catalogue, &review, &pin)
            } else {
                retirement::plan(out, &catalogue, &review, &pin)
            }
        }
    }
}

fn emit_worker_command(
    flag: &str,
    args: &mut impl Iterator<Item = String>,
    out: &mut impl Write,
) -> io::Result<()> {
    let login = parse_single_login(args, "Expected dedicated worker login")?;
    writeln!(out, "{}", reader_dao::TX_BEGIN_PG_CATALOG)?;
    if flag == "--identity-worker" {
        projection_refresh::identity(out, &login)?;
    } else if matches!(
        flag,
        "--identity-worker-profiles" | "--identity-worker-no-profiles"
    ) {
        let provision_profiles = flag == "--identity-worker-profiles";
        identity_worker::service_views(out, &login, provision_profiles)?;
        if provision_profiles {
            identity_profiles::install(out, &login)?;
        }
    } else {
        writeln!(out, "{};", worker_login::service(&login))?;
        match flag {
            "--integration-worker" => integration_worker::service_views(out, &login)?,
            "--entry-worker" => entry_worker::service_views(out, &login)?,
            "--launch-worker" => launch_worker::service_views(out, &login)?,
            "--files-worker" => {
                file_worker::service_views(out, &login)?;
                learning_scan::service_views(out, &login)?;
                billing_upload::service_views(out, &login)?;
            }
            _ => billing_upload::service_views(out, &login)?,
        }
        if matches!(flag, "--files-worker" | "--billing-worker") {
            admin_activity::upload(out, &login)?;
        }
    }
    if flag != "--entry-worker" {
        match flag {
            "--files-worker" => {
                audit_producers::FILES.mark(out, &login)?;
                audit_producers::BILLING.mark(out, &login)?;
            }
            "--billing-worker" => audit_producers::BILLING.mark(out, &login)?,
            "--launch-worker" => audit_producers::LAUNCH.mark(out, &login)?,
            "--integration-worker" => audit_producers::INTEGRATION.target(out, &login)?,
            _ => {
                audit_producers::IDENTITY.target(out, &login)?;
                activity_facts::worker_transitions::install(out, &login, false)?;
            }
        }
        audit_producers::install(out, &login)?;
    }
    writeln!(out, "{}", reader_dao::TX_COMMIT)
}

fn emit_deletion_or_mail_command(
    flag: &str,
    args: &mut impl Iterator<Item = String>,
    out: &mut impl Write,
) -> io::Result<()> {
    let login = parse_single_login(args, "Expected exactly one login name")?;
    writeln!(out, "{}", reader_dao::TX_BEGIN_PG_CATALOG)?;
    if flag == "--mail-writer" {
        mail_settings::writer(out, &login)?;
        return writeln!(out, "{}", reader_dao::TX_COMMIT);
    }
    // Only an explicit operator reset may overwrite a paired review.
    let reset = flag == "--deletion-review-only";
    if !reset {
        projection_refresh::review(out, &login)?;
    }
    deletion_review::install(out, &login)?;
    handover::install(out, &login)?;
    audit_producers::REVIEW.target(out, &login)?;
    audit_producers::install(out, &login)?;
    if reset
        || matches!(
            flag,
            "--deletion-platform" | "--deletion-accounts" | "--deletion-all"
        )
    {
        deletion_review::install_platform(out, &login)?;
        if reset || matches!(flag, "--deletion-accounts" | "--deletion-all") {
            deletion_review::install_other(out, &login)?;
            if reset || flag == "--deletion-all" {
                deletion_review::install_remaining(out, &login)?;
            }
        }
    }
    if !reset {
        writeln!(out, r"\endif")?;
    }
    writeln!(out, "{}", reader_dao::TX_COMMIT)
}

fn try_emit_special_mode(
    first: Option<&str>,
    args: &mut impl Iterator<Item = String>,
    out: &mut impl Write,
) -> Option<io::Result<()>> {
    match first? {
        "--check-cutover" => Some(cutover::emit(args, out)),
        mode @ ("--trigger-inventory" | "--trigger-status") => Some(if args.next().is_some() {
            Err(io::Error::other("unexpected trigger inventory argument"))
        } else if mode == "--trigger-inventory" {
            trigger_inventory::query(out)
        } else {
            trigger_inventory::status(out)
        }),
        // Same source as the package metadata. This command emits no DDL.
        "--projection-inventory" => Some(if args.next().is_some() {
            Err(io::Error::other("unexpected inventory argument"))
        } else {
            out.write_all(include_bytes!("reader/projection-inventory.json"))
        }),
        flag @ ("--removal-worker" | "--removal-account-worker" | "--removal-pin") => {
            Some(emit_removal_command(flag, args, out))
        }
        flag @ ("--retirement-inventory"
        | "--retirement-queue"
        | "--retirement-status"
        | "--private-retirement-catalogue"
        | "--private-retirement-plan"
        | "--retirement-catalogue"
        | "--retirement-plan") => Some(emit_retirement_command(flag, args, out)),
        "--profile-handoff" => Some((|| {
            let login = args
                .next()
                .filter(|s| valid(s))
                .ok_or_else(|| io::Error::other("expected dedicated identity worker login"))?;
            let installation = args
                .next()
                .filter(|_| args.next().is_none())
                .ok_or_else(|| io::Error::other("expected installation UUID"))?;
            profile_handoff::emit(out, &login, &installation)
        })()),
        "--webhook-worker" => Some((|| {
            let login = parse_single_login(args, "Expected dedicated webhook worker login")?;
            writeln!(out, "{}", reader_dao::TX_BEGIN_PG_CATALOG)?;
            webhook_worker::install(out, &login)?;
            writeln!(out, "{}", reader_dao::TX_COMMIT)
        })()),
        "--retire-aggregates" if args.next().is_none() => Some((|| {
            writeln!(out, "{}", reader_dao::TX_BEGIN_PG_CATALOG)?;
            chat_history::retire_aggregates(out)?;
            writeln!(out, "{}", reader_dao::RETIRE_AGGREGATES_BATCH_1)?;
            writeln!(out, "{}", reader_dao::RETIRE_AGGREGATES_BATCH_2)
        })()),
        "--mail-worker" => Some(
            parse_single_login(args, "Expected dedicated mail login")
                .and_then(|login| mail_worker::service_views(out, &login)),
        ),
        flag @ ("--billing-worker"
        | "--files-worker"
        | "--entry-worker"
        | "--integration-worker"
        | "--launch-worker"
        | "--identity-worker"
        | "--identity-worker-profiles"
        | "--identity-worker-no-profiles") => Some(emit_worker_command(flag, args, out)),
        flag @ ("--deletion"
        | "--deletion-platform"
        | "--deletion-accounts"
        | "--deletion-all"
        | "--deletion-review-only"
        | "--mail-writer") => Some(emit_deletion_or_mail_command(flag, args, out)),
        flag @ ("--removal-storage" | "--removal-account-storage") => Some((|| {
            let login = args
                .next()
                .filter(|s| valid(s))
                .filter(|login| luminovia_backend::invoice_repository::removal::fence::valid(login))
                .filter(|_| args.next().is_none())
                .ok_or_else(|| {
                    io::Error::other(
                        "Usage: luminovia-reader --removal-storage dedicated_removal_login",
                    )
                })?;
            removal_storage::install(out, &login, flag == "--removal-account-storage")
        })()),
        "--xapi-key" => Some(
            parse_single_login(args, "Usage: luminovia-reader --xapi-key dedicated_login")
                .and_then(|login| lti::key(out, &login)),
        ),
        "--chat-keys" => Some(
            parse_single_login(args, "Usage: luminovia-reader --chat-keys dedicated_login")
                .and_then(|login| chat::keys(out, &login)),
        ),
        "--calendar" => {
            if let Some(login) = args
                .next()
                .filter(|s| valid(s))
                .filter(|_| args.next().is_none())
            {
                return Some(feed::emit(out, &login));
            }
            eprintln!("Usage: luminovia-reader --calendar feed_login");
            std::process::exit(2)
        }
        _ => None,
    }
}

fn emit_projections(out: &mut impl Write, ordered: &[&Projection]) -> io::Result<()> {
    for &view in ordered {
        if view.name == "reader_identity" {
            identity::factors(out)?;
        }
        if view.name == "academy_staff_boundaries" {
            view.emit_rows(
                out,
                &view
                    .rows()
                    .replace("__BOUNDARY_PREDICATE__", &slot_write::academy_predicate()?),
            )?;
            continue;
        }
        if view.name == "placement_session" {
            lti::session(out)?;
            continue;
        }
        if view.name == "notice_enquiries" {
            writeln!(out, r"\if :website_relation")?;
            view.emit(out)?;
            writeln!(out, r"\else")?;
            view.emit_rows(out, &website_registry::empty_enquiries())?;
            writeln!(out, r"\endif")?;
        } else if let Some(guarded) = view.excluding_attachments() {
            writeln!(out, r"\if :website_registry")?;
            view.emit_rows(out, guarded)?;
            writeln!(out, r"\else")?;
            view.emit(out)?;
            writeln!(out, r"\endif")?;
        } else {
            view.emit(out)?;
        }
    }
    Ok(())
}

type CommandInstaller<W> = fn(&mut commands::Commands<'_, W>) -> io::Result<()>;
type WriterInstaller<W> = fn(&mut W, &str) -> io::Result<()>;

fn emit_commands<W: Write>(
    out: &mut W,
    writer: Option<&str>,
    ordered: &[&Projection],
) -> io::Result<()> {
    api_access::install(out)?;
    enquiries::install(out, writer)?;
    let mut access = commands::Commands::new(out, writer);
    access.reserve(access::GATE)?;
    for view in ordered {
        access.reserve(view.name)?;
    }
    let installers: [CommandInstaller<W>; 111] = [
        pricing::commands,
        accounting::commands,
        api_access::commands,
        expenses::commands,
        evidence::commands,
        account::commands,
        qualifications::commands,
        payments::commands,
        delivery::commands,
        exchange::commands,
        editor::commands,
        framework::commands,
        commercial::commands,
        roster::commands,
        evaluation::commands,
        preferences::commands,
        invitations::commands,
        invoice_cases::commands,
        series::commands,
        receipts::commands,
        inbox::commands,
        channels::commands,
        planner::commands,
        jobs::commands,
        allocation::commands,
        release::commands,
        emergency::commands,
        appeals::commands,
        dispatch::commands,
        lifecycle::commands,
        creation::commands,
        catalogue::commands,
        knowledge::commands,
        classes::commands,
        creator::commands,
        mail_settings::commands,
        pwa::commands,
        package_upload::commands,
        academy_upload::commands,
        billing_upload::commands,
        reservations::commands,
        invitations_admin::commands,
        launches::commands,
        staff_accounts::commands,
        access_files::commands,
        branding::commands,
        archives::commands,
        discussions::commands,
        chat_write::commands,
        chat_history::commands,
        chat_effects::commands,
        claims::commands,
        comments::commands,
        profiles::commands,
        course_series::commands,
        import_orders::commands,
        organisations::commands,
        oversight::commands,
        files_admin::commands,
        people::commands,
        workspace::commands,
        academy_profile::commands,
        lti::commands,
        integrations::commands,
        assessments::commands,
        enrolments::commands,
        exams::commands,
        coursework::commands,
        planner_blocks::commands,
        progress::commands,
        materials::commands,
        readiness::commands,
        learning_files::commands,
        attendance::commands,
        topics::commands,
        wiki::commands,
        workflow::commands,
        submission::commands,
        plan_catalogue::commands,
        plan_course_tools::commands,
        plan_learning::commands,
        plan_operations::commands,
        plan_preferences::commands,
        plan::commands,
        staff_api::commands,
        packages::commands,
        academy::commands,
        pathways::commands,
        grading::commands,
        assistance::commands,
        forum::commands,
        participants::commands,
        messaging::commands,
        archive::commands,
        placement::commands,
        ratings::commands,
        requests::commands,
        catalogue_courses::commands,
        changes::commands,
        company_changes::commands,
        consent::commands,
        correction::commands,
        orders::commands,
        handoffs::commands,
        replacements::commands,
        learning_effects::commands,
        learning_notices::commands,
        learning_remaining::commands,
        notification_create::commands,
        activity_facts::commands,
        calendar_effects::commands,
    ];
    for install in installers {
        install(&mut access)?;
    }
    Ok(())
}

fn emit_writers<W: Write>(out: &mut W, writer: &str) -> io::Result<()> {
    let installers: [WriterInstaller<W>; 17] = [
        chat_write::hooks,
        chat_effects::install,
        writers::install,
        slot_write::install,
        activity_facts::install,
        admin_activity::commands,
        calendar_effects::install,
        commerce::install,
        learning_effects::install,
        learning_notices::install,
        learning_remaining::install,
        learning_history::install,
        publication_notices::install,
        receipts::separate_writers,
        channels::separate_writers,
        consent_effects::install,
        orders::separate_writers,
    ];
    for install in installers {
        install(out, writer)?;
    }
    Ok(())
}

fn emit(mut args: impl Iterator<Item = String>, mut out: impl Write) -> io::Result<()> {
    let first = args.next();
    if let Some(result) = try_emit_special_mode(first.as_deref(), &mut args, &mut out) {
        return result;
    }
    let reader = first.filter(|s| valid(s));
    let writer = args.next();
    let Some(login) = reader
        .filter(|r| writer.as_ref().is_none_or(|w| valid(w) && w != r) && args.next().is_none())
    else {
        eprintln!("Usage: luminovia-reader dedicated_login [command_login]");
        std::process::exit(2)
    };
    writeln!(out, "{}", reader_dao::TX_BEGIN_LOCKED)?;
    // Casting to regrole fails before any change for a missing login.
    for login in std::iter::once(&login).chain(writer.iter()) {
        reader_dao::write_login_checks(&mut out, login)?;
    }
    // Keep view dependency order explicit without a nested iterator type
    // whose trait resolution grows with every additional feature.
    let ordered = ordering::ordered(PROJECTION_GROUPS)?;
    website_registry::validate(&ordered)?;
    projection_refresh::close_previous_shapes(&mut out, writer.is_some())?;
    projection_refresh::alert_papers(&mut out)?;
    writeln!(out, r"{} \gset", website_registry::capabilities())?;
    access::install_gate(&mut out, &login, writer.as_deref())?;
    emit_projections(&mut out, &ordered)?;
    emit_commands(&mut out, writer.as_deref(), &ordered)?;
    if let Some(writer) = writer.as_deref() {
        emit_writers(&mut out, writer)?;
    }
    writeln!(out, "{}", reader_dao::TX_COMMIT)?;
    out.flush()
}
