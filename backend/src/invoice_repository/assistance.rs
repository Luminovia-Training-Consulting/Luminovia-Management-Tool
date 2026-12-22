//! Support conversations and announcements. Each route operates in one actor-bound transaction.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes,
    period::{Cursor, bounded},
    records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
pub(crate) mod bulletins;
pub(crate) mod changes;
pub use changes::wire_read_dao::support_activity_hooks;
pub(crate) mod publish;
pub use publish::{announcement_activity_hooks, announcement_archive_activity_hooks};
mod rows;
pub(crate) mod tickets;
mod topics;

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
// Both the UI projection and locked mutation use the same reopen window.
fn reopen_cutoff(now: jiff::Timestamp) -> Result<jiff::Timestamp> {
    super::period::shift(now, -30 * 86400)
}

super::api_routes::api_routes! {
 ASSISTANCE_ROUTES,AssistanceRequest,assistance;
 Context(Empty),"support_context",false,tickets::context;
 Inbox(tickets::Inbox),"support_inbox",false,tickets::inbox;
 Ticket(tickets::Key),"support_ticket",false,tickets::detail;
 Create(changes::Create),"create_support_ticket",true,changes::create;
 Update(changes::Update),"update_support_ticket",true,changes::update;
 Notices(bulletins::List),"announcements",false,bulletins::list;
 Notice(bulletins::Revision),"announcement",false,bulletins::one;
 Acknowledge(bulletins::Revision),"acknowledge_announcement",true,bulletins::acknowledge;
 AdminList(bulletins::AdminList),"admin_announcements",false,bulletins::admin_list;
 Admin(bulletins::Key),"admin_announcement",false,bulletins::admin;
 Manage(publish::Input),"manage_announcement",true,publish::manage;
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AssistanceEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn decode(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn page(mut items: Vec<Value>, limit: i64, column: &str) -> Value {
    let more = items.len() > limit as usize;
    items.truncate(limit as usize);
    let cursor = items
        .last()
        .filter(|_| more)
        .map(|v| json!({"at":v[column],"id":v["id"]}));
    json!({"items":items,"has_more":more,"next_cursor":cursor})
}
fn search(term: &str, max: usize) -> Result<()> {
    if term.contains('\0') || term.chars().count() > max {
        return Err(BAD);
    }
    Ok(())
}
async fn actor(db: &mut PgConnection) -> Result<(bool, bool)> {
    crate::invoice_repository::projection_dao::assist_actor()
        .record_optional(db)
        .await?
        .ok_or(DENIED)
}
async fn lock(db: &mut PgConnection) -> Result<(bool, bool)> {
    crate::invoice_repository::row_dao::assist_lock_account()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::assist_lock_roles()
        .drain(&mut *db)
        .await?;
    actor(db).await
}
async fn audit(db: &mut PgConnection, action: &str, key: &str) -> Result<()> {
    crate::invoice_repository::journal_dao::assist_lock_audit(db, action, key).await?;
    Ok(())
}
