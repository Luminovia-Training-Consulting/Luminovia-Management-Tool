//! Invoice review and payment transitions. Lock the owner before changing a
//! series and the invoice before summing its non-voided payments.
use super::*;
mod dao;
use crate::invoice_repository::period::stamp;
use jiff::{SignedDuration, Timestamp};
const STALE: ReadError = ReadError::Conflict;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetInvoiceLabelsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Labels {
    p_invoice_id: String,
    p_labels: Vec<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ReviewInvoiceInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Review {
    p_invoice_id: String,
    p_status: String,
    p_note: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "RecordInvoicePaymentInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Payment {
    p_invoice_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    p_amount: serde_json::Number,
    p_paid_at: String,
    p_reference: String,
    p_client_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "VoidInvoicePaymentInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Void {
    p_payment_id: String,
    p_reason: String,
}
pub(super) async fn labels(db: &mut PgConnection, p: Labels) -> Result<Value> {
    let key = id(&p.p_invoice_id)?;
    if p.p_labels.len() > 10 {
        return Err(BAD);
    }
    let mut values = vec![];
    for label in &p.p_labels {
        let s = label.trim();
        if s.is_empty() || s.chars().count() > 50 || label.chars().any(char::is_control) {
            return Err(BAD);
        }
        values.push(s);
    }
    values.sort_unstable();
    values.dedup();
    let current = dao::labels(db, &key).await?.ok_or(DENIED)?;
    if current != values {
        dao::save_labels(db, &key, values).await?;
    }
    Ok(Value::Null)
}
async fn finance(db: &mut PgConnection) -> Result<()> {
    if !crate::invoice_repository::context_dao::billing_event(db).await? {
        return Err(DENIED);
    }
    Ok(())
}
async fn audit(db: &mut PgConnection, action: &str, key: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::BILLING_AUDIT
        .record(db, action, key, &details)
        .await?;
    Ok(())
}
struct Invoice {
    key: String,
    owner: String,
    status: String,
    amount: i64,
    currency: String,
    credited: bool,
    note: Option<String>,
    mine: bool,
}
impl Invoice {
    async fn lock(db: &mut PgConnection, key: String) -> Result<Self> {
        let r = dao::invoice(db, &key).await?;
        let amount = cents(r.try_get(2)?)?;
        Ok(Self {
            key,
            owner: r.try_get(0)?,
            status: r.try_get(1)?,
            amount,
            currency: r.try_get(3)?,
            credited: r.try_get::<bool, _>(4)? && amount == 0,
            note: r.try_get(5)?,
            mine: r.try_get::<Option<bool>, _>(6)?.unwrap_or(false),
        })
    }
    async fn notify(&self, db: &mut PgConnection, kind: &str) -> Result<()> {
        let at = Timestamp::now().to_string();
        if !dao::refresh_notice(db, &self.owner, kind, &self.key, at).await? {
            crate::invoice_repository::notification_create::Notice::Invoice {
                owner: &self.owner,
                kind,
            }
            .insert(db, &self.key)
            .await?;
        }
        Ok(())
    }
    async fn status(&self, db: &mut PgConnection, next: &str, note: Option<&str>) -> Result<()> {
        if note.is_none() && self.status == next {
            return Ok(());
        }
        if !dao::status(db, &self.key, &self.status, next, note).await? {
            return Err(STALE);
        }
        if self.status != next {
            let kind = if next == "paid" && self.credited {
                "invoice_fully_credited".into()
            } else {
                format!("invoice_{next}")
            };
            self.notify(db, &kind).await?;
        }
        Ok(())
    }
}
pub(super) async fn review(db: &mut PgConnection, p: Review) -> Result<Value> {
    finance(db).await?;
    if !matches!(p.p_status.as_str(), "approved" | "rejected" | "cancelled")
        || p.p_note.contains('\0')
        || p.p_note.chars().count() > 2000
    {
        return Err(BAD);
    }
    let invoice = Invoice::lock(db, id(&p.p_invoice_id)?).await?;
    let approved = p.p_status == "approved";
    let next = if approved && invoice.credited {
        "paid"
    } else {
        &p.p_status
    };
    if invoice.status == next && invoice.mine && invoice.note.as_ref() == Some(&p.p_note) {
        return Ok(Value::Null);
    }
    if invoice.status == "paid" && (!invoice.credited || approved)
        || dao::has_payments(db, &invoice.key).await?
    {
        return Err(BAD);
    }
    let expected = if approved {
        Some(approval::validate(db, &invoice.key).await?)
    } else {
        None
    };
    let touched = dao::review_lines(db, &invoice.key, approved).await?;
    if expected.is_some_and(|count| count as u64 != touched) {
        return Err(STALE);
    }
    invoice.status(db, next, Some(&p.p_note)).await?;
    audit(db, "invoice.reviewed", &invoice.key, json!({"status":next})).await?;
    Ok(Value::Null)
}
pub(super) async fn pay(db: &mut PgConnection, p: Payment) -> Result<Value> {
    finance(db).await?;
    let key = id(&p.p_invoice_id)?;
    let token = id(&p.p_client_id)?;
    let amount = luminovia_domain::dashboard::cents(&p.p_amount).map_err(|_| BAD)?;
    let at = p.p_paid_at.parse::<Timestamp>().map_err(|_| BAD)?;
    if !(1..=999_999_999_999).contains(&amount)
        || p.p_reference.contains('\0')
        || p.p_reference.chars().count() > 200
        || at.as_nanosecond() % 1000 != 0
        || at
            > Timestamp::now()
                .checked_add(SignedDuration::from_secs(300))
                .map_err(|_| INVALID)?
    {
        return Err(BAD);
    }
    crate::invoice_repository::context_dao::Lock::actor("payment:", "")
        .acquire(&mut *db)
        .await?;
    if let Some((id, invoice, prior, paid_at, reference)) = dao::prior(db, &token).await? {
        if invoice != key
            || cents(&prior)? != amount
            || stamp(&paid_at)? != at
            || reference != p.p_reference
        {
            return Err(STALE);
        }
        return Ok(json!(id));
    }
    let invoice = Invoice::lock(db, key).await?;
    let mut paid = amount;
    let reference = p.p_reference.trim().to_lowercase();
    for (prior, paid_at, prior_reference, currency) in dao::payments(db, &invoice.key).await? {
        let n = cents(&prior)?;
        if currency != invoice.currency {
            return Err(INVALID);
        }
        if !reference.is_empty()
            && amount == n
            && stamp(&paid_at)? == at
            && prior_reference.trim().to_lowercase() == reference
        {
            return Err(STALE);
        }
        paid = paid.checked_add(n).ok_or(INVALID)?;
    }
    if invoice.status != "approved" || paid > invoice.amount {
        return Err(BAD);
    }
    let payment = dao::record(
        db,
        &invoice.key,
        fixed(i128::from(amount))?,
        &invoice.currency,
        utc(at),
        &p.p_reference,
        &token,
    )
    .await?;
    invoice.notify(db, "payment_received").await?;
    if paid == invoice.amount {
        invoice.status(db, "paid", None).await?;
    }
    audit(
        db,
        "invoice.payment_recorded",
        &payment,
        json!({"invoice_id":invoice.key,"amount":p.p_amount,"currency":invoice.currency}),
    )
    .await?;
    Ok(json!(payment))
}
pub(super) async fn void(db: &mut PgConnection, p: Void) -> Result<Value> {
    finance(db).await?;
    let key = id(&p.p_payment_id)?;
    // Match PostgreSQL trim(text), including exact comparison on a retry.
    let reason = p.p_reason.trim_matches(' ');
    if reason.is_empty() || reason.contains('\0') || reason.chars().count() > 2000 {
        return Err(BAD);
    }
    let target = dao::void_target(db, &key).await?;
    let invoice = Invoice::lock(db, target).await?;
    if dao::credited(db, &key).await? {
        return Err(STALE);
    }
    let (voided, mine, prior_reason) = dao::void_state(db, &key, &invoice.key)
        .await?
        .ok_or(STALE)?;
    if voided {
        if mine == Some(true) && prior_reason.as_deref() == Some(reason) {
            return Ok(Value::Null);
        }
        return Err(STALE);
    }
    let at = Timestamp::now().to_string();
    if !dao::void(db, &key, reason, at).await? {
        return Err(STALE);
    }
    invoice.status(db, "approved", None).await?;
    audit(db, "invoice.payment_voided", &key, json!({"reason":reason})).await?;
    Ok(Value::Null)
}
