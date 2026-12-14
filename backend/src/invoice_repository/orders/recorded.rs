//! Recorded assignments are part of a multi-step plan. Re-read the final
//! state after all steps, before commit, just like the deferred constraint.
//! Savepoint rollback and aborted plans discard their pending IDs.
use super::{PgConnection, ReadError, Result, confirmed};

pub(in crate::invoice_repository) async fn defer(db: &mut PgConnection, id: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.order_receipts','',true),
        set_config('luminovia.order_pending',concat_ws(',',nullif(current_setting('luminovia.order_pending',true),''),$1::text),true)")
        .bind(id).execute(db).await?;
    Ok(())
}

pub(in crate::invoice_repository) async fn flush(db: &mut PgConnection) -> Result<()> {
    let queue: Option<String> =
        sqlx::query_scalar("select current_setting('luminovia.order_pending',true)")
            .fetch_one(&mut *db)
            .await?;
    let Some(queue) = queue.filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    for (i, key) in queue.split(',').enumerate() {
        // A plan contains at most 25 operations, each records at most one claim.
        if i >= 25 {
            return Err(ReadError::TooLarge);
        }
        confirmed(db, key).await?;
    }
    sqlx::query("select set_config('luminovia.order_pending','',true),set_config('luminovia.order_event','',true),set_config('luminovia.order_company','',true)").execute(db).await?;
    Ok(())
}
