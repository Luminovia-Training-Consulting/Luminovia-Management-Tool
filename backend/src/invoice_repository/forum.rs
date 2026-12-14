//! Staff forum. The actor is always derived from the verified transaction.
//! Writes use the shared serializable session and lock thread before post.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use crate::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
pub(super) mod document;
mod posts;
mod read;
mod reports;
mod threads;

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
#[serde(deny_unknown_fields)]
struct Thread {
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
    sqlx::query(
        "select
        set_config('luminovia.forum_thread',$1,true),set_config('luminovia.forum_post',$2,true)",
    )
    .bind(thread)
    .bind(post)
    .execute(db)
    .await?;
    Ok(())
}

async fn author_lock(db: &mut PgConnection) -> Result<()> {
    sqlx::query(
        "select
        pg_advisory_xact_lock(hashtextextended('knowledge-author:'||auth.uid()::text,0))",
    )
    .execute(db)
    .await?;
    Ok(())
}

async fn readable(db: &mut PgConnection, thread: &str) -> Result<()> {
    sqlx::query("select id from private.forum_visible where id=$1::text::uuid")
        .bind(thread)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

async fn moderator(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select id from private.forum_actor where moderator")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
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
    let row = sqlx::query(
        "select owner_id=auth.uid() as
        own,locked,archived,category_id::text,metadata_version,accepted_post_id::text
        from private.forum_lock_thread for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let moderator: bool =
        sqlx::query_scalar("select moderator from private.forum_actor where staff")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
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
    sqlx::query(
        "select id from private.forum_lock_category where id=$1::text::uuid for
        share",
    )
    .bind(key)
    .fetch_optional(db)
    .await?
    .ok_or(BAD)?;
    Ok(())
}
async fn audit(db: &mut PgConnection, key: &str, action: &str, details: Value) -> Result<()> {
    sqlx::query(
        "insert into private.forum_log_events(actor_id,action,resource_id,details)
        values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    )
    .bind(action)
    .bind(key)
    .bind(details.to_string())
    .execute(db)
    .await?;
    Ok(())
}
