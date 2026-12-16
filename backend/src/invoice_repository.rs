//! Optional SQLx adapter with an isolated command pool. The caller authenticates the user first.
//! No API request parameter may supply the actor or the connection settings.
mod pricing;
pub use pricing::{PRICING_ROUTES, PricingRequest};
mod academy;
mod builder;
pub(crate) mod journal_dao;
pub use academy::seat_revision::advance_installation_seat_revision;
pub use academy::seats::installation_occupancy;
mod academy_capacity;
mod academy_profile;
mod academy_upload;
mod access;
mod access_files;
mod accounting;
mod api_routes;
mod archives;
mod assessments;
mod assignment_snapshot;
mod assistance;
mod attempt_history;
mod attendance;
mod audience;
mod authoring;
mod billing_upload;
mod branding;
#[path = "business_activity_sql.rs"]
mod business_activity;
mod capabilities;
mod chat;
mod chat_effects;
mod chat_history;
mod chat_write;
mod claim_rules;
pub use claim_rules::CLAIM_WINDOWS;
mod claims;
mod comments;
mod course_hooks;
mod course_ownership;
mod course_series;
mod coursework;
mod deletion_index;
mod deletion_review;
#[path = "delivery_activity.rs"]
mod delivery_activity;
mod discussions;
mod enrolment_pins;
mod enrolments;
mod exam_papers;
mod exams;
mod files_admin;
mod forum;
mod grading;
mod handover;
mod import_orders;
pub mod integration_worker;
mod integrations;
mod invoice_item;
mod job_effects;
mod json_budget;
mod launches;
mod learning_files;
mod learning_notices;
mod learning_remaining;
mod learning_scan;
mod lti;
pub mod mail_worker;
mod materials;
mod messaging;
mod nested;
pub mod notice_policy;
mod notification_create;
mod offer_mail;
mod organisations;
mod oversight;
mod package_upload;
mod packages;
mod participants;
mod pathways;
mod people;
mod plan;
mod planner_blocks;
mod png;
mod portal;
mod profiles;
mod progress;
mod publication;
mod pwa;
mod readiness;
mod single_capacity;
pub mod slot_write;
mod staffing;
mod submission_policy;
pub use readiness::course_start_ready;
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
pub use deletion_review::{DeletionReviewRequest, removal};
mod mail_settings;
pub use billing_upload::worker as billing_worker;
pub use pwa::{BrandUpload, PwaRequest};
mod invitations_admin;
mod reservations;
mod role_admission;
mod role_authority;
mod search;
mod staff_accounts;
mod staff_api;
mod submission;
mod targets;
mod taxonomy;
mod text_case;
mod token_meter;
mod topics;
mod wiki;
mod workflow;
mod workspace;
pub use accounting::{ACCOUNTING_ROUTES, AccountingRequest};
pub use registry::PortalRequest;
mod catalogue;
pub use catalogue::{CATALOGUE_ROUTES, CatalogueRequest};
mod amendments;
mod jobs;
mod orders;
mod publication_material;
pub mod scheduled;
mod subject;
pub use amendments::revision_statements;
pub use jobs::{JOB_ROUTES, JobRequest};
mod canonical;
mod consent_effects;
mod contracts;
mod editor;
mod exchange;
mod framework;
mod preferences;
mod receipts;
mod reminder_sources;
pub use editor::{EDITOR_ROUTES, EditError};
pub use exchange::intake::{Failure as ImportFailure, IMPORT_ROUTES};
pub use exchange::{BATCH, EXCHANGE_ROUTES, ExchangeRequest};
pub use framework::{FRAMEWORK_ROUTES, FrameworkRequest};
pub use preferences::{PERSONAL_ROUTES, PersonalRequest};
mod analytics;
mod work;
pub use work::{WORK_ROUTES, WorkRequest};
mod links;
mod training;
pub use training::{DeliveryRequest, PreparationRequest, TrainingRequest};
mod settlement;
pub use settlement::{AssignmentExport, ReconcileRequest, SettlementRequest};
mod control;
pub use control::ControlRequest;
mod learning;
pub use learning::LearningRequest;
mod period;
mod quota;
mod write_limits;
pub use analytics::AnalyticsRequest;
mod commission;
mod forecast;
mod revenue;
mod staff;
mod summary;
mod vacancies;
pub use commission::CommissionRequest;
pub use staff::StaffRequest;
mod earnings;
pub use earnings::EarningsRequest;
mod ordered_rows;
mod records;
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
#[derive(Clone)]
pub struct InvoiceRepository {
    reader: PgPool,
    writer: Option<PgPool>,
    chat_keys: Option<PgPool>,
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

const READER_ROLE: &str = "
    select not (r.rolsuper or r.rolinherit or r.rolcreatedb or r.rolcreaterole
                or r.rolreplication or r.rolbypassrls)
       and current_user = session_user
       and r.rolname not in ('authenticated', 'service_role', 'authenticator', 'anon')
       and pg_has_role(r.oid, 'authenticated', 'SET')
       and not exists (
           select 1 from pg_catalog.pg_auth_members m
           where m.member = r.oid and (m.roleid <> 'authenticated'::regrole
                or m.admin_option or m.inherit_option)
       )
    from pg_catalog.pg_roles r where r.rolname = session_user";

const REQUEST: &str = "
    select set_config('TimeZone','UTC',true),set_config('request.jwt.claims', $1, true),
           set_config('request.path', $2, true),
           set_config('request.method', 'POST', true)";

const INVOICES: &str = "
    select id::text, issued_on::text, currency, status::text, labels, total_amount::text
    from private.book_invoices where ($1::uuid is null or user_id = $1::uuid) limit $2";

const PAYMENTS: &str = "
    select p.invoice_id::text, p.amount::text
    from private.book_receipts p join private.book_invoices i on i.id = p.invoice_id
    where p.voided_at is null and ($1::uuid is null or i.user_id = $1::uuid) limit $2";

impl InvoiceRepository {
    /// Use a dedicated NOINHERIT login whose only membership is authenticated.
    /// Reject privileged or unrelated roles on every new physical connection.
    pub async fn connect(options: PgConnectOptions, connections: u32) -> Result<Self, ReadError> {
        if !(1..=4).contains(&connections) {
            return Err(ReadError::Invalid);
        }
        let pool = PgPoolOptions::new()
            .max_connections(connections)
            .acquire_timeout(Duration::from_secs(2))
            .after_connect(|conn, _| {
                Box::pin(async move {
                    let safe: bool = sqlx::query_scalar(READER_ROLE).fetch_one(conn).await?;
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
                    "set transaction isolation level read committed, read write"
                } else {
                    "set transaction isolation level serializable, read write"
                },
            )
        } else {
            (
                &self.reader,
                "set transaction isolation level repeatable read, read only",
            )
        };
        let mut tx = pool.begin().await?;
        sqlx::query(isolation).execute(&mut *tx).await?;
        sqlx::query("set local role authenticated")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local statement_timeout = '3000ms'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local datestyle = 'ISO, YMD'")
            .execute(&mut *tx)
            .await?;
        let id = session.actor.to_string();
        let claims = serde_json::json!({"sub":id,"role":"authenticated","aal":session.assurance,"session_id":session.session_id}).to_string();
        sqlx::query(REQUEST)
            .bind(claims)
            .bind(path)
            .execute(&mut *tx)
            .await?;
        access::authorize(&mut tx, &id, path, all).await?;
        Ok(tx)
    }

    pub async fn overview(&self, session: InvoiceSession, all: bool) -> Result<Vec<u8>, ReadError> {
        let mut tx = self
            .scoped(&session, all, "/rpc/invoice_history_overview")
            .await?;
        let owner = (!all).then(|| session.actor.to_string());
        let invoices: Vec<Fact> = sqlx::query_as(INVOICES)
            .bind(&owner)
            .bind(MAX_INVOICES as i64 + 1)
            .fetch_all(&mut *tx)
            .await?;
        if invoices.len() > MAX_INVOICES {
            return Err(ReadError::TooLarge);
        }
        let payments: Vec<(String, String)> = sqlx::query_as(PAYMENTS)
            .bind(owner)
            .bind(MAX_PAYMENTS as i64 + 1)
            .fetch_all(&mut *tx)
            .await?;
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
