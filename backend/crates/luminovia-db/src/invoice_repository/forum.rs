//! Staff forum. The actor is always derived from the verified transaction.
//! Writes use the shared serializable session and lock thread before post.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use luminovia_domain::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod dao;
pub(super) mod document {
    //! Validate the editor's restricted document tree and reproduce the plain-text
    //! search index. Existing request identities hash PostgreSQL's JSONB encoding.
    use super::super::training::receipts::fingerprint;
    use super::{BAD, Result, Value};

    pub(super) struct Document {
        pub(super) source: String,
        pub(super) text: String,
        pub(super) hash: String,
    }

    pub(in crate::invoice_repository) fn plain(value: &Value) -> Result<String> {
        let mut tree = Tree::default();
        tree.visit(value, 0)?;
        Ok(tree.text)
    }
    pub(super) fn validate(value: &Value) -> Result<Document> {
        let text = plain(value)?;
        if text.trim_matches(' ').is_empty() {
            return Err(BAD);
        }
        if value.to_string().len() > 200_000 {
            return Err(BAD);
        }
        let source = crate::invoice_repository::canonical::jsonb(value, 200_000).ok_or(BAD)?;
        Ok(Document {
            hash: fingerprint(&source),
            source,
            text,
        })
    }

    fn keys(v: &Value, allowed: &[&str]) -> Result<()> {
        if !v
            .as_object()
            .ok_or(BAD)?
            .keys()
            .all(|k| allowed.contains(&k.as_str()))
        {
            return Err(BAD);
        }
        Ok(())
    }

    fn attrs(kind: &str, v: &Value) -> Result<()> {
        let Some(a) = v.get("attrs") else {
            return if kind == "heading" { Err(BAD) } else { Ok(()) };
        };
        match kind {
            "heading" => {
                keys(a, &["level"])?;
                if !matches!(a["level"].as_u64(), Some(1..=3)) {
                    return Err(BAD);
                }
            }
            "orderedList" => {
                keys(a, &["start", "type"])?;
                if a.get("start").is_some() && !matches!(a["start"].as_u64(), Some(1..=1_000_000)) {
                    return Err(BAD);
                }
                if !a["type"].is_null()
                    && !matches!(a["type"].as_str(), Some("1" | "a" | "A" | "i" | "I"))
                    && a["type"].as_u64() != Some(1)
                {
                    return Err(BAD);
                }
            }
            "codeBlock" => {
                keys(a, &["language"])?;
                if !a["language"].is_null() {
                    let s = a["language"].as_str().ok_or(BAD)?;
                    if s.len() > 30
                        || !s
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
                    {
                        return Err(BAD);
                    }
                }
            }
            _ => keys(a, &[])?,
        }
        Ok(())
    }

    fn link(a: &Value) -> Result<()> {
        keys(a, &["href", "target", "rel", "class"])?;
        let href = a["href"].as_str().ok_or(BAD)?;
        let lower = href.to_ascii_lowercase();
        let allowed = lower.starts_with("https://")
            || lower.starts_with("http://")
            || lower.starts_with("mailto:")
            || (href.starts_with('/') && !href.starts_with("//"));
        if !allowed
            || href.chars().count() > 2000
            || href.trim_matches(' ') != href
            || href.contains('\\')
            || href.chars().any(char::is_control)
            || !a["class"].is_null()
            || (!a["target"].is_null() && !matches!(a["target"].as_str(), Some("_blank" | "_self")))
            || (!a["rel"].is_null()
                && !matches!(
                    a["rel"].as_str(),
                    Some("noopener noreferrer nofollow" | "noopener noreferrer")
                ))
        {
            return Err(BAD);
        }
        Ok(())
    }

    fn marks(kind: &str, v: &Value) -> Result<()> {
        let Some(marks) = v.get("marks") else {
            return Ok(());
        };
        let marks = marks.as_array().ok_or(BAD)?;
        if marks.len() > 6 || (kind != "text" && !marks.is_empty()) {
            return Err(BAD);
        }
        for mark in marks {
            keys(mark, &["type", "attrs"])?;
            match mark["type"].as_str().ok_or(BAD)? {
                "link" => link(&mark["attrs"])?,
                "bold" | "italic" | "underline" | "strike" | "code" => {
                    if let Some(a) = mark.get("attrs") {
                        keys(a, &[])?
                    }
                }
                _ => return Err(BAD),
            }
        }
        Ok(())
    }

    fn allowed(parent: &str, child: &str) -> bool {
        match parent {
            "doc" | "blockquote" | "listItem" => matches!(
                child,
                "paragraph"
                    | "heading"
                    | "bulletList"
                    | "orderedList"
                    | "blockquote"
                    | "codeBlock"
                    | "horizontalRule"
            ),
            "paragraph" | "heading" => matches!(child, "text" | "hardBreak"),
            "codeBlock" => child == "text",
            "bulletList" | "orderedList" => child == "listItem",
            _ => false,
        }
    }

    #[derive(Default)]
    struct Tree {
        nodes: usize,
        chars: usize,
        text: String,
    }
    impl Tree {
        fn push(&mut self, s: &str) -> Result<()> {
            self.chars += s.chars().count();
            if self.chars > 40_000 {
                return Err(BAD);
            }
            self.text.push_str(s);
            Ok(())
        }
        fn visit(&mut self, v: &Value, depth: usize) -> Result<()> {
            self.nodes += 1;
            if depth > 16 || self.nodes > 1500 {
                return Err(BAD);
            }
            keys(v, &["type", "attrs", "marks", "content", "text"])?;
            let kind = v["type"].as_str().ok_or(BAD)?;
            if (depth == 0) != (kind == "doc") {
                return Err(BAD);
            }
            attrs(kind, v)?;
            marks(kind, v)?;
            if kind == "text" {
                if v.get("content").is_some() {
                    return Err(BAD);
                }
                return self.push(v["text"].as_str().ok_or(BAD)?);
            }
            if v.get("text").is_some() {
                return Err(BAD);
            }
            if let Some(items) = v.get("content") {
                for (i, child) in items.as_array().ok_or(BAD)?.iter().enumerate() {
                    let child_kind = child["type"].as_str().ok_or(BAD)?;
                    if !allowed(kind, child_kind)
                        || (kind == "listItem" && i == 0 && child_kind != "paragraph")
                    {
                        return Err(BAD);
                    }
                    self.visit(child, depth + 1)?;
                    if matches!(
                        kind,
                        "doc" | "blockquote" | "listItem" | "bulletList" | "orderedList"
                    ) {
                        self.push("\n")?
                    }
                }
            }
            if matches!(kind, "hardBreak" | "horizontalRule") {
                self.push("\n")?
            }
            Ok(())
        }
    }
}
pub(crate) mod posts;
pub use posts::{forum_creation_hooks, forum_edit_hooks};
pub(crate) mod read;
pub(crate) mod reports;
pub(crate) mod threads;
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
