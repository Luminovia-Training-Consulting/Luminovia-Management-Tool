//! Task transitions, workflow templates and author withdrawals.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use crate::identifiers::parse_uuid_bytes;
use sqlx::PgConnection;

mod tasks;
mod templates;
mod withdrawal;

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
    sqlx::query("select set_config($1,$2,true)")
        .bind(key)
        .bind(value)
        .execute(db)
        .await?;
    Ok(())
}

async fn lock(db: &mut PgConnection, query: &'static str) -> Result<()> {
    sqlx::query(query).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}

async fn advisory(db: &mut PgConnection, namespace: &str) -> Result<()> {
    sqlx::query("select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1||auth.uid()::text,0))")
        .bind(namespace).execute(db).await?;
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
