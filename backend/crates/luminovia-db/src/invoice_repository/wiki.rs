//! Knowledge pages. One authoring transaction appends a revision and moves
//! the draft head. The published head only changes on explicit publication.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, forum::document::plain};
use luminovia_domain::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
pub(crate) mod read;
pub(crate) mod write;
pub use write::wiki_activity_hooks;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
 WIKI_ROUTES,WikiRequest,wiki;
 List(read::List),"wiki_pages_list",false,read::list;
 Page(Key),"wiki_page",false,read::page;
 History(Key),"wiki_page_history",false,read::history;
 Attachments(read::Links),"wiki_attachments",false,read::attachments;
 Access(Key),"wiki_attachment_access",false,read::access;
 Templates(read::Templates),"wiki_course_templates",false,read::templates;
 Choices(read::Choices),"wiki_course_template_choices",false,read::choices;
 Save(write::Save),"save_wiki_page",true,write::save;
 Attach(write::Attach),"manage_wiki_attachment",true,write::attach;
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "WikiPageInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Key {
    p_id: String,
}
pub(super) const LINK_LIMIT: i64 = 20;
/// A target may already exist on an older page beyond the current cap.
/// The caller fetches that target independently of the bounded other links.
pub(super) fn needs_link(links: &[String], target: &str) -> Result<bool> {
    if links.iter().any(|id| id == target) {
        Ok(false)
    } else if links.len() >= LINK_LIMIT as usize {
        Err(ReadError::TooLarge)
    } else {
        Ok(true)
    }
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn optional(v: Value) -> Result<Option<String>> {
    match v {
        Value::String(s) => Ok(Some(id(&s)?)),
        Value::Null => Ok(None),
        _ => Err(BAD),
    }
}
async fn context(
    db: &mut PgConnection,
    page: &str,
    org: Option<&str>,
    version: Option<&str>,
) -> Result<()> {
    local_context!(db,
        "wiki_target" => page,
        "wiki_company" => org.unwrap_or(""),
        "wiki_version" => version.unwrap_or(""),
    )
    .await?;
    Ok(())
}
