use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, chat, chat_write, parse_uuid_bytes,
    period::Cursor, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod dao;
mod messages;
mod send;
pub(crate) mod settings;
pub(super) use send::lock_course_poster;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
 DISCUSSIONS_ROUTES,DiscussionsRequest,discussions;
 Rooms(messages::Rooms),"course_chat_rooms",false,messages::rooms;
 Messages(messages::Messages),"course_chat_messages",false,messages::messages;
 Protection(settings::Read),"course_chat_protection",false,settings::read;
 Change(settings::Change),"set_course_chat_protection",true,settings::change;
 Send(send::Message),"send_course_chat_message",true,send::message;
 Attachment(send::Attachment),"send_course_chat_attachment",true,send::attachment;
 Inspect(messages::Inspect),"inspect_company_course_chat",true,messages::inspect;
 Resolve(settings::Origin),"resolve_participant_chat_origin",true,settings::resolve;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn optional(v: Value) -> Result<Option<String>> {
    match v {
        Value::String(s) => Ok(Some(s)),
        Value::Null => Ok(None),
        _ => Err(BAD),
    }
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
async fn require(db: &mut PgConnection, q: crate::invoice_repository::row_dao::Rows) -> Result<()> {
    q.optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn actor(db: &mut PgConnection) -> Result<()> {
    require(
        db,
        crate::invoice_repository::row_dao::discussion_actor_lock(),
    )
    .await?;
    require(db, crate::invoice_repository::row_dao::discussion_roles()).await
}
async fn company(db: &mut PgConnection, internal: bool) -> Result<()> {
    if internal {
        require(
            db,
            crate::invoice_repository::row_dao::discussion_platform(),
        )
        .await?;
    }
    require(db, crate::invoice_repository::row_dao::discussion_company()).await?;
    if internal {
        require(db, crate::invoice_repository::row_dao::discussion_premium()).await?;
    }
    Ok(())
}
async fn audit(
    db: &mut PgConnection,
    action: &str,
    key: Option<&str>,
    details: Value,
) -> Result<()> {
    crate::invoice_repository::journal_dao::DISCUSSION_AUDIT
        .record_optional(db, action, key, &details)
        .await?;
    Ok(())
}
