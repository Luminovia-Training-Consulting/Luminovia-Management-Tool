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

use sqlx::postgres::PgRow;

fn content(row: &PgRow) -> Result<Value> {
    Ok(json!({
        "id":row.try_get::<&str,_>("id")?,
        "announcement_id":row.try_get::<&str,_>("announcement_id")?,
        "revision":row.try_get::<i32,_>("revision")?,
        "title_de":row.try_get::<&str,_>("title_de")?,
        "title_en":row.try_get::<&str,_>("title_en")?,
        "body_de":row.try_get::<&str,_>("body_de")?,
        "body_en":row.try_get::<&str,_>("body_en")?,
        "important":row.try_get::<bool,_>("important")?,
        "starts_at":instant(row.try_get("starts_at")?)?,
        "ends_at":instant(row.try_get("ends_at")?)?,
        "time_zone":row.try_get::<&str,_>("time_zone")?,
    }))
}
fn notice(row: &PgRow) -> Result<Value> {
    let mut item = content(row)?;
    item["published_at"] = json!(instant(row.try_get("published_at")?)?);
    item["acknowledged_at"] = json!(rows::at(row, "acknowledged_at")?);
    Ok(item)
}

// Use the same audience-limited projection for a list and a direct link.
// Authors and targeting roles are only available to the admin view.
macro_rules! notices {
    ($tail:literal) => {
        concat!("select id::text,announcement_id::text,revision,title_de,title_en,body_de,body_en,important,
                 starts_at::text,ends_at::text,time_zone,published_at::text,acknowledged_at::text
                 from private.assist_notices v where ", $tail)
    };
}

pub(super) async fn list(db: &mut PgConnection, p: List) -> Result<Value> {
    actor(db).await?;
    search(&p.p_search, 160)?;
    let cursor = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 50)?;
    let mut pager = rows::Page::new(db, cursor, "published_at", &p.p_search).await?;
    loop {
        let batch = sqlx::query(notices!(
            "(not $1 or acknowledged_at is null)
             and ($2::text is null or (v.published_at,v.id)<($2::text::timestamptz,$3::text::uuid))
             order by v.published_at desc,v.id desc limit $4"
        ))
        .bind(p.p_unacknowledged)
        .bind(&pager.cursor.at)
        .bind(&pager.cursor.key)
        .bind(pager.batch())
        .fetch_all(&mut *db)
        .await?;
        if pager.complete(
            batch,
            &["title_de", "title_en", "body_de", "body_en"],
            notice,
        )? {
            break;
        }
    }
    let mut result = pager.finish();
    let now: String = sqlx::query_scalar("select now()::text")
        .fetch_one(db)
        .await?;
    result["as_of"] = json!(instant(&now)?);
    Ok(result)
}
pub(super) async fn one(db: &mut PgConnection, p: Revision) -> Result<Value> {
    let row = sqlx::query(notices!("v.id=$1::text::uuid"))
        .bind(id(&p.p_revision_id)?)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    notice(&row)
}
pub(super) async fn acknowledge(db: &mut PgConnection, p: Revision) -> Result<Value> {
    let key = id(&p.p_revision_id)?;
    let action_at = jiff::Timestamp::now().to_string();
    lock(db).await?;
    sqlx::query("select published_revision_id from private.assist_ack_current where published_revision_id=$1::text::uuid for share").bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    sqlx::query("insert into private.assist_ack_receipts(user_id,revision_id) values(auth.uid(),$1::text::uuid) on conflict do nothing").bind(&key).execute(&mut *db).await?;
    let at:String=sqlx::query_scalar("select acknowledged_at::text from private.assist_ack_receipts where revision_id=$1::text::uuid").bind(&key).fetch_one(&mut *db).await?;
    sqlx::query("update private.assist_ack_messages set read_at=$2::text::timestamptz where resource_id=$1::text::uuid and read_at is null").bind(&key).bind(action_at).execute(db).await?;
    Ok(json!(instant(&at)?))
}
pub(super) async fn admin(db: &mut PgConnection, p: Key) -> Result<Value> {
    record(db, &id(&p.p_id)?).await
}
pub(super) async fn record(db: &mut PgConnection, key: &str) -> Result<Value> {
    let records=sqlx::query(
        "select a.version,a.archived_at::text,a.updated_at::text,a.draft_revision_id::text,
         r.id::text,r.announcement_id::text,r.revision,r.title_de,r.title_en,r.body_de,r.body_en,
         r.important,r.starts_at::text,r.ends_at::text,r.time_zone,r.audience_roles,r.created_by::text,
         r.created_at::text,p.published_at::text
         from private.assist_admin a
         left join private.assist_revisions r on r.announcement_id=a.id and r.id in (a.draft_revision_id,a.published_revision_id)
         left join private.assist_publications p on p.revision_id=r.id and p.revision_id=a.published_revision_id
         where a.id=$1::text::uuid"
    ).bind(key).fetch_all(db).await?;
    let row = records.first().ok_or(DENIED)?;
    let mut result = json!({
        "id":key,
        "version":row.try_get::<i32,_>("version")?,
        "archived_at":rows::at(row,"archived_at")?,
        "updated_at":instant(row.try_get("updated_at")?)?,
        "draft":null,
        "published":null
    });
    for row in records {
        let Some(revision) = row.try_get::<Option<&str>, _>("id")? else {
            continue;
        };
        let mut entry = content(&row)?;
        entry["audience_roles"] = json!(row.try_get::<Vec<String>, _>("audience_roles")?);
        entry["created_by"] = json!(row.try_get::<&str, _>("created_by")?);
        entry["created_at"] = json!(instant(row.try_get("created_at")?)?);
        // Immediately after publishing both references can point to one
        // revision. Only the publication carries the publication time.
        if row.try_get::<Option<&str>, _>("draft_revision_id")? == Some(revision) {
            result["draft"] = entry.clone();
        }
        if let Some(at) = rows::at(&row, "published_at")? {
            entry["published_at"] = json!(at);
            result["published"] = entry;
        }
    }
    Ok(result)
}

fn admin_summary(row: &PgRow) -> Result<Value> {
    let archived = rows::at(row, "archived_at")?;
    let published = row.try_get::<Option<&str>, _>("published_revision_id")?;
    let draft = row.try_get::<&str, _>("draft_revision_id")?;
    let state = if archived.is_some() {
        "archived"
    } else if published.is_none() {
        "draft"
    } else {
        "published"
    };
    Ok(json!({
        "id":row.try_get::<&str,_>("id")?,
        "version":row.try_get::<i32,_>("version")?,
        "archived_at":archived,
        "updated_at":instant(row.try_get("updated_at")?)?,
        "draft_revision_id":draft,
        "published_revision_id":published,
        "title_de":row.try_get::<&str,_>("title_de")?,
        "title_en":row.try_get::<&str,_>("title_en")?,
        "has_draft":Some(draft) != published,
        "state":state
    }))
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
    let mut pager = rows::Page::new(db, cursor, "updated_at", &p.p_search).await?;
    let sql = rows::projection!(
        pager,
        "a.id::text,a.version,a.archived_at::text,a.updated_at::text,a.draft_revision_id::text,a.published_revision_id::text,d.title_de,d.title_en",
        "d.body_de,d.body_en,r.title_de as public_title_de,r.title_en as public_title_en,r.body_de as public_body_de,r.body_en as public_body_en",
        "from private.assist_admin a join private.assist_revisions d on d.id=a.draft_revision_id and d.announcement_id=a.id
         left join private.assist_revisions r on r.id=a.published_revision_id and r.announcement_id=a.id
         where ($1::bool is null or (a.archived_at is not null)=$1) and ($2::bool is null or (a.published_revision_id is not null)=$2)
         and ($3::text is null or (a.updated_at,a.id)<($3::text::timestamptz,$4::text::uuid))
         order by a.updated_at desc,a.id desc limit $5"
    );
    loop {
        let batch = sqlx::query(sql)
            .bind(archived)
            .bind(published)
            .bind(&pager.cursor.at)
            .bind(&pager.cursor.key)
            .bind(pager.batch())
            .fetch_all(&mut *db)
            .await?;
        if pager.complete(
            batch,
            &[
                "title_de",
                "title_en",
                "body_de",
                "body_en",
                "public_title_de",
                "public_title_en",
                "public_body_de",
                "public_body_en",
            ],
            admin_summary,
        )? {
            return Ok(pager.finish());
        }
    }
}
