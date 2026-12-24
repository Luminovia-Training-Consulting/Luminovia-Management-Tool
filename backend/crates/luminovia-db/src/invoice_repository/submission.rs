//! Lecturer invoice submissions. Accepted terms, approved amounts, due dates
//! and payment credits are derived from the locked claim or approval.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, framework::invoice_cases,
    parse_uuid_bytes, preferences::series, pricing::money, records::cents, settlement::decimal,
};
use jiff::{Timestamp, civil::Date};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod dao;
mod eligibility;
mod persist;
mod write_dao;
pub use write_dao::{invoice_create_statement, invoice_item_statement};
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
 SUBMISSION_ROUTES,SubmissionRequest,submission;
 Standard(Standard),"submit_invoice",true,standard;
 Exception(Exception),"submit_exception_invoice",true,exception;
 Series(Series),"submit_invoice_series_entry",true,entry;
 Receipt(Receipt),"expense_receipt_download",false,receipt;
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ExpenseReceiptDownloadInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Receipt {
    p_expense_id: String,
    p_version_id: String,
}
// The files service obtains this exact-version authorization before and
// after reading storage. Object paths and file bytes stay in that service.
async fn receipt(db: &mut PgConnection, q: Receipt) -> Result<Value> {
    let row = dao::receipt(db, &id(&q.p_expense_id)?, &id(&q.p_version_id)?).await?;
    let Some(r) = row else { return Ok(Value::Null) };
    let mime = r.try_get::<&str, _>("mime_type")?;
    let size = r.try_get::<i64, _>("size_bytes")?;
    let sha = r.try_get::<&str, _>("sha256")?;
    if !super::billing_upload::valid_receipt(mime, size, sha) {
        return Ok(Value::Null);
    }
    Ok(json!({
        "version_id":text(&r,"version_id")?,
        "name":text(&r,"original_name")?,
        "mime_type":mime,"size_bytes":size,"sha256":sha
    }))
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text(r: &PgRow, key: &str) -> Result<String> {
    Ok(r.try_get(key)?)
}
fn date(s: &str) -> Result<Date> {
    let date = s.parse::<Date>().map_err(|_| BAD)?;
    if date.to_string() != s || date.year() <= 0 {
        return Err(BAD);
    }
    Ok(date)
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SubmitInvoiceInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Standard {
    p_client_id: String,
    p_number: String,
    p_document_version_id: String,
    p_issued_on: String,
    p_claim_ids: Vec<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_due_on: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SubmitExceptionInvoiceInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Exception {
    p_client_id: String,
    p_number: String,
    p_document_version_id: String,
    p_issued_on: String,
    p_exception_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SubmitInvoiceSeriesEntryInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Series {
    p_client_id: String,
    p_number: String,
    p_document_version_id: String,
    p_issued_on: String,
    p_approval_id: String,
}

enum Source {
    Claims { ids: Vec<String>, due: String },
    Exception(String),
    Series(String),
}
struct Request {
    number: String,
    version: String,
    issued: String,
    client: String,
    source: Source,
}
struct Item {
    claim: String,
    amendment: Option<String>,
    interim: bool,
    authority: super::invoice_item::Authority,
}
struct Invoice {
    amount: i128,
    currency: String,
    due: String,
    items: Vec<Item>,
    credits: Vec<String>,
    audit: Value,
}

async fn standard(db: &mut PgConnection, q: Standard) -> Result<Value> {
    let issued = date(&q.p_issued_on)?;
    let due = match q.p_due_on {
        Some(s) => date(&s)?,
        None => issued
            .checked_add(jiff::Span::new().days(30))
            .map_err(|_| BAD)?,
    };
    if due < issued || !(1..=50).contains(&q.p_claim_ids.len()) {
        return Err(BAD);
    }
    let mut ids = q
        .p_claim_ids
        .iter()
        .map(|s| id(s))
        .collect::<Result<Vec<_>>>()?;
    ids.sort_unstable();
    if ids.windows(2).any(|p| p[0] == p[1]) {
        return Err(BAD);
    }
    submit(
        db,
        q.p_number,
        q.p_document_version_id,
        q.p_issued_on,
        q.p_client_id,
        Source::Claims {
            ids,
            due: due.to_string(),
        },
    )
    .await
}
async fn exception(db: &mut PgConnection, q: Exception) -> Result<Value> {
    submit(
        db,
        q.p_number,
        q.p_document_version_id,
        q.p_issued_on,
        q.p_client_id,
        Source::Exception(id(&q.p_exception_id)?),
    )
    .await
}
async fn entry(db: &mut PgConnection, q: Series) -> Result<Value> {
    submit(
        db,
        q.p_number,
        q.p_document_version_id,
        q.p_issued_on,
        q.p_client_id,
        Source::Series(id(&q.p_approval_id)?),
    )
    .await
}

async fn submit(
    db: &mut PgConnection,
    number: String,
    version: String,
    issued: String,
    client: String,
    source: Source,
) -> Result<Value> {
    let number = number.trim_matches(' ').to_owned();
    if !(1..=80).contains(&number.chars().count()) {
        return Err(BAD);
    }
    date(&issued)?;
    let req = Request {
        number,
        version: id(&version)?,
        issued,
        client: id(&client)?,
        source,
    };
    let approval = match &req.source {
        Source::Claims { .. } => "",
        Source::Exception(s) | Source::Series(s) => s.as_str(),
    };
    local_context!(&mut *db,
        "submission_client" => &req.client,
        "submission_version" => &req.version,
        "submission_approval" => approval,
    )
    .await?;
    dao::lock_actor(db).await?;
    // An exact retry is confirmed before consulting today's schedule or PDF.
    if let Some(previous) = persist::previous(db, &req).await? {
        return Ok(Value::String(previous));
    }
    let invoice = match &req.source {
        Source::Claims { ids, due } => eligibility::ordinary(db, ids, due).await?,
        Source::Exception(approval) => eligibility::approved(db, approval, false).await?,
        Source::Series(approval) => eligibility::approved(db, approval, true).await?,
    };
    dao::lock_pdf(db).await?;
    let (invoice_used, credit_used, intake) = dao::evidence(db).await?;
    if invoice_used || credit_used || matches!(intake.as_deref(), Some("pending" | "approving")) {
        return Err(STALE);
    }
    persist::insert(db, &req, invoice).await
}
