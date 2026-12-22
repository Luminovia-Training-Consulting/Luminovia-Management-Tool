//! Staff forum. The actor is always derived from the verified transaction.
//! Writes use the shared serializable session and lock thread before post.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use crate::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod dao;
pub(super) mod document;
pub(crate) mod posts;
pub use posts::{forum_creation_hooks, forum_edit_hooks};
pub(crate) mod read;
mod reports;
mod threads;
pub use threads::{
    answer_signature, forum_cleanup_signature, metadata_activity_hooks, moderation_signature,
};

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;
const LIMIT: ReadError = ReadError::TooLarge;

super::api_routes::api_routes! {
 FORUM_ROUTES,ForumRequest,forum;
 List(read::List),"forum_threads_list",false,read::list;
 Thread(read::Key),"forum_thread",false,read::thread;
 Quote(read::Quote),"forum_quote",false,read::quote;
 Posts(Thread),"forum_posts",false,read::posts;
 Reports(read::Empty),"forum_reports",false,read::reports;
 Create(posts::Create),"create_forum_thread",true,posts::create;
 Add(posts::Add),"add_forum_post",true,posts::add;
 Edit(posts::Edit),"edit_forum_post",true,posts::edit;
 Delete(posts::Delete),"delete_forum_post",true,posts::delete;
 Metadata(threads::Metadata),"edit_forum_thread_metadata",true,threads::metadata;
 Moderate(threads::Moderate),"moderate_forum_thread",true,threads::moderate;
 Answer(threads::Answer),"accept_forum_answer",true,threads::answer;
 Subscribe(threads::Subscribe),"subscribe_forum_thread",true,threads::subscribe;
 Report(reports::Report),"report_forum_post",true,reports::report;
 Resolve(reports::Resolve),"resolve_forum_report",true,reports::resolve;
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ForumThreadIdInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Thread {
    p_thread_id: String,
}

fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}

fn bounded(s: &str, min: usize, max: usize) -> Result<&str> {
    let s = s.trim_matches(' ');
    if s.contains('\0') || !(min..=max).contains(&s.chars().count()) {
        return Err(BAD);
    }
    Ok(s)
}

async fn context(db: &mut PgConnection, thread: &str, post: &str) -> Result<()> {
    local_context!(db,
        "forum_thread" => thread,
        "forum_post" => post,
    )
    .await?;
    Ok(())
}

async fn author_lock(db: &mut PgConnection) -> Result<()> {
    crate::invoice_repository::context_dao::Lock::actor("knowledge-author:", "")
        .acquire(db)
        .await?;
    Ok(())
}

async fn readable(db: &mut PgConnection, thread: &str) -> Result<()> {
    crate::invoice_repository::row_dao::forum_visible(thread)
        .optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

async fn moderator(db: &mut PgConnection) -> Result<()> {
    dao::moderator(db).await?.ok_or(DENIED)?;
    Ok(())
}

struct Locked {
    owner: bool,
    moderator: bool,
    closed: bool,
    category: String,
    version: i32,
    accepted: Option<String>,
}
async fn lock(db: &mut PgConnection) -> Result<Locked> {
    let row = dao::lock(db).await?.ok_or(DENIED)?;
    let moderator = dao::staff(db).await?.ok_or(DENIED)?;
    Ok(Locked {
        owner: row.try_get("own")?,
        moderator,
        closed: row.try_get::<bool, _>("locked")? || row.try_get::<bool, _>("archived")?,
        category: row.try_get("category_id")?,
        version: row.try_get("metadata_version")?,
        accepted: row.try_get("accepted_post_id")?,
    })
}
async fn category(db: &mut PgConnection, key: &str) -> Result<()> {
    crate::invoice_repository::projection_dao::forum_lock_category_for_id(key)
        .row_optional(db)
        .await?
        .ok_or(BAD)?;
    Ok(())
}
async fn audit(db: &mut PgConnection, key: &str, action: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::FORUM_LOG_EVENTS
        .record(db, action, key, &details)
        .await?;
    Ok(())
}
