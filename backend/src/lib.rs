//! Pure application rules staged alongside the existing portal.
//!
//! The browser and PostgreSQL continue to own the current invoice flow. The
//! Rust functions can be compared to its contract before any routing changes.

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
#[cfg(feature = "contract-review")]
pub mod contract_review;
pub mod course_price_import;
#[cfg(feature = "finance-api")]
pub mod dashboard;
pub mod deletion_worker;
pub mod file_verification;
pub mod forecast_inputs;
#[cfg(feature = "finance-api")]
pub mod forecast_wire;
pub mod framework_payment;
pub mod identifiers;
pub mod invoice_ledger;
pub mod invoice_overview;
#[cfg(feature = "finance-db")]
pub mod invoice_repository;
#[cfg(feature = "finance-api")]
pub mod invoice_snapshot;
pub mod invoice_submission;
pub mod job_source;
pub mod lti_ags;
pub mod platform_split;
pub mod portal_route;
pub mod qualification_passport;
#[cfg(feature = "finance-db")]
pub mod removal_identity;
pub mod teaching_price;
pub mod upload_lease;
pub mod upload_policy;
pub mod website_enquiry;
#[cfg(feature = "finance-db")]
#[path = "activity_tail/worker.rs"]
pub mod worker_transitions;
