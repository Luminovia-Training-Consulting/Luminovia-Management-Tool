use super::*;
use crate::invoice_repository::settlement::{Entry, Position};
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ApplyCustomerInvoiceCreditNoteInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Apply {
    p_invoice_id: String,
    p_credit_note_id: String,
    p_reason: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ReverseCustomerInvoiceCreditNoteInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Unapply {
    p_invoice_id: String,
    p_application_id: String,
    p_reason: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "RecordCustomerInvoicePaymentInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pay {
    p_invoice_id: String,
    p_amount: String,
    p_paid_at: String,
    p_reference: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ReverseCustomerInvoicePaymentInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reverse {
    p_invoice_id: String,
    p_payment_id: String,
    p_reason: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "RecordCustomerInvoiceRefundInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Refund {
    p_invoice_id: String,
    p_amount: String,
    p_refunded_at: String,
    p_reference: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ReverseCustomerInvoiceRefundInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cancel {
    p_invoice_id: String,
    p_refund_id: String,
    p_reason: String,
    p_request_id: String,
}

pub(super) async fn apply(db: &mut PgConnection, p: Apply) -> Result<Value> {
    credit(
        db,
        id(&p.p_invoice_id)?,
        id(&p.p_request_id)?,
        p.p_reason,
        Some(id(&p.p_credit_note_id)?),
        None,
    )
    .await
}
pub(super) async fn unapply(db: &mut PgConnection, p: Unapply) -> Result<Value> {
    credit(
        db,
        id(&p.p_invoice_id)?,
        id(&p.p_request_id)?,
        p.p_reason,
        None,
        Some(id(&p.p_application_id)?),
    )
    .await
}
async fn credit(
    db: &mut PgConnection,
    key: String,
    request: String,
    reason: String,
    note: Option<String>,
    prior: Option<String>,
) -> Result<Value> {
    scope(db, None, Some(&key), true).await?;
    if !valid(&reason, 5, 1000) {
        return Err(BAD);
    }
    let action = if prior.is_some() {
        "customer_credit_application_reversed"
    } else {
        "customer_credit_note_applied"
    };
    let command = json!({"action":action,"invoice_id":key,"credit_note_id":note,"application_id":prior,"reason":reason});
    if let Some(result) = retry(db, &request, &command).await? {
        return Ok(result);
    }
    let balance = Position::load(db, &key, Entry::Credit).await?;
    let note = if let Some(source) = &prior {
        balance.reverse_credit(source)?
    } else {
        let note = note.ok_or(BAD)?;
        let amount: String =
            crate::invoice_repository::projection_dao::receivable_notes_for_id(&note)
                .scalar_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        balance.check_credit(&note, i128::from(cents(&amount)?))?;
        note
    };
    let entry = commerce::Command::Credit {
        invoice: &key,
        note: &note,
        prior: prior.as_deref(),
        reason: reason.trim_matches(' '),
    }
    .record(db)
    .await?;
    finish(
        db,
        &request,
        command,
        &format!("accounting.{action}"),
        &entry,
    )
    .await
}
enum Event {
    Record(String, String),
    Reverse(String),
}
pub(super) async fn pay(db: &mut PgConnection, p: Pay) -> Result<Value> {
    cash(
        db,
        id(&p.p_invoice_id)?,
        id(&p.p_request_id)?,
        p.p_reference,
        Event::Record(p.p_amount, p.p_paid_at),
        false,
    )
    .await
}
pub(super) async fn reverse(db: &mut PgConnection, p: Reverse) -> Result<Value> {
    cash(
        db,
        id(&p.p_invoice_id)?,
        id(&p.p_request_id)?,
        p.p_reason,
        Event::Reverse(id(&p.p_payment_id)?),
        false,
    )
    .await
}
pub(super) async fn refund(db: &mut PgConnection, p: Refund) -> Result<Value> {
    cash(
        db,
        id(&p.p_invoice_id)?,
        id(&p.p_request_id)?,
        p.p_reference,
        Event::Record(p.p_amount, p.p_refunded_at),
        true,
    )
    .await
}
pub(super) async fn cancel(db: &mut PgConnection, p: Cancel) -> Result<Value> {
    cash(
        db,
        id(&p.p_invoice_id)?,
        id(&p.p_request_id)?,
        p.p_reason,
        Event::Reverse(id(&p.p_refund_id)?),
        true,
    )
    .await
}
async fn cash(
    db: &mut PgConnection,
    key: String,
    request: String,
    reference: String,
    event: Event,
    refund: bool,
) -> Result<Value> {
    scope(db, None, Some(&key), true).await?;
    let (amount, at, prior) = match event {
        Event::Reverse(id) => {
            if !valid(&reference, 5, 1000) {
                return Err(BAD);
            }
            (None, None, Some(id))
        }
        Event::Record(raw, time) => {
            if !valid(&reference, 1, if refund { 120 } else { 1000 })
                || refund && reference.chars().any(char::is_control)
            {
                return Err(BAD);
            }
            let n = money(&raw)?;
            let at = time.parse::<Timestamp>().map_err(|_| BAD)?;
            if at > Timestamp::now() {
                return Err(BAD);
            }
            (
                Some(n),
                Some(utc(
                    Timestamp::from_microsecond(at.as_microsecond()).map_err(|_| BAD)?
                )),
                None,
            )
        }
    };
    let action = match (refund, prior.is_some()) {
        (true, true) => "customer_refund_reversed",
        (true, false) => "customer_refund_recorded",
        (false, true) => "customer_payment_reversed",
        (false, false) => "customer_payment_recorded",
    };
    let command = if refund {
        json!({"action":action,"invoice_id":key,"amount":amount.map(decimal),"refunded_at":at,"reference":reference,"refund_id":prior})
    } else {
        json!({"action":"customer_payment","invoice_id":key,"amount":amount.map(decimal),"paid_at":at,"reference":reference,"reverses_id":prior})
    };
    if let Some(r) = retry(db, &request, &command).await? {
        return Ok(r);
    }
    let family = if refund {
        Entry::Refund
    } else {
        Entry::Payment
    };
    let balance = Position::load(db, &key, family).await?;
    let memo = reference.trim_matches(' ');
    let n = if let Some(old) = &prior {
        balance.reverse_cash(old)?
    } else {
        let n = amount.ok_or(BAD)?;
        balance.check_cash(memo, n, at.as_deref().ok_or(BAD)?)?;
        n
    };
    // The generated reversal time must never enter the replay fingerprint.
    // Refund reversals keep the original nullable timestamp contract.
    let at = at.or_else(|| (!refund).then(|| utc(Timestamp::now())));
    let entry = commerce::Command::Cash {
        invoice: &key,
        amount: decimal(n),
        at,
        memo,
        prior: prior.as_deref(),
        refund,
    }
    .record(db)
    .await?;
    finish(
        db,
        &request,
        command,
        &format!("accounting.{action}"),
        &entry,
    )
    .await
}
