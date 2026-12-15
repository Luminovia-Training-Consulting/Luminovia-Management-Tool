use super::*;
use crate::invoice_repository::records::instant;
use sqlx::postgres::PgRow;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct List {
    p_search: Option<String>,
    p_category_id: Option<String>,
    p_include_archived: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Empty {}

// Only project public response fields. The search text and moderation context
// must stay in their respective access-controlled views.
macro_rules! thread_rows {
    ($extra:literal,$filter:literal) => {
        concat!(
            "select t.id::text,t.title,t.category_id::text,t.category_label_de,t.category_label_en,
                    t.owner_id::text,t.owner_name,t.locked,t.pinned,t.archived,t.accepted_post_id::text,
                    t.subscribed,t.created_at::text,t.updated_at::text",
            $extra,
            " from private.forum_thread_facts t ",
            $filter
        )
    };
}

fn thread_item(r: &PgRow) -> Result<Value> {
    Ok(json!({
        "id":r.try_get::<&str,_>("id")?,
        "title":r.try_get::<&str,_>("title")?,
        "category_id":r.try_get::<&str,_>("category_id")?,
        "category_label_de":r.try_get::<&str,_>("category_label_de")?,
        "category_label_en":r.try_get::<&str,_>("category_label_en")?,
        "owner_id":r.try_get::<&str,_>("owner_id")?,
        "owner_name":r.try_get::<Option<&str>,_>("owner_name")?,
        "locked":r.try_get::<bool,_>("locked")?,
        "pinned":r.try_get::<bool,_>("pinned")?,
        "archived":r.try_get::<bool,_>("archived")?,
        "accepted_post_id":r.try_get::<Option<&str>,_>("accepted_post_id")?,
        "subscribed":r.try_get::<bool,_>("subscribed")?,
        "created_at":instant(r.try_get("created_at")?)?,
        "updated_at":instant(r.try_get("updated_at")?)?,
    }))
}

pub(super) async fn list(db: &mut PgConnection, input: List) -> Result<Value> {
    let category = input.p_category_id.as_deref().map(id).transpose()?;
    let search = input.p_search.unwrap_or_default();
    if search.contains('\0') {
        return Err(BAD);
    }
    let search = crate::invoice_repository::text_case::Case::term(db, &search).await?;
    let page = sqlx::query(thread_rows!(
        "",
        "where ($1 or not t.archived) and ($2::text is null or t.category_id=$2::text::uuid)
         and ($3::text='' or strpos(lower(t.title),$3)>0 or exists(
             select from private.forum_entries p where p.thread_id=t.id and p.deleted_at is null
             and strpos(lower(p.content_text),$3)>0))
         order by t.pinned desc,t.updated_at desc,t.id limit 200"
    ))
    .bind(input.p_include_archived.unwrap_or(false))
    .bind(category)
    .bind(search)
    .fetch_all(&mut *db)
    .await?;
    let mut result = page.iter().map(thread_item).collect::<Result<Vec<_>>>()?;
    attach_counts(db, &mut result).await?;
    Ok(Value::Array(result))
}

pub(super) async fn thread(db: &mut PgConnection, input: Key) -> Result<Value> {
    let key = id(&input.p_id)?;
    let row = sqlx::query(thread_rows!(
        ",v.metadata_version",
        "join private.forum_visible v using(id) where t.id=$1::text::uuid"
    ))
    .bind(key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let mut item = thread_item(&row)?;
    attach_counts(db, std::slice::from_mut(&mut item)).await?;
    item["metadata_version"] = json!(row.try_get::<i32, _>("metadata_version")?);
    Ok(item)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Quote {
    p_thread_id: String,
    p_post_id: String,
}

/// Resolve the current post through the actor's thread grant. Never send
/// attachments, editor metadata or the content of withdrawn replies.
pub(super) async fn quote(db: &mut PgConnection, input: Quote) -> Result<Value> {
    let source = sqlx::query_scalar::<_, String>(
        "select content::text from private.forum_entries
         where thread_id=$1::text::uuid and id=$2::text::uuid and deleted_at is null",
    )
    .bind(id(&input.p_thread_id)?)
    .bind(id(&input.p_post_id)?)
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    let content = serde_json::from_str(&source).map_err(|_| INVALID)?;
    Ok(json!(document::plain(&content)?.trim()))
}

pub(super) async fn posts(db: &mut PgConnection, input: Thread) -> Result<Value> {
    let key = id(&input.p_thread_id)?;
    readable(db, &key).await?;
    let rows = sqlx::query(
        "select p.id::text,p.thread_id::text,p.author_id::text,p.author_name,p.content::text,
                p.created_at::text,p.edited_at::text,p.deleted_at::text,p.version
         from private.forum_entries p where p.thread_id=$1::text::uuid
         order by p.created_at,p.id limit 500",
    )
    .bind(key)
    .fetch_all(db)
    .await?;
    let mut posts = Vec::with_capacity(rows.len());
    for r in rows {
        let content: Value = serde_json::from_str(r.try_get("content")?).map_err(|_| INVALID)?;
        posts.push(json!({
            "id":r.try_get::<&str,_>("id")?,
            "thread_id":r.try_get::<&str,_>("thread_id")?,
            "author_id":r.try_get::<&str,_>("author_id")?,
            "author_name":r.try_get::<Option<&str>,_>("author_name")?,
            "content":content,
            "created_at":instant(r.try_get("created_at")?)?,
            "edited_at":r.try_get::<Option<&str>,_>("edited_at")?.map(instant).transpose()?,
            "deleted_at":r.try_get::<Option<&str>,_>("deleted_at")?.map(instant).transpose()?,
            "version":r.try_get::<i32,_>("version")?,
        }));
    }
    Ok(Value::Array(posts))
}

macro_rules! report_rows {
    ($filter:literal) => {
        concat!(
            "select r.id::text,r.post_id::text,r.thread_id::text,r.reason,r.status,
                    r.reporter_name,r.created_at::text from private.forum_cases r where ",
            $filter,
            " limit $1"
        )
    };
}

pub(super) async fn reports(db: &mut PgConnection, _: Empty) -> Result<Value> {
    // Read the oldest open reports first. Only fill remaining space with
    // recent resolutions, in the same actor-bound read snapshot.
    const CAP: usize = 200;
    let mut items = Vec::new();
    for query in [
        report_rows!("r.status='open' order by r.created_at,r.id"),
        report_rows!("r.status<>'open' order by r.created_at desc,r.id"),
    ] {
        if items.len() == CAP {
            break;
        }
        for r in sqlx::query(query)
            .bind((CAP - items.len()) as i64)
            .fetch_all(&mut *db)
            .await?
        {
            items.push(json!({
                "id":r.try_get::<&str,_>("id")?,
                "post_id":r.try_get::<&str,_>("post_id")?,
                "thread_id":r.try_get::<&str,_>("thread_id")?,
                "reason":r.try_get::<&str,_>("reason")?,
                "status":r.try_get::<&str,_>("status")?,
                "reporter_name":r.try_get::<Option<&str>,_>("reporter_name")?,
                "created_at":instant(r.try_get("created_at")?)?,
            }));
        }
    }
    Ok(Value::Array(items))
}

// Batch exactly the visible thread page, keeping the caller's pinned and
// update order. Deleted posts consume capacity but do not appear in totals.
async fn attach_counts(db: &mut PgConnection, threads: &mut [Value]) -> Result<()> {
    if threads.is_empty() {
        return Ok(());
    }
    let keys = threads
        .iter()
        .map(|t| t["id"].as_str().map(str::to_owned).ok_or(INVALID))
        .collect::<Result<Vec<_>>>()?;
    let mut totals = std::collections::HashMap::<String, i64>::new();
    let mut facts=sqlx::query_scalar::<_,String>(
 "select thread_id::text from private.forum_live_post_facts where thread_id=any($1::text[]::uuid[])")
 .bind(&keys).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| facts.as_mut().poll_next(cx)).await {
        *totals.entry(row?).or_default() += 1;
    }
    for (item, key) in threads.iter_mut().zip(keys.iter()) {
        item["post_count"] = json!(totals.get(key).copied().unwrap_or_default());
    }
    Ok(())
}
