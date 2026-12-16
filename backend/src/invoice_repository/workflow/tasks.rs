use super::{BAD, DENIED, INVALID, Result, STALE, context, id, lock, save_task};
use crate::invoice_repository::{
    records::instant,
    work::{ONE_TASK, task_json},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct State {
    p_task_id: Option<String>,
    p_state: Option<String>,
    p_version: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Bulk {
    p_items: Value,
    p_state: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchItem {
    id: String,
    version: Value,
}

async fn visible(db: &mut PgConnection, key: &str) -> Result<Option<Value>> {
    sqlx::query(ONE_TASK)
        .bind(key)
        .fetch_optional(db)
        .await?
        .map(task_json)
        .transpose()
}

pub(super) async fn detail(db: &mut PgConnection, input: Key) -> Result<Value> {
    lock(db, crate::invoice_repository::row_dao::workflow_actor()).await?;
    let key = id(input.p_id.as_deref().ok_or(BAD)?)?;
    Ok(visible(db, &key).await?.unwrap_or(Value::Null))
}

pub(super) async fn history(db: &mut PgConnection, input: Key) -> Result<Value> {
    let key = id(input.p_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.workflow_task", &key).await?;
    lock(
        db,
        crate::invoice_repository::row_dao::workflow_task_scope(),
    )
    .await?;
    let rows = sqlx::query(
        "select h.id,h.created_at::text,h.before_state::text,h.after_state::text
        from private.workflow_history h order by h.id desc limit 100",
    )
    .fetch_all(db)
    .await?;
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let json_value = |field| -> Result<Value> {
            let raw: Option<&str> = row.try_get(field)?;
            raw.map(|value| serde_json::from_str(value).map_err(|_| INVALID))
                .transpose()
                .map(|value| value.unwrap_or(Value::Null))
        };
        result.push(json!({
            "id":row.try_get::<i64,_>("id")?,
            "at":instant(row.try_get("created_at")?)?,
            "before":json_value("before_state")?,
            "after":json_value("after_state")?,
        }));
    }
    Ok(Value::Array(result))
}

async fn related(db: &mut PgConnection, task: &Value, closeout: bool) -> Result<Value> {
    let row = sqlx::query("select run_id::text,can_update from private.workflow_task_scope")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    let mut result = json!({
        "course_run_id":row.try_get::<&str,_>("run_id")?,
        "title":task["title"],"due_at":task["due_at"],"time_zone":task["time_zone"],
        "state":task["state"],"version":task["version"],"can_update":row.try_get::<bool,_>("can_update")?,
    });
    if !closeout {
        result["description"] = task["description"].clone();
    }
    Ok(result)
}

async fn closeout_locks(db: &mut PgConnection) -> Result<()> {
    lock(
        db,
        crate::invoice_repository::row_dao::workflow_closeout_profile(),
    )
    .await?;
    lock(
        db,
        crate::invoice_repository::row_dao::workflow_closeout_run(),
    )
    .await?;
    lock(
        db,
        crate::invoice_repository::row_dao::workflow_closeout_platform(),
    )
    .await?;
    lock(
        db,
        crate::invoice_repository::row_dao::workflow_closeout_company(),
    )
    .await?;
    lock(
        db,
        crate::invoice_repository::row_dao::workflow_closeout_premium(),
    )
    .await
}

async fn locked_task(db: &mut PgConnection, key: &str) -> Result<Value> {
    lock(
        db,
        crate::invoice_repository::row_dao::workflow_update_task(),
    )
    .await?;
    visible(db, key).await?.ok_or(DENIED)
}

fn payload(task: &Value, desired: &str) -> Value {
    json!({
        "title":task["title"],"description":task["description"],"scope":task["scope"],
        "state":desired,"due_at":task["due_at"],"time_zone":task["time_zone"],
        "source_message_id":task["source_message_id"],"assignee_id":task["assignee_id"],
    })
}

pub(super) async fn closeout(db: &mut PgConnection, input: State) -> Result<Value> {
    state(db, input, true).await
}

pub(super) async fn escalation(db: &mut PgConnection, input: State) -> Result<Value> {
    state(db, input, false).await
}

async fn state(db: &mut PgConnection, input: State, closeout: bool) -> Result<Value> {
    let key = id(input.p_task_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.workflow_task", &key).await?;
    if closeout {
        closeout_locks(db).await?;
    }
    lock(
        db,
        crate::invoice_repository::row_dao::workflow_task_scope_can_update(),
    )
    .await?;
    let desired = input
        .p_state
        .as_deref()
        .filter(|s| matches!(*s, "open" | "doing" | "done"))
        .ok_or(BAD)?;
    let requested = input.p_version.ok_or(if closeout { STALE } else { BAD })?;
    if !closeout && requested < 1 {
        return Err(BAD);
    }
    let current = locked_task(db, &key).await?;
    let version = current["version"].as_i64().ok_or(INVALID)?;
    if current["state"] == desired
        && (version == i64::from(requested) || version == i64::from(requested) + 1)
    {
        return related(db, &current, closeout).await;
    }
    let parent = if closeout {
        "/rpc/set_course_closeout_followup_state"
    } else {
        "/rpc/set_training_escalation_state"
    };
    let result = save_task(
        db,
        json!({
            "p_id":key,"p_payload":payload(&current,desired),"p_expected_version":requested,
        }),
        parent,
    )
    .await?;
    related(db, &result, closeout).await
}

fn batch_version(value: &Value) -> Result<i32> {
    if value.is_null() {
        return Err(STALE);
    }
    let number = if let Some(source) = value.as_str() {
        source.trim().parse::<i32>().ok()
    } else {
        value.as_i64().and_then(|v| i32::try_from(v).ok())
    };
    number.ok_or(BAD)
}

pub(super) async fn bulk(db: &mut PgConnection, input: Bulk) -> Result<Value> {
    lock(db, crate::invoice_repository::row_dao::workflow_actor()).await?;
    let desired = input
        .p_state
        .as_deref()
        .filter(|s| matches!(*s, "open" | "doing" | "done" | "cancelled"))
        .ok_or(BAD)?;
    let entries = input
        .p_items
        .as_array()
        .filter(|v| (1..=50).contains(&v.len()))
        .ok_or(BAD)?;
    let mut items = Vec::with_capacity(entries.len());
    for raw in entries {
        let item: BatchItem = serde_json::from_value(raw.clone()).map_err(|_| BAD)?;
        items.push((id(&item.id)?, batch_version(&item.version)?));
    }
    items.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    if items.windows(2).any(|p| p[0].0 == p[1].0) {
        return Err(BAD);
    }
    for (key, version) in &items {
        context(db, "luminovia.workflow_task", key).await?;
        let current = locked_task(db, key).await?;
        save_task(
            db,
            json!({
                "p_id":key,"p_payload":payload(&current,desired),"p_expected_version":version,
            }),
            "/rpc/bulk_work_task_state",
        )
        .await?;
    }
    Ok(json!(items.len()))
}
