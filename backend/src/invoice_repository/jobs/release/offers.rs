//! Both commands lock the source job and claim first. Only directed
//! acceptance records a reconciliation event for each open market offer.
use super::{PgConnection, Result, STALE, bounded, json};

async fn cancel_open(db: &mut PgConnection) -> Result<Vec<String>> {
    let offers = bounded(
        sqlx::query_as::<_, (String, i32)>(
            "select id::text,version from private.handoff_close_market
         where status='open' order by id limit 50001 for update",
        )
        .fetch_all(&mut *db)
        .await?,
    )?;
    let mut closed = Vec::with_capacity(offers.len());
    for (id, version) in offers {
        let next = version.checked_add(1).ok_or(STALE)?;
        let changed = sqlx::query(
            "update private.handoff_close_market set status='cancelled',version=$2
             where id=$1::text::uuid and version=$3 and status='open'",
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
    let (old,new):(String,String)=sqlx::query_as(
        "select original.status::text,replacement.status::text
         from private.handoff_write_offers s
         join private.release_target t on t.id=s.original_claim_id and t.job_id=s.job_id
         join private.handoff_write_claims original on original.id=t.id and original.job_id=t.job_id
         join private.handoff_write_claims replacement on replacement.id=$3::text::uuid and replacement.job_id=t.job_id
          and replacement.lecturer_id=s.target_user_id
         where s.id=$1::text::uuid and s.original_claim_id=$2::text::uuid
          and s.status='accepting' and s.target_user_id=auth.uid()")
         .bind(substitution).bind(claim).bind(replacement).fetch_optional(&mut *db).await?.ok_or(STALE)?;
    if old != "cancelled" || new != "confirmed" {
        return Err(STALE);
    }
    let details = json!({"substitution_id":substitution,"original_claim_id":claim,
        "replacement_claim_id":replacement,"basis":"accepted_directed_handover",
        "migration_reconciliation":false})
    .to_string();
    for offer in cancel_open(db).await? {
        sqlx::query("insert into private.handoff_close_events(actor_id,action,resource_id,details)
            values(auth.uid(),'replacement.superseded_by_directed_handover',$1::text::uuid,$2::text::jsonb)")
            .bind(offer).bind(&details).execute(&mut *db).await?;
    }
    sqlx::query("select set_config('luminovia.reconciled_claim',$1,true)")
        .bind(replacement)
        .execute(db)
        .await?;
    Ok(())
}
