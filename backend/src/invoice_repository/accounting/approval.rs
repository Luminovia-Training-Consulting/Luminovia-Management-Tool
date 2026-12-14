//! Recheck the original authority for every active item. Approving again
//! must never revive a rejected series or a subsequently revoked exception.
use super::*;
use crate::invoice_repository::invoice_item::{Activation, Authority};
const STALE: ReadError = ReadError::Conflict;

/// Lock in a deterministic order under the existing invoice owner lock.
/// An inner join dropping an orphan or an incomplete projection must fail
/// the entire review, not just remove that item from validation.
pub(super) async fn validate(db: &mut PgConnection, key: &str) -> Result<usize> {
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
        .fetch_all(&mut *db)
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
    crate::invoice_repository::invoice_item::authorise(db, key).await?;
    Ok(rows.len())
}

fn line(r: &PgRow) -> Result<()> {
    let interim: bool = r.try_get("interim")?;
    let series = r
        .try_get::<Option<&str>, _>("series_approval_id")?
        .is_some();
    let exception = r
        .try_get::<Option<&str>, _>("exception_approval_id")?
        .is_some();
    let required =
        |name: &str| -> Result<String> { r.try_get::<Option<String>, _>(name)?.ok_or(STALE) };
    let amount = |name: &str| -> Result<i128> { Ok(i128::from(cents(&required(name)?)?)) };
    let reserved: bool = r.try_get("reserved")?;
    // Missing owner matches, revoked approvals and stale claim links all
    // produce NULL terms in the restricted projection. Never fall back
    // from an approved invoice to ordinary eligibility in those cases.
    let authority = match (series, exception) {
        (true, true) => return Err(STALE),
        (true, false) => Authority::Series {
            kind: required("kind")?,
            gross: amount("gross_amount")?,
            credited: amount("credit_amount")?,
            currency: required("series_currency")?,
            due: required("series_due")?,
        },
        (false, true) => Authority::Exception {
            amount: amount("exception_amount")?,
            currency: required("exception_currency")?,
            due: required("exception_due")?,
            reserved,
        },
        (false, false) => Authority::Ordinary {
            confirmed: r.try_get::<&str, _>("claim_status")? == "confirmed",
            reserved,
        },
    };
    authority.validate(
        Activation::Review {
            was_active: r.try_get("active")?,
        },
        interim,
        amount("total_amount")?,
        r.try_get("currency")?,
        r.try_get("due_on")?,
    )
}
