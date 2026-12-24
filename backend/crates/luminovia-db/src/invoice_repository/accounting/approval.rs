//! Recheck the original authority for every active item. Approving again
//! must never revive a rejected series or a subsequently revoked exception.
use super::*;
mod dao;
use crate::invoice_repository::invoice_item::{Activation, Authority};
const STALE: ReadError = ReadError::Conflict;

/// Lock in a deterministic order under the existing invoice owner lock.
/// An inner join dropping an orphan or an incomplete projection must fail
/// the entire review, not just remove that item from validation.
pub(super) async fn validate(db: &mut PgConnection, key: &str) -> Result<usize> {
    let locked = dao::lock_claims(db, key).await?;
    if locked.is_empty() {
        return Err(STALE);
    }
    let rows = dao::terms(db, key).await?;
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
