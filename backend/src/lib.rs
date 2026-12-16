//! Application rules and typed data access for the native portal.
//! Optional transports use separate scoped logins for reads and commands.

pub mod account_scopes;
#[cfg(feature = "finance-db")]
pub mod activity_facts_sql;
#[cfg(feature = "finance-db")]
pub mod admin_activity;
pub mod attendance_csv;
#[cfg(feature = "finance-db")]
pub mod auth_event_clear;
#[cfg(feature = "finance-db")]
pub mod calendar_effects_sql;
pub mod calendar_feed;
#[cfg(feature = "finance-db")]
pub mod chat_retention;
pub mod company_integration;
#[cfg(all(feature = "finance-db", target_os = "linux"))]
pub mod company_webhook_queue;
#[cfg(feature = "finance-db")]
pub mod company_webhook_round;
#[cfg(feature = "contract-review")]
pub mod contract_review;
pub mod course_price_import;
#[cfg(feature = "finance-db")]
pub mod dashboard;
pub mod deletion_worker;
#[cfg(feature = "finance-db")]
mod document_lines;
pub mod file_verification;
pub mod forecast_inputs;
#[cfg(feature = "finance-db")]
pub mod forecast_wire;
pub mod framework_payment;
pub mod identifiers;
pub mod invoice_ledger;
pub mod invoice_overview;
#[cfg(feature = "finance-db")]
pub mod invoice_repository;
#[cfg(feature = "finance-db")]
pub mod transaction_dao;
#[cfg(feature = "finance-db")]
pub mod invoice_snapshot;
pub mod invoice_submission;
pub mod job_source;
pub mod lti_ags;
#[cfg(feature = "finance-db")]
pub mod mail_notice_assembly;
pub mod mail_notice_copy;
#[cfg(feature = "finance-db")]
pub mod mail_notice_delivery;
#[cfg(feature = "finance-db")]
pub mod mail_notice_message;
#[cfg(feature = "finance-db")]
pub mod mail_notice_offer;
#[cfg(all(feature = "finance-db", target_os = "linux"))]
pub mod mail_notice_queue;
#[cfg(feature = "finance-db")]
pub mod mail_notice_relay;
#[cfg(feature = "finance-db")]
pub mod mail_notice_round;
#[cfg(feature = "finance-db")]
pub mod mail_smtp_transport;
pub mod platform_split;
pub mod portal_route;
pub mod qualification_passport;
#[cfg(feature = "finance-db")]
pub mod reminder_sql;
#[cfg(feature = "finance-db")]
pub mod removal_identity;
pub mod teaching_price;
pub mod upload_lease;
pub mod upload_policy;
pub mod website_enquiry;
#[cfg(feature = "finance-db")]
pub mod website_enquiry_auth;
#[cfg(feature = "finance-db")]
pub mod website_enquiry_http;
#[cfg(all(feature = "finance-db", target_os = "linux"))]
pub mod website_enquiry_listener;
#[cfg(feature = "finance-db")]
pub mod website_enquiry_worker;
#[cfg(all(feature = "finance-db", target_os = "linux"))]
mod worker_ipc;
#[cfg(feature = "finance-db")]
#[path = "activity_tail/worker.rs"]
pub mod worker_transitions;

/// The operator and the offline consent installer bind the same statement.
#[cfg(feature = "finance-db")]
pub const PUSH_KEY_ROTATION: &str = "update portal_push.devices d set active=false,
 updated_at=transaction_timestamp(),consent_generation=b.next_generation
 from unnest($1::text[]::uuid[],$2::bigint[],$3::bigint[]) as b(id,prior,next_generation)
 where d.id=b.id and d.active and d.consent_generation=b.prior";
