//! Only a current publication within its audience and window is visible to an end user.
use super::*;
fn twenty() -> i64 {
    20
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct List {
    #[serde(default)]
    p_search: String,
    #[serde(default)]
    p_unacknowledged: bool,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "twenty")]
    p_limit: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AdminList {
    #[serde(default)]
    p_search: String,
    #[serde(default)]
    p_state: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "twenty")]
    p_limit: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Revision {
    p_revision_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_id: String,
}

pub(super) async fn list(db: &mut PgConnection, p: List) -> Result<Value> {
    actor(db).await?;
    search(&p.p_search, 160)?;
    let cursor = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 50)?;
    let items:Vec<String>=sqlx::query_scalar("select to_jsonb(v)::text from private.assist_notices v
 where (not $1 or acknowledged_at is null) and strpos(lower(title_de||' '||title_en||' '||body_de||' '||body_en),lower($2))>0
 and ($3::text is null or (published_at,id)<($3::text::timestamptz,$4::text::uuid)) order by published_at desc,id desc limit $5")
 .bind(p.p_unacknowledged).bind(p.p_search).bind(cursor.at).bind(cursor.key).bind(cursor.limit+1).fetch_all(&mut *db).await?;
    let mut result = page(
        items.iter().map(|s| decode(s)).collect::<Result<_>>()?,
        cursor.limit,
        "published_at",
    );
    let now: String = sqlx::query_scalar("select now()::text")
        .fetch_one(db)
        .await?;
    result["as_of"] = json!(instant(&now)?);
    Ok(result)
}
pub(super) async fn one(db: &mut PgConnection, p: Revision) -> Result<Value> {
    let raw: String = sqlx::query_scalar(
        "select to_jsonb(v)::text from private.assist_notices v where id=$1::text::uuid",
    )
    .bind(id(&p.p_revision_id)?)
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    decode(&raw)
}
pub(super) async fn acknowledge(db: &mut PgConnection, p: Revision) -> Result<Value> {
    let key = id(&p.p_revision_id)?;
    lock(db).await?;
    sqlx::query("select published_revision_id from private.assist_ack_current where published_revision_id=$1::text::uuid for share").bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    sqlx::query("insert into private.assist_ack_receipts(user_id,revision_id) values(auth.uid(),$1::text::uuid) on conflict do nothing").bind(&key).execute(&mut *db).await?;
    let at:String=sqlx::query_scalar("select acknowledged_at::text from private.assist_ack_receipts where revision_id=$1::text::uuid").bind(&key).fetch_one(&mut *db).await?;
    sqlx::query("update private.assist_ack_messages set read_at=clock_timestamp() where resource_id=$1::text::uuid and read_at is null").bind(&key).execute(db).await?;
    Ok(json!(instant(&at)?))
}
pub(super) async fn admin(db: &mut PgConnection, p: Key) -> Result<Value> {
    record(db, &id(&p.p_id)?).await
}
pub(super) async fn record(db: &mut PgConnection, key: &str) -> Result<Value> {
    let row=sqlx::query("select a.id::text,a.version,a.archived_at::text,a.updated_at::text,to_jsonb(d)::text,to_jsonb(r)::text,p.published_at::text
 from private.assist_admin a left join private.assist_revisions d on d.id=a.draft_revision_id
 left join private.assist_publications p on p.revision_id=a.published_revision_id
 left join private.assist_revisions r on r.id=p.revision_id where a.id=$1::text::uuid")
 .bind(key).fetch_optional(db).await?.ok_or(DENIED)?;
    let draft = row.try_get::<Option<&str>, _>(4)?.map(decode).transpose()?;
    let mut published = row.try_get::<Option<&str>, _>(5)?.map(decode).transpose()?;
    if let Some(rev) = published.as_mut() {
        rev["published_at"] = json!(instant(row.try_get(6)?)?);
    }
    Ok(
        json!({"id":key,"version":row.try_get::<i32,_>(1)?,"archived_at":row.try_get::<Option<&str>,_>(2)?.map(instant).transpose()?,"updated_at":instant(row.try_get(3)?)?,"draft":draft,"published":published}),
    )
}
pub(super) async fn admin_list(db: &mut PgConnection, p: AdminList) -> Result<Value> {
    if !actor(db).await?.1 {
        return Err(DENIED);
    }
    search(&p.p_search, 160)?;
    let cursor = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 50)?;
    let (archived, published) = match p.p_state.as_str() {
        "" => (None, None),
        "draft" => (Some(false), Some(false)),
        "published" => (Some(false), Some(true)),
        "archived" => (Some(true), None),
        _ => return Err(BAD),
    };
    let rows:Vec<String>=sqlx::query_scalar("select to_jsonb(v)::text from (select a.id,a.version,a.archived_at,a.updated_at,a.draft_revision_id,a.published_revision_id,d.title_de,d.title_en
 from private.assist_admin a join private.assist_revisions d on d.id=a.draft_revision_id left join private.assist_revisions r on r.id=a.published_revision_id
 where ($1::bool is null or (a.archived_at is not null)=$1) and ($2::bool is null or (a.published_revision_id is not null)=$2)
 and strpos(lower(d.title_de||' '||d.title_en||' '||d.body_de||' '||d.body_en||' '||coalesce(r.title_de,'')||' '||coalesce(r.title_en,'')||' '||coalesce(r.body_de,'')||' '||coalesce(r.body_en,'')),lower($3))>0
 and ($4::text is null or (a.updated_at,a.id)<($4::text::timestamptz,$5::text::uuid)) order by a.updated_at desc,a.id desc limit $6) v order by v.updated_at desc,v.id desc")
 .bind(archived).bind(published).bind(p.p_search).bind(cursor.at).bind(cursor.key).bind(cursor.limit+1).fetch_all(db).await?;
    let mut items = Vec::new();
    for raw in rows {
        let mut entry = decode(&raw)?;
        entry["has_draft"] = json!(entry["draft_revision_id"] != entry["published_revision_id"]);
        entry["state"] = json!(if !entry["archived_at"].is_null() {
            "archived"
        } else if entry["published_revision_id"].is_null() {
            "draft"
        } else {
            "published"
        });
        items.push(entry)
    }
    Ok(page(items, cursor.limit, "updated_at"))
}
