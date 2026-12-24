//! User-authenticated upload reservations. The scanner, Storage signing and
//! finalization remain independent service actions.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use luminovia_domain::identifiers::parse_uuid_bytes;
use sqlx::PgConnection;

mod allocation;
mod allocation_dao;
pub use allocation_dao::{reservation_hooks, reservation_signatures};
mod binding_dao;
mod eligibility;
mod routes;

pub(super) use routes::{allocate_academy_document, reserve_expense_document, reserve_personal};

type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const CONFLICT: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
    RESERVATIONS_ROUTES,ReservationsRequest,reservations;
    ReserveDocument(routes::Document),"reserve_document",true,routes::document;
    MessageDocument(routes::Message),"reserve_message_document",true,routes::message;
    CourseChatDocument(routes::Message),"reserve_course_chat_document",true,routes::course_message;
    OrganisationContract(routes::Contract),"reserve_organisation_contract",true,routes::contract;
    PortfolioEvidence(routes::Evidence),"reserve_learning_portfolio_evidence",true,routes::portfolio;
}

fn id(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

async fn context(db: &mut PgConnection, key: &'static str, value: &str) -> Result<()> {
    super::context_dao::named(db, key, value).await?;
    Ok(())
}

async fn lock(
    db: &mut PgConnection,
    query: crate::invoice_repository::row_dao::Rows,
) -> Result<()> {
    query.optional(db).await?.ok_or(DENIED)?;
    Ok(())
}

use luminovia_domain::upload_policy::canonical_sha256 as hex_digest;
