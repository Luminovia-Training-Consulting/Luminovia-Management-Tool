//! Both commands lock the source job and claim first. Only directed
//! acceptance records a reconciliation event for each open market offer.
use super::{PgConnection, Result, STALE, bounded, dao, json};

async fn cancel_open(db: &mut PgConnection) -> Result<Vec<String>> {
    let offers = bounded(dao::open_offers(db).await?)?;
    let mut closed = Vec::with_capacity(offers.len());
    for (id, version) in offers {
        let next = version.checked_add(1).ok_or(STALE)?;
        let changed = sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_HANDOFF_CLOSE_MARKET,
        )
        .bind(&id)
        .bind(next)
        .bind(version)
        .execute(&mut *db)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(STALE);
        }
        closed.push(id);
    }
    Ok(closed)
}

pub(super) async fn emergency(db: &mut PgConnection) -> Result<()> {
    cancel_open(db).await?;
    Ok(())
}

pub(in crate::invoice_repository::jobs) async fn directed(
    db: &mut PgConnection,
    substitution: &str,
    claim: &str,
    replacement: &str,
) -> Result<()> {
    // Do this while the substitution is still 'accepting'. The target
    // projection stops authorizing it once acceptance is recorded.
    let (old, new) = dao::directed(db, substitution, claim, replacement)
        .await?
        .ok_or(STALE)?;
    if old != "cancelled" || new != "confirmed" {
        return Err(STALE);
    }
    let details = json!({"substitution_id":substitution,"original_claim_id":claim,
        "replacement_claim_id":replacement,"basis":"accepted_directed_handover",
        "migration_reconciliation":false})
    .to_string();
    for offer in cancel_open(db).await? {
        crate::invoice_repository::journal_dao::handoff_close_events(&mut *db, &offer, &details)
            .await?;
    }
    local_context!(db, "reconciled_claim" => replacement).await?;
    Ok(())
}
