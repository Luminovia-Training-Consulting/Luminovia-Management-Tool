//! Direct authenticated chat writes. Message, revision and retry-receipt
//! bodies are encrypted before they enter the database writer views.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use crate::identifiers::parse_uuid_bytes;
use sqlx::PgConnection;

mod mentions;
mod mutate;
mod send;

pub(super) use send::send_message;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const STALE: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
    CHAT_WRITE_ROUTES,ChatWriteRequest,chat_write;
    SendPlain(send::Plain),"send_message",true,send::plain;
    EditPlain(mutate::Plain),"edit_message",true,mutate::plain;
    SendMentions(send::WithMentions),"send_message_with_mentions",true,send::with_mentions;
    SendReply(send::Reply),"send_chat_reply",true,send::reply;
    EditMentions(mutate::WithMentions),"edit_message_with_mentions",true,mutate::with_mentions;
    Delete(mutate::Message),"delete_message",true,mutate::delete;
}

fn id(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

async fn context(db: &mut PgConnection, key: &'static str, value: &str) -> Result<()> {
    sqlx::query("select set_config($1,$2,true)")
        .bind(key)
        .bind(value)
        .execute(db)
        .await?;
    Ok(())
}

async fn actor_lock(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('chat-send:'||auth.uid()::text,0))")
        .execute(db).await?;
    Ok(())
}

async fn cipher_writer(db: &mut PgConnection) -> Result<()> {
    context(db, "luminovia.chat_write", "rust-v1").await
}

fn active_body(value: Option<&str>, document: bool) -> Result<&str> {
    let value = value.ok_or(BAD)?;
    if value.chars().count() > 8000
        || value.contains('\0')
        || (!document && value.trim_matches(' ').is_empty())
    {
        return Err(BAD);
    }
    Ok(value)
}
