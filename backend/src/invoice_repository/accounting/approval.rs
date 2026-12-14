//! Recheck the original authority for every active item. Approving again
//! must never revive a rejected series or a subsequently revoked exception.
use super::*;
const STALE: ReadError = ReadError::Conflict;

/// Lock in a deterministic order under the existing invoice owner lock.
/// An inner join dropping an orphan or an incomplete projection must fail
/// the entire review, not just remove that item from validation.
pub(super) async fn validate(db: &mut PgConnection, key: &str) -> Result<()> {
    let locked = bounded(
        sqlx::query_scalar::<_, String>(
            "select claim_id::text from private.billing_lines l where l.invoice_id=$1::text::uuid
             order by l.claim_id limit $2 for update",
        )
        .bind(key)
        .bind(LIMIT)
        .fetch_all(&mut *db)
        .await?,
    )?;
    if locked.is_empty() {
        return Err(STALE);
    }
    sqlx::query("select set_config('luminovia.review_invoice',$1,true)")
        .bind(key)
        .execute(&mut *db)
        .await?;
    let rows = bounded(
        sqlx::query(
            "select claim_id::text,active,interim,claim_status,total_amount::text,
            currency,due_on::text,series_approval_id::text,exception_approval_id::text,
            kind,gross_amount::text,credit_amount::text,series_currency,series_due::text,
            exception_amount::text,exception_currency,exception_due::text,reserved
            from private.invoice_review_terms t order by t.claim_id limit $1",
        )
        .bind(LIMIT)
        .fetch_all(db)
        .await?,
    )?;
    if rows.len() != locked.len() {
        return Err(STALE);
    }
    for (row, claim) in rows.iter().zip(locked) {
        if row.try_get::<&str, _>("claim_id")? != claim {
            return Err(STALE);
        }
        line(row)?;
    }
    Ok(())
}

fn line(r: &PgRow) -> Result<()> {
    let interim: bool = r.try_get("interim")?;
    let series = r
        .try_get::<Option<&str>, _>("series_approval_id")?
        .is_some();
    let exception = r
        .try_get::<Option<&str>, _>("exception_approval_id")?
        .is_some();
    if !series && interim {
        return Err(BAD);
    }
    if !series && r.try_get::<bool, _>("reserved")? {
        return Err(STALE);
    }
    if !series && !exception {
        return if r.try_get::<&str, _>("claim_status")? == "confirmed" {
            Ok(())
        } else {
            Err(BAD)
        };
    }
    let amount =
        |name: &str| -> Result<i64> { cents(r.try_get::<Option<&str>, _>(name)?.ok_or(STALE)?) };
    let (approved, currency, due) = if series {
        let kind = r.try_get::<Option<&str>, _>("kind")?.ok_or(STALE)?;
        if exception || !r.try_get::<bool, _>("active")? || (kind == "interim") != interim {
            return Err(STALE);
        }
        (
            amount("gross_amount")?
                .checked_sub(amount("credit_amount")?)
                .ok_or(INVALID)?,
            "series_currency",
            "series_due",
        )
    } else {
        (
            amount("exception_amount")?,
            "exception_currency",
            "exception_due",
        )
    };
    if amount("total_amount")? != approved
        || r.try_get::<Option<&str>, _>(currency)? != Some(r.try_get("currency")?)
        || r.try_get::<Option<&str>, _>(due)? != Some(r.try_get("due_on")?)
    {
        return Err(STALE);
    }
    Ok(())
}
