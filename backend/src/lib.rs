//! Compatibility facade re-exporting Luminovia workspace crates for binaries,
//! examples, and integration tests.

pub use luminovia_auth::website_enquiry_auth;
#[cfg(feature = "ts-bindings")]
pub use luminovia_db::ts_contracts;
pub use luminovia_db::{
    accounts_openapi, audit_producers, company_webhook_queue, company_webhook_round, exam_papers,
    invoice_repository, mail_notice_assembly, mail_notice_copy, mail_notice_delivery,
    mail_notice_message, mail_notice_offer, mail_notice_queue, mail_notice_relay,
    mail_notice_round, mail_smtp_transport, outline_dao, portal_route, statement_digest, storage,
    training_dao, transaction_dao, website_enquiry_http, worker_ipc,
};
pub use luminovia_domain::{
    Assurance, ErrorBody, InvoiceSession, account_scopes, api_key_prefix, attendance_csv,
    auth_fences, bearer, calendar_feed, canonical_json, chat_retention, commerce_source,
    company_integration, contract_review, course_price_import, dashboard, database_mounts,
    deletion_worker, document_lines, edge_inputs, file_verification, forecast_inputs,
    forecast_wire, framework_payment, hex, identifiers, invoice_ledger, invoice_overview,
    invoice_snapshot, invoice_submission, job_source, lti_ags, native_compose, native_inputs,
    platform_split, problem, profile_reference, qualification_passport, release_image,
    release_paths, removal_identity, retired_inputs, scanner_version, session, single_capacity_sql,
    sql_lex, storage_baseline, storage_gateway, storage_pin, sysutil, tar_read, teaching_price,
    upload_lease, upload_policy, website_enquiry,
};
pub use luminovia_pdf::{PdfError, pdf, render_pdf, render_pdf_bytes, render_pdf_value};
pub use luminovia_workers::{website_enquiry_listener, website_enquiry_worker};
