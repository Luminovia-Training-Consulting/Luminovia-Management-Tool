use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct New {
    p_payload: Value,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Credit {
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
    sqlx::query("select set_config('luminovia.bill_version',$1,true)")
        .bind(version)
        .execute(&mut *db)
        .await?;
    require(db, "select id from private.receivable_documents for update").await?;
    require(db, "select id from private.receivable_versions for update").await?;
    sqlx::query_as("select id::text,sha256 from private.receivable_proof")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
async fn classify(db: &mut PgConnection) -> Result<()> {
    if sqlx::query("update private.receivable_classify set kind='invoice' where kind='material'")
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
    let entry:String=sqlx::query_scalar("insert into private.receivable_new(organisation_id,registered_by,number,issued_on,due_on,currency,total_amount,accepted_charge_total,difference_reason,claim_references,document_id,document_version_id,document_sha256)
 values($1::text::uuid,auth.uid(),$2,$3::text::date,$4::text::date,$5,$6::text::numeric,$7::text::numeric,$8,$9::text::jsonb,$10::text::uuid,$11::text::uuid,$12) returning id::text")
 .bind(group.org).bind(bill.number).bind(bill.issued).bind(bill.due).bind(bill.currency).bind(decimal(bill.total)).bind(decimal(group.accepted)).bind(bill.reason).bind(group.refs.to_string()).bind(doc).bind(bill.version).bind(hash).fetch_one(&mut *db).await?;
    let n=sqlx::query("insert into private.receivable_items(claim_id,invoice_id) select x,$1::text::uuid from unnest($2::text[]::uuid[]) x")
 .bind(&entry).bind(&bill.ids).execute(&mut *db).await?.rows_affected();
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
    let today: String = sqlx::query_scalar(
        "select (clock_timestamp() at time zone 'Pacific/Kiritimati')::date::text",
    )
    .fetch_one(&mut *db)
    .await?;
    if !f.issued_and_reviewed || !valid(&f.reason, 5, 1000) || issued > date(&today)? {
        return Err(BAD);
    }
    let command =
        json!({"action":"register_customer_credit_note","invoice_id":key,"payload":p.p_payload});
    if let Some(result) = retry(db, &request, &command).await? {
        return Ok(result);
    }
    let row=sqlx::query("select organisation_id::text,currency,issued_on::text,total_amount::text from private.receivable_invoice_lock for update").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if f.currency != text(&row, "currency")? || issued < date(text(&row, "issued_on")?)? {
        return Err(BAD);
    }
    let mut total = amount;
    let existing = sqlx::query_scalar::<_, String>(
        "select amount::text from private.receivable_notes limit $1",
    )
    .bind(LIMIT)
    .fetch_all(&mut *db)
    .await?;
    for n in bounded(existing)? {
        total += i128::from(cents(&n)?)
    }
    if total > i128::from(cents(text(&row, "total_amount")?)?) {
        return Err(BAD);
    }
    let (doc, hash) = proof(db, &version).await?;
    if sqlx::query("select 1 from private.receivable_original where document_sha256=$1")
        .bind(&hash)
        .fetch_optional(&mut *db)
        .await?
        .is_some()
    {
        return Err(BAD);
    }
    classify(db).await?;
    let entry:String=sqlx::query_scalar("insert into private.receivable_credit(invoice_id,organisation_id,registered_by,reference,issued_on,currency,amount,reason,document_id,document_version_id,document_sha256)
 values($1::text::uuid,$2::text::uuid,auth.uid(),$3,$4::text::date,$5,$6::text::numeric,$7,$8::text::uuid,$9::text::uuid,$10) returning id::text")
 .bind(&key).bind(text(&row,"organisation_id")?).bind(f.reference.trim_matches(' ')).bind(f.issued_on).bind(f.currency).bind(f.amount).bind(f.reason.trim_matches(' ')).bind(doc).bind(version).bind(hash).fetch_one(&mut *db).await?;
    finish(
        db,
        &request,
        command,
        "accounting.customer_credit_note_registered",
        &entry,
    )
    .await
}
