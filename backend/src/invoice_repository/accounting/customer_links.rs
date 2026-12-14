//! Expand issued references from the immutable invoice, never the current jobs.
//! Only the gross projection can supply this snapshot. A company receives
//! its narrower, already redacted job IDs and titles through a different view.
use super::{Deserialize, INVALID, MAX_PAYMENTS, ReadError, Result, Value, json};

#[derive(Deserialize)]
struct Reference<'a> {
    #[serde(borrow)]
    claim_id: Option<&'a str>,
    #[serde(borrow)]
    job_id: &'a str,
    title: String,
}

pub(super) fn issued(raw: &str, name: &str, count: &mut usize) -> Result<Vec<Value>> {
    let items: Vec<Reference<'_>> = serde_json::from_str(raw).map_err(|_| INVALID)?;
    *count = count
        .checked_add(items.len())
        .filter(|n| *n <= MAX_PAYMENTS)
        .ok_or(ReadError::TooLarge)?;
    Ok(items
        .into_iter()
        .map(|item| {
            json!({
                "claim_id":item.claim_id,
                "job_id":item.job_id,
                "title":item.title,
                "customer_name":name,
                "active_invoice_item":true,
            })
        })
        .collect())
}
