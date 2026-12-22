//! Application rules and typed data access for the native portal.
//! Optional transports use separate scoped logins for reads and commands.

#[cfg(feature = "http-server")]
/// Fixed public error fields shared by the API router and its middleware.
#[derive(serde::Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
pub struct ErrorBody {
    pub code: &'static str,
    pub request_id: u64,
}

pub mod account_scopes;
pub mod attendance_csv;
pub mod bearer;
pub mod calendar_feed;
#[cfg(feature = "finance-db")]
pub mod canonical_json;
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
pub mod document_lines;
#[path = "bin/common/edge_inputs.rs"]
pub mod edge_inputs;
#[cfg(feature = "finance-db")]
#[path = "bin/common/exam_papers.rs"]
pub mod exam_papers;
pub mod file_verification;
pub mod forecast_inputs;
#[cfg(feature = "finance-db")]
pub mod forecast_wire;
pub mod framework_payment;
pub mod hex;
pub mod identifiers;
pub mod invoice_ledger;
pub mod invoice_overview;
#[cfg(feature = "finance-db")]
pub mod invoice_repository;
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
#[path = "bin/common/native_inputs.rs"]
pub mod native_inputs;
pub mod platform_split;
pub mod portal_route;
pub mod qualification_passport;
#[cfg(feature = "finance-db")]
pub mod removal_identity;
#[path = "bin/common/retired_inputs.rs"]
pub mod retired_inputs;
#[cfg(feature = "finance-db")]
pub mod single_capacity_sql;
pub mod sql_lex;
pub mod sysutil;
pub mod tar_read;
pub mod teaching_price;
#[cfg(feature = "finance-db")]
#[path = "bin/common/training_dao.rs"]
pub mod training_dao;
#[cfg(feature = "finance-db")]
pub mod transaction_dao;
#[cfg(feature = "ts-bindings")]
pub mod ts_contracts;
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
