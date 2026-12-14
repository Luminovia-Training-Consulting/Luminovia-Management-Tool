use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, period::Cursor,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
mod course;
mod delivery;
mod index;
mod personal;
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
async fn require(db: &mut PgConnection, sql: &'static str) -> Result<()> {
    sqlx::query(sql).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn target(
    db: &mut PgConnection,
    key: &str,
    version: Option<&str>,
    session: Option<&str>,
) -> Result<()> {
    sqlx::query("select set_config('luminovia.filing_target',$1,true),set_config('luminovia.filing_version',$2,true),set_config('luminovia.filing_session',$3,true)")
 .bind(key).bind(version.unwrap_or("")).bind(session.unwrap_or("")).execute(db).await?;
    Ok(())
}
async fn actor(db: &mut PgConnection) -> Result<()> {
    require(db, "select id from private.filing_actor_lock for share").await
}
async fn audit(db: &mut PgConnection, action: &str, key: &str, details: Value) -> Result<()> {
    sqlx::query(crate::admin_activity::FILING_AUDIT)
        .bind(action)
        .bind(key)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(())
}
