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
    rows(sqlx::query_scalar(r#"select row_to_json(t)::text from private.forum_summary t
 where ($1 or not t.archived) and ($2::text is null or t.category_id=$2::text::uuid)
 and ($3::text='' or strpos(lower(t.title),lower($3))>0 or exists(
 select from private.forum_entries p where p.thread_id=t.id and p.deleted_at is null and strpos(lower(p.content_text),lower($3))>0))
 order by t.pinned desc,t.updated_at desc,t.id limit 200"#)
 .bind(input.p_include_archived.unwrap_or(false)).bind(category).bind(search).fetch_all(db).await?)
}

pub(super) async fn thread(db: &mut PgConnection, input: Key) -> Result<Value> {
    let key = id(&input.p_id)?;
    let (source, version): (String, i32) = sqlx::query_as(
        "select row_to_json(t)::text,v.metadata_version from private.forum_summary t
        join private.forum_visible v using(id) where t.id=$1::text::uuid",
    )
    .bind(key)
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    let mut item: Value = serde_json::from_str(&source).map_err(|_| INVALID)?;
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
