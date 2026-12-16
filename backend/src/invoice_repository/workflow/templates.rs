use super::{BAD, DENIED, INVALID, ReadError, Result, STALE, advisory, context, id, save_task};
use crate::invoice_repository::period::utc;
use crate::invoice_repository::write_limits::Capacity;
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod dao;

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
    let can_share = dao::can_share(db).await?.ok_or(DENIED)?;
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
    let (key, next) = if let Some(key) = input.p_id {
        let key = id(&key)?;
        context(db, "luminovia.workflow_template", &key).await?;
        let current = dao::current(db).await?.ok_or(DENIED)?;
        if current.try_get::<bool, _>("shared")? && !can_share {
            return Err(DENIED);
        }
        let version: i32 = current.try_get("version")?;
        if input.p_expected_version != Some(version) {
            return Err(STALE);
        }
        let next = version.checked_add(1).ok_or(STALE)?;
        (key, Some(next))
    } else {
        if input.p_expected_version != Some(0) {
            return Err(STALE);
        }
        advisory(db, "work-template:").await?;
        if Capacity::WorkflowTemplates.full(db).await? {
            return Err(ReadError::TooLarge);
        }
        let key: String = crate::invoice_repository::request_keys::fresh()?;
        context(db, "luminovia.workflow_template", &key).await?;
        (key, None)
    };
    let value = crate::invoice_repository::workflow_activity_dao::Template {
        title: title.to_owned(),
        shared: template.shared,
        archived: template.archived,
        items,
    };
    let (key, version) =
        crate::invoice_repository::workflow_activity_dao::save(db, &key, value, next).await?;
    Ok(json!({"id":key,"version":version}))
}

pub(super) async fn apply(db: &mut PgConnection, input: Apply) -> Result<Value> {
    let (actor, zone) = dao::actor(db).await?.ok_or(DENIED)?;
    let client = id(input.p_client_id.as_deref().ok_or(DENIED)?)?;
    let key = input.p_id.as_deref().map(id).transpose()?;
    context(db, "luminovia.workflow_template_request", &client).await?;
    advisory(db, "template-run:").await?;
    if let Some(prior) = dao::prior(db).await? {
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
    let template = dao::template(db).await?.ok_or(DENIED)?;
    let version: i32 = template.try_get("version")?;
    if input.p_expected_version != Some(version) {
        return Err(STALE);
    }
    let items: Vec<Item> = serde_json::from_str(template.try_get("items")?).map_err(|_| INVALID)?;
    if !(1..=30).contains(&items.len()) {
        return Err(INVALID);
    }
    let dates = Timestamp::now();
    let mut tasks = Vec::with_capacity(items.len());
    for item in items {
        let task_client = crate::invoice_repository::request_keys::fresh()?;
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
    dao::receipt(db, &client, &key, version, &tasks).await?;
    Ok(json!(tasks))
}
