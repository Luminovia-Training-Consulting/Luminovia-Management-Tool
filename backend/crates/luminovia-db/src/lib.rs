//! PostgreSQL repositories, transactional DAOs, and worker queue adapters.

pub mod accounts_openapi;
pub mod audit_producers;
pub mod company_webhook_queue;
pub mod company_webhook_round;
pub mod exam_papers;
pub mod invoice_repository;
pub mod mail_notice_assembly;
pub mod mail_notice_copy;
pub mod mail_notice_delivery;
pub mod mail_notice_message;
pub mod mail_notice_offer;
pub mod mail_notice_queue;
pub mod mail_notice_relay;
pub mod mail_notice_round;
pub mod mail_smtp_transport;
pub mod outline_dao;
pub mod portal_route;
pub mod statement_digest;
pub mod storage;
pub mod training_dao;
pub mod transaction_dao;
#[cfg(feature = "ts-bindings")]
pub mod ts_contracts;
pub mod website_enquiry_http;
pub mod worker_ipc;
