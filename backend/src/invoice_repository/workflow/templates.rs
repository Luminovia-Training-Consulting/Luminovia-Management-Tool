use super::{BAD, DENIED, INVALID, ReadError, Result, STALE, advisory, context, id, save_task};
use crate::invoice_repository::period::{stamp, utc};
use jiff::SignedDuration;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_id: Option<String>,
    p_payload: Value,
    p_expected_version: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Apply {
    p_id: Option<String>,
    p_expected_version: Option<i32>,
    p_client_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Template {
    title: String,
    shared: bool,
    archived: bool,
    items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    title: String,
    days: u16,
}

fn acceptable_title(value: &str) -> bool {
    (1..=200).contains(&value.trim_matches(' ').chars().count()) && !value.contains('\0')
}

pub(super) async fn save(db: &mut PgConnection, input: Save) -> Result<Value> {
    let can_share: bool = sqlx::query_scalar("select jobs from private.workflow_actor")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let template: Template = serde_json::from_value(input.p_payload.clone()).map_err(|_| BAD)?;
    if !acceptable_title(&template.title)
        || !(1..=30).contains(&template.items.len())
        || template
            .items
            .iter()
            .any(|item| item.days > 365 || !acceptable_title(&item.title))
    {
        return Err(BAD);
    }
    if template.shared && !can_share {
        return Err(DENIED);
    }
    let title = template.title.trim_matches(' ');
    let items = input.p_payload["items"].to_string();
    let (key, version): (String, i32) = if let Some(key) = input.p_id {
        let key = id(&key)?;
        context(db, "luminovia.workflow_template", &key).await?;
        let current = sqlx::query(
            "select shared,version from private.workflow_template_write_row for update",
        )
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
        if current.try_get::<bool, _>("shared")? && !can_share {
            return Err(DENIED);
        }
        let version: i32 = current.try_get("version")?;
        if input.p_expected_version != Some(version) {
            return Err(STALE);
        }
        let next = version.checked_add(1).ok_or(STALE)?;
        sqlx::query_as("update private.workflow_template_write_row set title=$1,shared=$2,archived=$3,items=$4::text::jsonb,
            version=$5 returning id::text,version")
            .bind(title).bind(template.shared).bind(template.archived).bind(items).bind(next)
            .fetch_optional(db).await?.ok_or(STALE)?
    } else {
        if input.p_expected_version != Some(0) {
            return Err(STALE);
        }
        advisory(db, "work-template:").await?;
        if sqlx::query("select owned from private.workflow_owned_templates offset 99 limit 1")
            .fetch_optional(&mut *db)
            .await?
            .is_some()
        {
            return Err(ReadError::TooLarge);
        }
        let key: String = sqlx::query_scalar("select gen_random_uuid()::text")
            .fetch_one(&mut *db)
            .await?;
        context(db, "luminovia.workflow_template", &key).await?;
        sqlx::query_as("insert into private.workflow_template_write_row(id,creator_id,title,shared,archived,items)
            values($1::text::uuid,auth.uid(),$2,$3,$4,$5::text::jsonb) returning id::text,version")
            .bind(&key).bind(title).bind(template.shared).bind(template.archived).bind(items)
            .fetch_one(db).await?
    };
    Ok(json!({"id":key,"version":version}))
}

pub(super) async fn apply(db: &mut PgConnection, input: Apply) -> Result<Value> {
    let (actor, zone, at): (String, String, String) =
        sqlx::query_as("select id::text,time_zone,now()::text from private.workflow_actor")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let client = id(input.p_client_id.as_deref().ok_or(DENIED)?)?;
    let key = input.p_id.as_deref().map(id).transpose()?;
    context(db, "luminovia.workflow_template_request", &client).await?;
    advisory(db, "template-run:").await?;
    if let Some(prior) = sqlx::query(
        "select template_id::text,template_version,task_ids::text[]
        from private.workflow_template_apply_receipt",
    )
    .fetch_optional(&mut *db)
    .await?
    {
        let previous = prior.try_get::<&str, _>("template_id")?;
        if key.as_deref().is_some_and(|id| id != previous)
            || input.p_expected_version != Some(prior.try_get::<i32, _>("template_version")?)
        {
            return Err(BAD);
        }
        return Ok(json!(prior.try_get::<Vec<String>, _>("task_ids")?));
    }
    let key = key.ok_or(DENIED)?;
    context(db, "luminovia.workflow_template", &key).await?;
    let template = sqlx::query(
        "select version,items::text from private.workflow_template_apply_row for share",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let version: i32 = template.try_get("version")?;
    if input.p_expected_version != Some(version) {
        return Err(STALE);
    }
    let items: Vec<Item> = serde_json::from_str(template.try_get("items")?).map_err(|_| INVALID)?;
    if !(1..=30).contains(&items.len()) {
        return Err(INVALID);
    }
    let dates = stamp(&at)?;
    let clients: Vec<String> =
        sqlx::query_scalar("select gen_random_uuid()::text from generate_series(1,$1)")
            .bind(items.len() as i32)
            .fetch_all(&mut *db)
            .await?;
    let mut tasks = Vec::with_capacity(items.len());
    for (item, task_client) in items.into_iter().zip(clients) {
        let due = dates
            .checked_add(SignedDuration::from_secs(i64::from(item.days) * 86400))
            .map_err(|_| BAD)?;
        let task=save_task(db,json!({
            "p_id":null,
            "p_payload":{"title":item.title,"description":"","state":"open","due_at":utc(due),"time_zone":zone,
              "scope":"private","assignee_id":actor,"source_message_id":null},
            "p_expected_version":0,"p_client_id":task_client,
        }),"/rpc/apply_work_template").await?;
        tasks.push(task["id"].as_str().ok_or(INVALID)?.to_owned());
    }
    sqlx::query("insert into private.workflow_template_apply_receipt(user_id,client_id,template_id,template_version,task_ids)
        values(auth.uid(),$1::text::uuid,$2::text::uuid,$3,$4::text[]::uuid[])")
        .bind(&client).bind(&key).bind(version).bind(&tasks).execute(db).await?;
    Ok(json!(tasks))
}
