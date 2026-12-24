//! Only a current publication within its audience and window is visible to an end user.
use super::*;
mod ack_dao;
mod dao;
fn twenty() -> i64 {
    20
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AnnouncementsListInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct List {
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_unacknowledged: bool,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_at: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_id: Option<String>,
    #[serde(default = "twenty")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i64>", optional))]
    p_limit: i64,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AdminAnnouncementsListInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct AdminList {
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_state: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_at: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_id: Option<String>,
    #[serde(default = "twenty")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i64>", optional))]
    p_limit: i64,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AnnouncementRevisionInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Revision {
    p_revision_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AdminAnnouncementKeyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Key {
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

pub(super) async fn list(db: &mut PgConnection, p: List) -> Result<Value> {
    actor(db).await?;
    search(&p.p_search, 160)?;
    let cursor = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 50)?;
    let mut pager = rows::Page::new(db, cursor, "published_at", &p.p_search).await?;
    loop {
        let batch = dao::notices(db, &pager, p.p_unacknowledged).await?;
        if pager.complete(
            batch,
            &["title_de", "title_en", "body_de", "body_en"],
            notice,
        )? {
            break;
        }
    }
    let mut result = pager.finish();
    result["as_of"] = json!(jiff::Timestamp::now().to_string());
    Ok(result)
}
pub(super) async fn one(db: &mut PgConnection, p: Revision) -> Result<Value> {
    let row = dao::one(db, &id(&p.p_revision_id)?).await?.ok_or(DENIED)?;
    notice(&row)
}
pub(super) async fn acknowledge(db: &mut PgConnection, p: Revision) -> Result<Value> {
    let key = id(&p.p_revision_id)?;
    let action_at = jiff::Timestamp::now().to_string();
    lock(db).await?;
    crate::invoice_repository::row_dao::assist_ack_current(&key)
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    ack_dao::insert(&mut *db, &key).await?;
    let at = ack_dao::timestamp(&mut *db, &key).await?;
    ack_dao::mark_read(db, &key, &action_at).await?;
    Ok(json!(instant(&at)?))
}
pub(super) async fn admin(db: &mut PgConnection, p: Key) -> Result<Value> {
    record(db, &id(&p.p_id)?).await
}
pub(super) async fn record(db: &mut PgConnection, key: &str) -> Result<Value> {
    let records = dao::record(db, key).await?;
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
    loop {
        let batch = dao::admin_list(db, &pager, archived, published).await?;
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
