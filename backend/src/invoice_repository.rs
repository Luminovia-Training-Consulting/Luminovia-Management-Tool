//! Optional SQLx adapter with an isolated command pool. The caller authenticates the user first.
//! No API request parameter may supply the actor or the connection settings.
#[macro_use]
mod context_dao;
mod insert_dao;
mod mutation_dao;
pub(crate) mod pricing;
mod projection_dao;
pub use projection_dao::{placement_facts_signature, workspace_scoring_signature};
mod row_dao;
pub use pricing::{PRICING_ROUTES, PricingRequest, commission_quote_signatures};
mod academy_activity_dao;
pub use academy_activity_dao::{AcademyWrite, academy_write_hooks};
mod academy;
pub use academy::academy_manage_delegation_hooks;
pub use academy::{
    academy_assignment_signatures, academy_enrolment_signature, academy_removal_signature,
    academy_role_hooks,
};
pub mod builder;
#[cfg(test)]
#[path = "invoice_repository/fixture_dao.rs"]
mod dao_fixture;
pub(crate) mod journal_dao;
pub mod scoped_worker_dao;
pub mod worker_receipts_dao;

/// Stable ordered DAO signatures for the reader and maintenance installers.
pub fn audit_signatures() -> impl Iterator<Item = (&'static str, &'static str)> {
    journal_dao::producer_signatures().chain(journal_dao::signatures())
}
pub use academy::seat_revision::advance_installation_seat_revision;
pub use academy::seats::installation_occupancy;
mod academy_capacity;
pub(crate) mod academy_profile;
pub use academy_profile::{academy_customer_settings_hooks, support_grant_signatures};
mod academy_upload;
mod access;
mod access_files;
pub(crate) mod accounting;
mod activity_dao;
pub use accounting::activity_dao::{accounting_hooks, invoice_review_statement};
mod api_routes;
mod archives;
mod assessments;
mod assignment_snapshot;
pub use assignment_snapshot::assignment_snapshot_signatures;
pub(crate) mod assistance;
pub use assistance::{
    announcement_activity_hooks, announcement_archive_activity_hooks, support_activity_hooks,
};
mod attempt_history;
pub(crate) mod attendance;
mod audience;
mod authoring;
mod billing_upload;
pub(crate) mod branding;
pub mod business_activity;
pub use business_activity::activity_fingerprint;
mod course_edit_dao;
pub use course_edit_dao::CourseWrite;
mod capabilities;
mod chat;
mod chat_effects;
pub(crate) mod chat_history;
mod chat_write;
mod claim_rules;
pub use claim_rules::{job_lock_statement, windows_statement};
pub(crate) mod claims;
pub use claims::commerce_signature;
mod comments;
mod course_hooks;
mod course_state_dao;
pub use course_state_dao::course_state_statements;
mod course_ownership;
pub(crate) mod course_series;
pub use course_series::{copy_template_hooks, course_slot_hooks};
mod coursework;
pub use coursework::{submission_intake_hooks, withdraw_submission_signature};
mod deletion_index;
pub(crate) mod deletion_review;
mod discussions;
mod enrolment_pins;
mod enrolments;
pub use enrolments::registration_statements;
mod exam_papers;
mod exam_write_dao;
pub use exam_write_dao::{exam_requirement_signature, exam_write_hooks, timed_setting_signature};
mod support_changes_dao;
pub use support_changes_dao::support_change_hooks;
mod exams;
pub use exams::settings_activity_hooks;
pub(crate) mod files_admin;
pub(crate) mod forum;
pub use forum::{
    answer_signature, forum_cleanup_signature, forum_creation_hooks, forum_edit_hooks,
    metadata_activity_hooks, moderation_signature,
};
mod grading;
mod handover;
pub(crate) mod import_orders;
pub use import_orders::import_offer_statement;
pub use learning_files::{material_restore_statement, material_statements};
pub use package_upload::upload_submission_statement;
pub use submission::{invoice_create_statement, invoice_item_statement};
pub mod integration_worker;
mod integrations;
mod invoice_item;
mod job_effects;
mod json_budget;
mod launches;
pub(crate) mod learning_files;
mod learning_notices;
mod learning_remaining;
mod learning_scan;
pub(crate) mod lti;
pub mod mail_worker;
mod materials;
pub(crate) mod messaging;
mod nested;
pub mod notice_policy;
mod notification_create;
mod offer_mail;
pub(crate) mod organisations;
pub use oversight::auth_clear_signature;
pub(crate) mod oversight;
mod package_upload;
pub(crate) mod packages;
pub(crate) mod participants;
pub use attendance::mark_signature;
pub use participants::participant_membership_hooks;
pub use webhook_worker::webhook_finish_signature;
mod scoped_activity_dao;
pub use scoped_activity_dao::{ScopedWrite, scoped_activity_hooks};
mod pathways;
pub use pathways::{path_program_create_hooks, path_step_signature};
pub(crate) mod people;
pub(crate) mod plan;
pub use plan::{RecordedWrite, plan_activity_hooks, plan_activity_signatures, recorded_hooks};
pub(crate) mod planner_blocks;
pub use planner_blocks::{
    block_edit_template_hooks, block_load_template_hooks, block_load_times_hooks,
};
mod png;
pub(crate) mod portal;
pub(crate) mod profiles;
pub use profiles::account_hooks;
mod capacity_dao;
pub(crate) mod progress;
mod publication;
mod pwa;
pub(crate) mod readiness;
mod single_capacity;
pub use capacity_dao::CapacityWrite;
pub mod slot_write;
mod staffing;
mod submission_policy;
pub use readiness::{course_start_ready, readiness_business_hooks, readiness_state_statements};
mod registry;
pub mod routes;
mod schedule_webhooks;
mod storage_usage;
pub mod webhook_worker;
pub use learning_scan::worker as learning_worker;
mod edge_users;
pub mod entry_worker;
pub mod file_worker;
pub mod identity_worker;
pub mod launch_worker;
pub use deletion_review::{DeletionReviewRequest, deletion_audit_statements, removal};
pub(crate) mod mail_settings;
pub use billing_upload::worker as billing_worker;
pub use mail_settings::mail_state_statements;
pub use pwa::{BrandUpload, PwaRequest};
mod invitations_admin;
pub use invitations_admin::invitation_state_statements;
mod reservations;
pub use reservations::{reservation_hooks, reservation_signatures};
mod role_admission;
mod role_authority;
pub(crate) mod search;
mod staff_accounts;
pub use staff_accounts::account_membership_hooks;
mod staff_api;
pub use staff_api::clock_hooks;
pub(crate) mod submission;
mod swap_dao;
pub(crate) mod targets;
pub use taxonomy::{ImportTopics, prior as taxonomy_prior, taxonomy_lock_signatures};
mod taxonomy;
mod text_case;
mod token_meter;
pub(crate) mod topics;
mod wiki;
pub use wiki::wiki_activity_hooks;
mod workflow;
pub use swap_dao::swap_hooks;
mod workflow_activity_dao;
pub use workflow_activity_dao::{closeout_statements, policy_pin_statements, workflow_hooks};
pub(crate) mod workspace;
pub use accounting::{ACCOUNTING_ROUTES, AccountingRequest};
pub use catalogue::enquiry_hooks;
pub use catalogue::{TaxonomyWrite, catalogue_topic_hooks, taxonomy_writes};
pub use catalogue::{import_receipt_signatures, role_signature};
pub use registry::PortalRequest;
pub use workspace::{
    attendance_signatures, certificate_activity_hooks, created_ws_edit_settings_hooks,
    updated_ws_edit_settings_hooks, workspace_share_signature, workspace_state_statements,
};
pub(crate) mod catalogue;
pub use catalogue::catalogue_hooks;
pub use catalogue::request_publication_signature;
pub use catalogue::{
    CATALOGUE_ROUTES, CatalogueRequest, class_activity_hooks, company_activity_hooks,
    creator_copy_hooks,
};
pub use catalogue::{
    cancellation_hooks, cancellation_signature, premium_create_hooks, premium_settings_hooks,
    profile_activity_hooks, submission_hooks,
};
mod amendments;
pub(crate) mod jobs;
mod orders;
mod publication_material;
pub mod scheduled;
mod subject;
pub use amendments::revision_statements;
pub use jobs::{JOB_ROUTES, JobRequest, JobWrite, job_write_hooks};
pub use jobs::{JobCommand, JobRevision, job_command_hooks, job_revision_hooks};
pub use jobs::{job_change_hooks, replanned_course_signatures};
pub use jobs::{job_decision_hooks, job_decision_signatures};
mod canonical;
mod consent_effects;
mod contracts;
pub(crate) mod editor;
pub use editor::{edit_template_activity_hooks, exam_activity_hooks};
mod intake_dao;
pub use intake_dao::{IntakeWrite, intake_hooks};
pub(crate) mod exchange;
pub use exchange::{
    filled_job_activity_hooks, filled_job_statement, import_template_activity_hooks,
};
pub(crate) mod framework;
pub(crate) mod preferences;
pub use preferences::{CalendarCommand, calendar_hooks, invitation_edit_activity_hooks};
mod receipts;
mod reminder_sources;
pub use editor::{EDITOR_ROUTES, EditError};
pub use exchange::intake::{Failure as ImportFailure, IMPORT_ROUTES};
pub use exchange::{BATCH, EXCHANGE_ROUTES, ExchangeRequest};
pub use framework::{FRAMEWORK_ROUTES, FrameworkRequest};
pub use preferences::{PERSONAL_ROUTES, PersonalRequest};
pub(crate) mod analytics;
pub(crate) mod work;
pub use work::{WORK_ROUTES, WorkRequest};
mod links;
pub(crate) mod training;
pub use training::{DeliveryRequest, PreparationRequest, TrainingRequest};
pub(crate) mod settlement;
pub use settlement::{AssignmentExport, ReconcileRequest, SettlementRequest};
pub(crate) mod control;
pub use control::ControlRequest;
mod learning;
pub use learning::LearningRequest;
mod period;
mod write_limits;
pub use analytics::AnalyticsRequest;
pub(crate) mod commission;
mod forecast;
mod revenue;
pub(crate) mod staff;
mod summary;
mod vacancies;
pub use commission::CommissionRequest;
pub use staff::StaffRequest;
pub(crate) mod earnings;
pub use earnings::EarningsRequest;
mod ordered_rows;
pub(crate) mod records;
pub use records::{PaymentRequest, RecordRequest};

use crate::{
    identifiers::{UserId, parse_uuid_bytes},
    invoice_ledger::Payment,
    invoice_overview::invoice_cents,
    invoice_snapshot::{decode_invoice, encode},
};
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::time::Duration;

#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Assurance {
    Aal1,
    Aal2,
}

/// Only the trusted session adapter and isolated comparison fixture construct this.
pub struct InvoiceSession {
    pub actor: UserId,
    pub session_id: String,
    pub assurance: Assurance,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum ReadError {
    AcademySeatLimit,
    AcademyCourseUnpublished,
    AcademyCourseCapacityReached,
    InvoiceReviewRequired,
    InvoiceNotReady,
    InvoiceNumberConflict,
    ActiveInvoice,
    PasswordSetup,
    AuthenticatorRequired,
    ExistingCourse,
    RateLimited,
    FinancialReview,
    BadRequest,
    Conflict,
    Denied,
    Unavailable,
    TooLarge,
    Invalid,
}
impl From<sqlx::Error> for ReadError {
    fn from(error: sqlx::Error) -> Self {
        match error.as_database_error().and_then(|e| e.code()).as_deref() {
            Some("42501") => Self::Denied,
            Some("40001" | "40P01" | "23505" | "23P01") => Self::Conflict,
            Some("22023" | "23514") => Self::BadRequest,
            _ => Self::Unavailable,
        }
    }
}
const SERIALIZABLE_RETRY_ATTEMPTS: usize = 3;

pub(super) fn should_retry_conflict(error: ReadError, attempt: usize) -> bool {
    error == ReadError::Conflict && attempt + 1 < SERIALIZABLE_RETRY_ATTEMPTS
}

#[cfg(test)]
#[test]
fn serializable_retry_policy_retries_only_conflicts_for_up_to_three_attempts() {
    assert!(should_retry_conflict(ReadError::Conflict, 0));
    assert!(should_retry_conflict(ReadError::Conflict, 1));
    assert!(!should_retry_conflict(ReadError::Conflict, 2));
    assert!(!should_retry_conflict(ReadError::BadRequest, 0));
    assert!(!should_retry_conflict(ReadError::ExistingCourse, 0));
}

#[derive(Clone)]
pub struct InvoiceRepository {
    reader: PgPool,
    writer: Option<PgPool>,
    chat_keys: Option<PgPool>,
    chat_key_cache: Option<std::sync::Arc<chat::KeyCache>>,
    xapi_key: Option<PgPool>,
    deletion: Option<PgPool>,
}

const MAX_INVOICES: usize = 10000;
const MAX_PAYMENTS: usize = 50000;
type Fact = (String, String, String, String, Vec<String>, String);

// Keep the SQL limited to session setup, authorization and row selection.
// Serde accepts positional sequences for derived structs. RPC requests
// always require an object so a reordered body cannot change its meaning.
fn arguments<'a, T: serde::Deserialize<'a>>(body: &'a [u8]) -> Option<T> {
    if body.iter().copied().find(|c| !c.is_ascii_whitespace()) != Some(b'{') {
        return None;
    }
    serde_json::from_slice(body).ok()
}
fn no_arguments(body: &[u8]) -> Option<()> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    arguments::<Empty>(body).map(|_| ())
}

mod session_dao;
impl InvoiceRepository {
    /// Use a dedicated NOINHERIT login whose only membership is authenticated.
    /// Reject privileged or unrelated roles on every new physical connection.
    pub async fn connect(options: PgConnectOptions, connections: u32) -> Result<Self, ReadError> {
        if !(1..=12).contains(&connections) {
            return Err(ReadError::Invalid);
        }
        let pool = PgPoolOptions::new()
            .max_connections(connections)
            .acquire_timeout(Duration::from_secs(5))
            .idle_timeout(Some(Duration::from_secs(60)))
            .max_lifetime(Some(Duration::from_secs(900)))
            .test_before_acquire(false)
            .after_connect(|conn, _| {
                Box::pin(async move {
                    let safe: bool = session_dao::validate(conn).await?;
                    if !safe {
                        return Err(sqlx::Error::Protocol("invalid finance reader".into()));
                    }
                    Ok(())
                })
            })
            .connect_with(options)
            .await?;
        Ok(Self {
            reader: pool,
            writer: None,
            chat_keys: None,
            chat_key_cache: None,
            xapi_key: None,
            deletion: None,
        })
    }

    pub fn with_commands(mut self, commands: Self) -> Self {
        self.writer = Some(commands.reader);
        self
    }

    async fn scoped(
        &self,
        session: &InvoiceSession,
        all: bool,
        path: &'static str,
    ) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, ReadError> {
        self.transaction(session, all, path, false).await
    }

    async fn transaction(
        &self,
        session: &InvoiceSession,
        all: bool,
        path: &'static str,
        write: bool,
    ) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, ReadError> {
        self.request_transaction(session, all, path, write, false)
            .await
    }

    async fn request_transaction(
        &self,
        session: &InvoiceSession,
        all: bool,
        path: &'static str,
        write: bool,
        locked_import: bool,
    ) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, ReadError> {
        parse_uuid_bytes(&session.session_id).map_err(|_| ReadError::Denied)?;
        let (pool, isolation) = if write {
            (
                self.writer.as_ref().ok_or(ReadError::Unavailable)?,
                // Read fresh facts after waiting for a tenant, course or
                // taxonomy lock, including spreadsheet row commands.
                if locked_import
                    || matches!(
                        path,
                        "/rpc/register_push_device"
                            | "/rpc/clear_administration_activity"
                            | "/rpc/save_taxonomy_topic"
                            | "/rpc/set_taxonomy_topic_archived"
                            | "/rpc/manage_course_enrolment"
                            | "/rpc/assign_company_participant_courses"
                            | "/rpc/enrol_learning_program"
                            | "/rpc/start_learning_program_course"
                            | "/rpc/academy_set_course_capacity"
                            | "/rpc/reserve_academy_course_material"
                            | "/rpc/reserve_academy_student_exam_pdf"
                            | "/rpc/reserve_academy_answer_key_pdf"
                            | "/rpc/reserve_academy_attendance_pdf"
                            | "/rpc/reserve_academy_course_chat_file"
                            | "/rpc/reserve_document"
                            | "/rpc/reserve_message_document"
                            | "/rpc/reserve_course_chat_document"
                            | "/rpc/reserve_organisation_contract"
                            | "/rpc/reserve_learning_portfolio_evidence"
                            | "/rpc/reserve_course_h5p_package"
                            | "/rpc/reserve_course_scorm_package"
                            | "/rpc/reserve_course_assignment_submission"
                            | "/rpc/reserve_course_exam_submission"
                            | "/rpc/reserve_course_submission"
                            | "/rpc/reserve_expense_receipt"
                    )
                {
                    session_dao::Isolation::Fresh
                } else {
                    session_dao::Isolation::Write
                },
            )
        } else {
            (&self.reader, session_dao::Isolation::Read)
        };
        let mut tx = session_dao::begin(pool, isolation).await?;
        if matches!(
            path,
            "/rpc/import_course_json"
                | "/rpc/import_course_json_batch_item"
                | "/rpc/company_import_course_json"
                | "/rpc/company_import_course_json_batch_item"
                | "/rpc/platform_json_plan"
                | "/rpc/course_json_batch_existing"
                | "/rpc/course_json_export"
                | "/rpc/course_catalogue_json_apply"
                | "/rpc/import_training_blocks"
                | "/rpc/import_table_row"
                | "/rpc/reserve_document"
        ) {
            session_dao::extend_import_timeout(&mut tx).await?;
        }
        let id = session.actor.to_string();
        let claims = serde_json::json!({"sub":id,"role":"authenticated","aal":session.assurance,"session_id":session.session_id}).to_string();
        crate::invoice_repository::session_dao::request(&mut tx, claims, path).await?;
        access::authorize(&mut tx, &id, path, all).await?;
        Ok(tx)
    }

    pub async fn overview(&self, session: InvoiceSession, all: bool) -> Result<Vec<u8>, ReadError> {
        let mut tx = self
            .scoped(&session, all, "/rpc/invoice_history_overview")
            .await?;
        let owner = (!all).then(|| session.actor.to_string());
        let invoices = session_dao::invoices(&mut tx, owner.as_deref()).await?;
        if invoices.len() > MAX_INVOICES {
            return Err(ReadError::TooLarge);
        }
        let payments = session_dao::payments(&mut tx, owner.as_deref()).await?;
        if payments.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        tx.commit().await?;
        tokio::task::spawn_blocking(move || project(&invoices, &payments))
            .await
            .map_err(|_| ReadError::Unavailable)?
            .ok_or(ReadError::Invalid)
    }
    pub async fn close(&self) {
        self.reader.close().await;
        if let Some(pool) = &self.xapi_key {
            pool.close().await;
        }
        if let Some(cache) = &self.chat_key_cache {
            cache.clear().await;
        }
        if let Some(pool) = &self.chat_keys {
            pool.close().await;
        }
        if let Some(writer) = &self.writer {
            writer.close().await;
        }
    }
}

fn project(rows: &[Fact], receipts: &[(String, String)]) -> Option<Vec<u8>> {
    let labels: Vec<Vec<_>> = rows
        .iter()
        .map(|r| r.4.iter().map(String::as_str).collect())
        .collect();
    let invoices = rows
        .iter()
        .zip(&labels)
        .map(|(r, l)| decode_invoice(&r.0, &r.1, &r.2, &r.3, l, &r.5))
        .collect::<Option<Vec<_>>>()?;
    let payments = receipts
        .iter()
        .map(|(id, value)| {
            Some(Payment {
                invoice_id: u128::from_be_bytes(parse_uuid_bytes(id).ok()?),
                amount_cents: invoice_cents(value)?,
                voided: false,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    encode(&invoices, &payments)
}
mod request_keys;
