use super::*;
mod wire_read_dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "RegisterCustomerInvoiceInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct New {
    p_payload: Value,
    p_request_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "RegisterCustomerCreditNoteInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Credit {
    p_invoice_id: String,
    p_payload: Value,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    claim_ids: Vec<String>,
    number: String,
    issued_on: String,
    due_on: String,
    currency: String,
    total_amount: String,
    document_version_id: String,
    difference_reason: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    reference: String,
    issued_on: String,
    currency: String,
    amount: String,
    document_version_id: String,
    reason: String,
    issued_and_reviewed: bool,
}
pub(super) struct Bill {
    pub ids: Vec<String>,
    pub number: String,
    pub issued: String,
    pub due: String,
    pub currency: String,
    pub total: i128,
    pub version: String,
    pub reason: String,
}
fn heading(reference: &str, currency: &str) -> Result<()> {
    if !valid(reference, 1, 80)
        || reference.chars().any(char::is_control)
        || !matches!(currency, "EUR" | "AUD" | "USD" | "CHF")
    {
        return Err(BAD);
    }
    Ok(())
}
impl Bill {
    pub fn parse(raw: &Value) -> Result<Self> {
        if !raw.is_object() {
            return Err(BAD);
        }
        let f: Fields = serde_json::from_value(raw.clone()).map_err(|_| BAD)?;
        heading(&f.number, &f.currency)?;
        if !(1..=50).contains(&f.claim_ids.len())
            || date(&f.due_on)? < date(&f.issued_on)?
            || !valid(&f.difference_reason, 0, 1000)
        {
            return Err(BAD);
        }
        let mut ids = f
            .claim_ids
            .iter()
            .map(|s| id(s))
            .collect::<Result<Vec<_>>>()?;
        ids.sort_unstable();
        if ids.windows(2).any(|w| w[0] == w[1]) {
            return Err(BAD);
        }
        Ok(Self {
            ids,
            number: f.number.trim_matches(' ').to_owned(),
            issued: f.issued_on,
            due: f.due_on,
            currency: f.currency,
            total: money(&f.total_amount)?,
            version: id(&f.document_version_id)?,
            reason: f.difference_reason.trim_matches(' ').to_owned(),
        })
    }
}
pub(super) async fn proof(db: &mut PgConnection, version: &str) -> Result<(String, String)> {
    local_context!(&mut *db, "bill_version" => version).await?;
    require(
        db,
        crate::invoice_repository::row_dao::receivable_documents(),
    )
    .await?;
    require(
        db,
        crate::invoice_repository::row_dao::receivable_versions(),
    )
    .await?;
    crate::invoice_repository::projection_dao::receivable_proof()
        .record_optional(db)
        .await?
        .ok_or(DENIED)
}
async fn classify(db: &mut PgConnection) -> Result<()> {
    if crate::invoice_repository::scoped_activity_dao::Scoped::Classify
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(DENIED);
    }
    Ok(())
}
pub(super) async fn invoice(db: &mut PgConnection, p: New) -> Result<Value> {
    scope(db, None, None, true).await?;
    register(db, p.p_payload, id(&p.p_request_id)?, None).await
}
// On review, the payload is reconstructed exclusively from the locked intake
// and its reservations. No invoice or PDF fields are accepted from the reviewer.
pub(super) async fn register(
    db: &mut PgConnection,
    raw: Value,
    request: String,
    review: Option<(&str, &str, &str)>,
) -> Result<Value> {
    let bill = Bill::parse(&raw)?;
    let command = json!({"action":"register_customer_invoice","payload":raw});
    if let Some(result) = retry(db, &request, &command).await? {
        return Ok(result);
    }
    let group = ledger::group(db, &bill, review.map(|r| r.1), review.map(|r| r.0), false).await?;
    let (doc, hash) = proof(db, &bill.version).await?;
    if review.is_some_and(|r| r.2 != doc) {
        return Err(DENIED);
    }
    classify(db).await?;
    let entry = commerce::Command::Register(commerce::Invoice {
        org: &group.org,
        number: &bill.number,
        issued: &bill.issued,
        due: &bill.due,
        currency: &bill.currency,
        total: decimal(bill.total),
        accepted: decimal(group.accepted),
        reason: &bill.reason,
        refs: group.refs.to_string(),
        document: &doc,
        version: &bill.version,
        hash: &hash,
    })
    .record(db)
    .await?;
    let n = ledger_dao::invoice_items(db, &entry, &bill.ids).await?;
    if n != bill.ids.len() as u64 {
        return Err(STALE);
    }
    finish(
        db,
        &request,
        command,
        "accounting.customer_invoice_registered",
        &entry,
    )
    .await
}
pub(super) async fn credit(db: &mut PgConnection, p: Credit) -> Result<Value> {
    let key = id(&p.p_invoice_id)?;
    let request = id(&p.p_request_id)?;
    scope(db, None, Some(&key), true).await?;
    if !p.p_payload.is_object() {
        return Err(BAD);
    }
    let f: Note = serde_json::from_value(p.p_payload.clone()).map_err(|_| BAD)?;
    heading(&f.reference, &f.currency)?;
    let amount = money(&f.amount)?;
    let version = id(&f.document_version_id)?;
    let issued = date(&f.issued_on)?;
    let today = Timestamp::now()
        .in_tz("Pacific/Kiritimati")
        .map_err(|_| INVALID)?
        .date();
    if !f.issued_and_reviewed || !valid(&f.reason, 5, 1000) || issued > today {
        return Err(BAD);
    }
    let command =
        json!({"action":"register_customer_credit_note","invoice_id":key,"payload":p.p_payload});
    if let Some(result) = retry(db, &request, &command).await? {
        return Ok(result);
    }
    let row = crate::invoice_repository::projection_dao::receivable_invoice_lock()
        .row_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if f.currency != text(&row, "currency")? || issued < date(text(&row, "issued_on")?)? {
        return Err(BAD);
    }
    let mut total = amount;
    let existing = crate::invoice_repository::projection_dao::receivable_notes_bounded()
        .scalar_all::<String>(&mut *db)
        .await?;
    for n in bounded(existing)? {
        total += i128::from(cents(&n)?)
    }
    if total > i128::from(cents(text(&row, "total_amount")?)?) {
        return Err(BAD);
    }
    let (doc, hash) = proof(db, &version).await?;
    if wire_read_dao::original_exists(db, &hash).await? {
        return Err(BAD);
    }
    classify(db).await?;
    let entry = wire_read_dao::credit(
        db,
        &key,
        text(&row, "organisation_id")?,
        f,
        &doc,
        &version,
        hash,
    )
    .await?;
    finish(
        db,
        &request,
        command,
        "accounting.customer_credit_note_registered",
        &entry,
    )
    .await
}
