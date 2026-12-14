use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, chat, chat_write, parse_uuid_bytes,
    period::Cursor, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod messages;
mod send;
mod settings;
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
async fn require(db: &mut PgConnection, q: &'static str) -> Result<()> {
    sqlx::query(q).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn actor(db: &mut PgConnection) -> Result<()> {
    require(db, "select id from private.discussion_actor_lock for share").await?;
    require(
        db,
        "select role from private.discussion_roles order by role for share",
    )
    .await
}
async fn company(db: &mut PgConnection, internal: bool) -> Result<()> {
    if internal {
        require(
            db,
            "select singleton from private.discussion_platform for share",
        )
        .await?;
    }
    require(db, "select id from private.discussion_company for share").await?;
    if internal {
        require(
            db,
            "select organisation_id from private.discussion_premium for share",
        )
        .await?;
    }
    Ok(())
}
async fn audit(
    db: &mut PgConnection,
    action: &str,
    key: Option<&str>,
    details: Value,
) -> Result<()> {
    sqlx::query("insert into private.discussion_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)")
 .bind(action).bind(key).bind(details.to_string()).execute(db).await?;
    Ok(())
}
