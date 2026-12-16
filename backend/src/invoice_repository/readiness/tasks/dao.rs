//! Persistence for the idempotent readiness request protocol.
use serde_json::Value;
use sqlx::PgConnection;

use super::super::{DENIED, Result, decode};

pub(super) struct Receipt {
    pub(super) payload: Value,
    pub(super) result: String,
}

pub(super) async fn lock_run(db: &mut PgConnection, run: &str) -> Result<()> {
    sqlx::query("select id from private.start_task_run where id=$1::text::uuid for share")
        .bind(run)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('course-readiness:'||$1,0))")
        .bind(run)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn prior(db: &mut PgConnection, request_id: &str) -> Result<Option<Receipt>> {
    let prior = sqlx::query_as::<_, (String, String)>(
        "select payload::text,result::text from private.start_task_requests where request_id=$1::text::uuid",
    )
    .bind(request_id)
    .fetch_optional(db)
    .await?;
    prior
        .map(|(payload, result)| {
            Ok(Receipt {
                payload: decode(&payload)?,
                result,
            })
        })
        .transpose()
}

pub(super) async fn record_request(
    db: &mut PgConnection,
    request_id: &str,
    payload: &Value,
    key: &str,
) -> Result<()> {
    sqlx::query(
        "insert into private.start_task_requests(actor_id,request_id,payload,result)
         values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid)",
    )
    .bind(request_id)
    .bind(payload.to_string())
    .bind(key)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn record_event(
    db: &mut PgConnection,
    run: &str,
    action: &str,
    details: &Value,
) -> Result<()> {
    sqlx::query(
        "insert into private.start_task_events(course_run_id,actor_id,action,details)
         values($1::text::uuid,auth.uid(),$2,$3::text::jsonb)",
    )
    .bind(run)
    .bind(action)
    .bind(details.to_string())
    .execute(db)
    .await?;
    Ok(())
}
