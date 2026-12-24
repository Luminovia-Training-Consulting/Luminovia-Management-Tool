use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, period::Cursor,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
mod catalogue_dao;
pub(crate) mod course;
mod delivery;
pub(crate) mod index;
mod index_dao;
pub(crate) mod personal;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;
super::api_routes::api_routes! {
 FILES_ADMIN_ROUTES,FilesAdminRequest,files_admin;
 Index(index::Query),"document_index",false,index::read;
 Delivery(delivery::Lookup),"file_delivery_metadata",false,delivery::lookup;
 Search(personal::Search),"document_discovery",false,personal::discover;
 Rename(personal::Rename),"rename_document",true,personal::rename;
 Annotate(personal::Organise),"save_document_organisation",true,personal::organise;
 Evidence(course::Evidence),"attach_course_session_evidence",true,course::attach;
 Outline(course::Outline),"save_course_teaching_outline",true,course::outline;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
async fn require(
    db: &mut PgConnection,
    sql: crate::invoice_repository::row_dao::Rows,
) -> Result<()> {
    sql.optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn target(
    db: &mut PgConnection,
    key: &str,
    version: Option<&str>,
    session: Option<&str>,
) -> Result<()> {
    local_context!(db,
        "filing_target" => key,
        "filing_version" => version.unwrap_or(""),
        "filing_session" => session.unwrap_or(""),
    )
    .await?;
    Ok(())
}
async fn actor(db: &mut PgConnection) -> Result<()> {
    require(db, crate::invoice_repository::row_dao::filing_actor_lock()).await
}
async fn audit(db: &mut PgConnection, action: &str, key: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::FILING_AUDIT
        .record(db, action, key, &details)
        .await?;
    Ok(())
}
