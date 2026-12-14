//! Automatic enrolment pins read the revision heads under the caller's
//! existing course lock. The completion policy is pinned only on creation.
use super::{ReadError, academy_capacity::Writer};
use sqlx::PgConnection;
type Result<T> = std::result::Result<T, ReadError>;

pub(super) async fn on_insert(
    db: &mut PgConnection,
    run: &str,
    learner: &str,
    status: &str,
) -> Result<(Option<i32>, Option<i32>)> {
    if !matches!(status, "enrolled" | "completed") {
        return Ok((None, None));
    }
    prepare(db, run, learner, status, "insert-v1").await?;
    heads(db).await
}

pub(super) async fn on_update(
    db: &mut PgConnection,
    run: &str,
    learner: &str,
    status: &str,
    content: Option<i32>,
) -> Result<Option<i32>> {
    if !matches!(status, "enrolled" | "completed") {
        return Ok(content);
    }
    // A previously pinned learner still consumes a seat on reactivation.
    prepare(db, run, learner, status, "update-v1").await?;
    if content.is_some() {
        return Ok(content);
    }
    Ok(heads(db).await?.0)
}

async fn prepare(
    db: &mut PgConnection,
    run: &str,
    learner: &str,
    status: &str,
    mode: &str,
) -> Result<()> {
    sqlx::query("select set_config('luminovia.pin_run',$1,true),set_config('luminovia.pin_learner',$2,true),
     set_config('luminovia.pin_status',$3,true),set_config('luminovia.pin_operation',$4,true)")
        .bind(run).bind(learner).bind(status).bind(mode).execute(&mut *db).await?;
    Writer::Command.check(db, status).await
}

async fn heads(db: &mut PgConnection) -> Result<(Option<i32>, Option<i32>)> {
    sqlx::query_as("select content,completion_policy from private.learning_pin_heads")
        .fetch_optional(db)
        .await?
        .ok_or(ReadError::Denied)
}
