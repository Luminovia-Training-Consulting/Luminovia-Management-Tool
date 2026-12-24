//! Task transitions, workflow templates and author withdrawals.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use luminovia_domain::identifiers::parse_uuid_bytes;
use sqlx::PgConnection;

mod dao;
pub(crate) mod tasks {
    use super::{BAD, DENIED, INVALID, Result, STALE, context, id, lock, save_task};
    use crate::invoice_repository::{
        records::instant,
        work::{task, task_json},
    };
    use serde::Deserialize;
    use serde_json::{Value, json};
    use sqlx::PgConnection;

    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "WorkflowTaskIdInput"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Key {
        p_id: Option<String>,
    }

    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "CourseWorkflowTaskStateInput"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct State {
        p_task_id: Option<String>,
        p_state: Option<String>,
        p_version: Option<i32>,
    }

    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "BulkWorkTaskStateInput"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Bulk {
        #[cfg_attr(feature = "ts-bindings", ts(type = "JsonValue"))]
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
        task(db, key).await?.map(task_json).transpose()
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
        let rows = super::dao::history(db).await?;
        let mut result = Vec::with_capacity(rows.len());
        for (id, created_at, before, after) in rows {
            let json_value = |raw: Option<&str>| -> Result<Value> {
                raw.map(|value| serde_json::from_str(value).map_err(|_| INVALID))
                    .transpose()
                    .map(|value| value.unwrap_or(Value::Null))
            };
            result.push(json!({
                "id":id,
                "at":instant(&created_at)?,
                "before":json_value(before.as_deref())?,
                "after":json_value(after.as_deref())?,
            }));
        }
        Ok(Value::Array(result))
    }

    async fn related(db: &mut PgConnection, task: &Value, closeout: bool) -> Result<Value> {
        let (run_id, can_update) = super::dao::scope(db).await?;
        let mut result = json!({
            "course_run_id":run_id,
            "title":task["title"],"due_at":task["due_at"],"time_zone":task["time_zone"],
            "state":task["state"],"version":task["version"],"can_update":can_update,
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
}
mod templates;
mod withdrawal {
    use super::{DENIED, Result, STALE, context, id};
    use serde::Deserialize;
    use serde_json::Value;
    use sqlx::PgConnection;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    pub(super) struct Withdraw {
        p_comment_id: Option<String>,
        p_version: Option<i32>,
    }

    pub(super) async fn withdraw(db: &mut PgConnection, input: Withdraw) -> Result<Value> {
        let key = id(input.p_comment_id.as_deref().ok_or(DENIED)?)?;
        context(db, "luminovia.comment_id", &key).await?;
        let (body, version, withdrawn) = super::dao::lock_comment(db, &key).await?;
        if input.p_version != Some(version) {
            return Err(STALE);
        }
        if withdrawn {
            return Ok(Value::Null);
        }
        let next = version.checked_add(1).ok_or(STALE)?;
        let at = jiff::Timestamp::now().to_string();
        super::dao::withdraw(db, &key, body, version, next, at).await?;
        crate::invoice_repository::journal_dao::workflow_comment_audit(db, &key).await?;
        Ok(Value::Null)
    }
}
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const STALE: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
    WORKFLOW_ROUTES,WorkflowRequest,workflow;
    CloseoutState(tasks::State),"set_course_closeout_followup_state",true,tasks::closeout;
    EscalationState(tasks::State),"set_training_escalation_state",true,tasks::escalation;
    BulkState(tasks::Bulk),"bulk_work_task_state",true,tasks::bulk;
    TaskDetail(tasks::Key),"work_task_detail",false,tasks::detail;
    TaskHistory(tasks::Key),"work_task_history",false,tasks::history;
    SaveTemplate(templates::Save),"save_work_template",true,templates::save;
    ApplyTemplate(templates::Apply),"apply_work_template",true,templates::apply;
    WithdrawComment(withdrawal::Withdraw),"withdraw_resource_comment",true,withdrawal::withdraw;
}

fn id(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

async fn context(db: &mut PgConnection, key: &'static str, value: &str) -> Result<()> {
    super::context_dao::named(db, key, value).await?;
    Ok(())
}

async fn lock(
    db: &mut PgConnection,
    query: crate::invoice_repository::row_dao::Rows,
) -> Result<()> {
    query.optional(db).await?.ok_or(DENIED)?;
    Ok(())
}

async fn advisory(db: &mut PgConnection, namespace: &str) -> Result<()> {
    crate::invoice_repository::context_dao::Lock::actor(namespace, "")
        .acquire(db)
        .await?;
    Ok(())
}

async fn save_task(
    db: &mut PgConnection,
    args: serde_json::Value,
    parent: &'static str,
) -> Result<serde_json::Value> {
    context(db, "request.path", "/rpc/save_work_task").await?;
    let result = super::readiness::save_task_in_transaction(db, args).await?;
    context(db, "request.path", parent).await?;
    Ok(result)
}
