use super::*;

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

fn rows(values: Vec<String>) -> Result<Value> {
    values
        .into_iter()
        .map(|s| serde_json::from_str::<Value>(&s).map_err(|_| INVALID))
        .collect::<Result<Vec<_>>>()
        .map(Value::Array)
}

pub(super) async fn list(db: &mut PgConnection, input: List) -> Result<Value> {
    let category = input.p_category_id.as_deref().map(id).transpose()?;
    let search = input.p_search.unwrap_or_default();
    if search.contains('\0') {
        return Err(BAD);
    }
    let mut result=rows(sqlx::query_scalar(r#"select row_to_json(t)::text from private.forum_thread_facts t
 where ($1 or not t.archived) and ($2::text is null or t.category_id=$2::text::uuid)
 and ($3::text='' or strpos(lower(t.title),lower($3))>0 or exists(
 select from private.forum_entries p where p.thread_id=t.id and p.deleted_at is null and strpos(lower(p.content_text),lower($3))>0))
 order by t.pinned desc,t.updated_at desc,t.id limit 200"#)
 .bind(input.p_include_archived.unwrap_or(false)).bind(category).bind(search).fetch_all(&mut *db).await?)?;
    attach_counts(db, result.as_array_mut().ok_or(INVALID)?).await?;
    Ok(result)
}

pub(super) async fn thread(db: &mut PgConnection, input: Key) -> Result<Value> {
    let key = id(&input.p_id)?;
    let (source, version): (String, i32) = sqlx::query_as(
        "select row_to_json(t)::text,v.metadata_version from private.forum_thread_facts t
        join private.forum_visible v using(id) where t.id=$1::text::uuid",
    )
    .bind(key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let mut item: Value = serde_json::from_str(&source).map_err(|_| INVALID)?;
    attach_counts(db, std::slice::from_mut(&mut item)).await?;
    item["metadata_version"] = json!(version);
    Ok(item)
}

pub(super) async fn posts(db: &mut PgConnection, input: Thread) -> Result<Value> {
    let key = id(&input.p_thread_id)?;
    readable(db, &key).await?;
    rows(sqlx::query_scalar(r#"select row_to_json(p)::text from (
 select id,thread_id,author_id,author_name,content,created_at,edited_at,deleted_at,version from private.forum_entries
 where thread_id=$1::text::uuid) p order by p.created_at,p.id limit 500"#)
 .bind(key).fetch_all(db).await?)
}

pub(super) async fn reports(db: &mut PgConnection, _: Empty) -> Result<Value> {
    rows(sqlx::query_scalar(r#"select row_to_json(r)::text from private.forum_cases r
 order by (r.status='open') desc,case when r.status='open' then r.created_at end,r.created_at desc,r.id limit 200"#).fetch_all(db).await?)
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
