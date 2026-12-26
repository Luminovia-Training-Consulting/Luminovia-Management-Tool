//! Pure domain rules, validation policies, and shared wire types for the
//! Luminovia portal.

/// Fixed public error fields shared by the API router and its middleware.
#[derive(serde::Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
pub struct ErrorBody {
    pub code: &'static str,
    pub request_id: u64,
}

pub mod account_scopes;
pub mod api_key_prefix;
pub mod attendance_csv;
pub mod auth_fences;
pub mod bearer;
pub mod calendar_feed;
pub mod canonical_json;
pub mod certificate_verify;
pub mod chat_retention;
pub mod commerce_source;
pub mod company_integration;
pub mod contract_review;
pub mod course_price_import;
pub mod dashboard;
pub mod database_mounts;
pub mod deletion_worker;
pub mod document_lines;
pub mod dunning;
pub mod ecb_fx;
pub mod edge_inputs;
pub mod einvoice;
pub mod file_verification;
pub mod forecast_inputs;
pub mod forecast_wire;
pub mod framework_payment;
pub mod gdpr_export;
pub mod hex;
pub mod http_range;
pub mod identifiers;
pub mod invoice_ledger;
pub mod invoice_overview;
pub mod invoice_snapshot;
pub mod invoice_submission;
pub mod job_source;
pub mod lms_standards;
pub mod lti_ags;
pub mod native_compose;
pub mod native_inputs;
pub mod platform_split;
#[cfg(feature = "http")]
pub mod problem;
pub mod profile_reference;
pub mod qualification_passport;
pub mod release_image;
pub mod release_paths;
pub mod removal_identity;
pub mod retired_inputs;
pub mod scanner_version;
pub mod sepa;
pub mod session;
pub mod single_capacity_sql;
pub mod sql_lex;
pub mod storage_baseline;
pub mod storage_gateway;
pub mod storage_pin;
pub mod sysutil;
pub mod tar_read;
pub mod tax_accounting;
pub mod teaching_price;
pub mod upload_lease;
pub mod upload_policy;
pub mod webauthn_policy;
pub mod website_enquiry;

pub use session::{Assurance, InvoiceSession};
