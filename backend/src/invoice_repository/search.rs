//! Literal search with one cursor across all visible categories.
//! The chat reader decrypts its own scoped messages. No decrypted text
//! is sent back to the database for sorting or cursor comparison.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};
mod actor_dao;
mod records;
mod records_dao;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 SEARCH_ROUTES,SearchRequest,search;
 Unified(Query),"unified_search",false,page;
}
const KINDS: [&str; 10] = [
    "chats",
    "clients",
    "contracts",
    "courses",
    "files",
    "finance",
    "forum",
    "jobs",
    "people",
    "wiki",
];
fn default_limit() -> i32 {
    40
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "UnifiedSearchInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Query {
    p_query: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_kind: String,
    p_after_kind: Option<String>,
    p_after_title: Option<String>,
    p_after_id: Option<String>,
    #[serde(default = "default_limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i32>", optional))]
    p_limit: i32,
}
struct Cursor {
    kind: String,
    title: String,
    id: String,
}
impl Query {
    fn cursor(&self) -> Result<Option<Cursor>> {
        if !(2..=100).contains(&self.p_query.trim_matches(' ').chars().count())
            || !(1..=80).contains(&self.p_limit)
            || (!self.p_kind.is_empty() && !KINDS.contains(&self.p_kind.as_str()))
        {
            return Err(BAD);
        }
        match (&self.p_after_kind, &self.p_after_title, &self.p_after_id) {
            (None, None, None) => Ok(None),
            (Some(kind), Some(title), Some(id))
                if KINDS.contains(&kind.as_str()) && title.chars().count() <= 1000 =>
            {
                parse_uuid_bytes(id).map_err(|_| BAD)?;
                Ok(Some(Cursor {
                    kind: kind.clone(),
                    title: title.clone(),
                    id: id.to_ascii_lowercase(),
                }))
            }
            _ => Err(BAD),
        }
    }
}

struct Hit {
    item: Value,
    sort_key: String,
}
async fn page(db: &mut PgConnection, q: Query) -> Result<Value> {
    let operational: bool = actor_dao::operational(db).await?.ok_or(DENIED)?;
    if !operational && !matches!(q.p_kind.as_str(), "courses" | "chats") {
        return Err(DENIED);
    }
    let cursor = q.cursor()?;
    let query = q.p_query.trim_matches(' ');
    let mut folded = None;
    let limit = q.p_limit as usize;
    let mut hits = Vec::with_capacity(limit + 1);
    // Category is the leading sort column. Once we have an extra item
    // there is no need to evaluate the remaining categories.
    for kind in KINDS {
        if (!q.p_kind.is_empty() && q.p_kind != kind)
            || cursor.as_ref().is_some_and(|c| kind < c.kind.as_str())
        {
            continue;
        }
        let after = cursor.as_ref().filter(|c| c.kind == kind);
        let remaining = limit + 1 - hits.len();
        if kind == "chats" {
            if q.p_kind.is_empty() {
                let mut savepoint = db.begin().await?;
                match chats(
                    &mut savepoint,
                    &query.to_lowercase(),
                    after,
                    operational,
                    remaining,
                )
                .await
                {
                    Ok(found) => {
                        savepoint.commit().await?;
                        hits.extend(found);
                    }
                    // In "Alle Bereiche" chat search limits or failures must not hide other categories.
                    Err(ReadError::TooLarge | ReadError::Unavailable | ReadError::Invalid) => {
                        savepoint.rollback().await?;
                    }
                    Err(error) => {
                        let _ = savepoint.rollback().await;
                        return Err(error);
                    }
                }
            } else {
                hits.extend(chats(db, &query.to_lowercase(), after, operational, remaining).await?);
            }
        } else {
            // Reuse the same literal across every non-chat category.
            let needle = match &folded {
                Some(value) => value,
                None => folded.insert(super::text_case::Case::term(db, query).await?),
            };
            hits.extend(records::find(db, kind, needle, after, remaining as i64).await?);
        }
        if hits.len() > limit {
            break;
        }
    }
    let more = hits.len() > limit;
    hits.truncate(limit);
    let next = hits
        .last()
        .filter(|_| more)
        .map(|h| json!({"kind":h.item["kind"],"title":h.sort_key,"id":h.item["id"]}));
    let items = hits.into_iter().map(|h| h.item).collect::<Vec<_>>();
    Ok(json!({"items":items,"has_more":more,"next_cursor":next}))
}

async fn chats(
    db: &mut PgConnection,
    query: &str,
    after: Option<&Cursor>,
    operational: bool,
    remaining: usize,
) -> Result<Vec<Hit>> {
    // Decryption is batched. Keep only the first page after the cursor,
    // plus one lookahead, regardless of the number of matching messages.
    let mut page = std::collections::BTreeMap::new();
    super::chat::search_messages(db, query, 10_000, |id, title, url| {
        let key = title.to_lowercase();
        if after.is_some_and(|c| (key.as_str(), id.as_str()) <= (c.title.as_str(), c.id.as_str())) {
            return;
        }
        page.insert((key, id), (title, url));
        if page.len() > remaining {
            page.pop_last();
        }
    })
    .await?;
    Ok(page
        .into_iter()
        .map(|((sort_key, id), (title, url))| {
            let mut item = json!({"id":id,"kind":"chats","title":title,"detail":""});
            // Every chat hit carries a valid target. Hidden or unknown rooms fall back to the chat list.
            item["url"] = json!(
                url.filter(|url| {
                    operational
                        || (url.starts_with("/courses/") && url.ends_with("/workspace#course-chat"))
                })
                .unwrap_or_else(|| "/chat".into())
            );
            Hit { sort_key, item }
        })
        .collect())
}
