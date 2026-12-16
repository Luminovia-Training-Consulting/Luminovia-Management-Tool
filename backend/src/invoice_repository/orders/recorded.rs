//! Recorded assignments are part of a multi-step plan. Re-read the final
//! state after all steps, before commit, just like the deferred constraint.
//! Savepoint rollback and aborted plans discard their pending IDs.
mod dao;
use super::{PgConnection, ReadError, Result, confirmed};

pub(in crate::invoice_repository) async fn defer(db: &mut PgConnection, id: &str) -> Result<()> {
    let mut queue = dao::pending(db).await?.unwrap_or_default();
    if !queue.is_empty() {
        queue.push(',');
    }
    queue.push_str(id);
    local_context!(db,"order_receipts"=>"","order_pending"=>queue).await?;
    Ok(())
}

pub(in crate::invoice_repository) async fn flush(db: &mut PgConnection) -> Result<()> {
    let queue = dao::pending(db).await?;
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
    local_context!(db,
        "order_pending" => "",
        "order_event" => "",
        "order_company" => "",
    )
    .await?;
    Ok(())
}
