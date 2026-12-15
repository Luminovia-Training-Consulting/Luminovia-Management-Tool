//! Keep the complete assignment history for withdrawals. A released day
//! still belongs to the original block for the seven-day notice period.
use super::{PgConnection, PgRow, Result, Timestamp, text};
use crate::invoice_repository::{amendments, period::claim_starts};
use std::collections::HashMap;

type Starts = HashMap<String, Timestamp>;

async fn earliest(
    db: &mut PgConnection,
    query: &'static str,
    mut ids: Vec<&str>,
) -> Result<Starts> {
    if ids.is_empty() {
        return Ok(Starts::new());
    }
    ids.sort_unstable();
    ids.dedup();
    claim_starts(db, sqlx::query(query).bind(ids)).await
}

pub(in crate::invoice_repository::jobs) async fn load(
    db: &mut PgConnection,
    rows: &[PgRow],
    key: &str,
) -> Result<Starts> {
    let ids = rows
        .iter()
        .map(|row| text(row, key))
        .collect::<Result<Vec<_>>>()?;
    earliest(db, amendments::RELEASE_STARTS, ids).await
}

pub(in crate::invoice_repository::jobs) async fn jobs(
    db: &mut PgConnection,
    rows: &[PgRow],
) -> Result<Starts> {
    let ids = rows
        .iter()
        .map(|row| text(row, "job_id"))
        .collect::<Result<Vec<_>>>()?;
    earliest(db, amendments::SWAP_STARTS, ids).await
}

pub(super) async fn one(db: &mut PgConnection, claim: &str) -> Result<Option<Timestamp>> {
    Ok(earliest(db, amendments::RELEASE_STARTS, vec![claim])
        .await?
        .remove(claim))
}
