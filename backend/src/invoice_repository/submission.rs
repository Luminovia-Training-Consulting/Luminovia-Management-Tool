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
mod eligibility;
mod persist;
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
#[serde(deny_unknown_fields)]
struct Receipt {
    p_expense_id: String,
    p_version_id: String,
}
// The files service obtains this exact-version authorization before and
// after reading storage. Object paths and file bytes stay in that service.
async fn receipt(db: &mut PgConnection, q: Receipt) -> Result<Value> {
    let row=sqlx::query("select version_id::text,original_name,mime_type,size_bytes::bigint,sha256 from private.submission_receipt
 where id=$1::text::uuid and version_id=$2::text::uuid")
 .bind(id(&q.p_expense_id)?).bind(id(&q.p_version_id)?).fetch_optional(db).await?;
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

macro_rules! submission_args{
 ($name:ident,$($field:ident:$ty:ty),+)=>{
 #[derive(Deserialize)]
 #[serde(deny_unknown_fields)]
 struct $name{p_client_id:String,p_number:String,p_document_version_id:String,p_issued_on:String,$($field:$ty),+}
 }
}
submission_args!(Standard,p_claim_ids:Vec<String>,p_due_on:Option<String>);
submission_args!(Exception,p_exception_id:String);
submission_args!(Series,p_approval_id:String);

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
    sqlx::query("select set_config('luminovia.submission_client',$1,true),set_config('luminovia.submission_version',$2,true),set_config('luminovia.submission_approval',$3,true)")
 .bind(&req.client).bind(&req.version).bind(approval).execute(&mut *db).await?;
    // Keep the profile row lock and the historical actor-then-invoice
    // advisory lock order, but acquire all three in one database roundtrip.
    let _: String = sqlx::query_scalar(
        "with actor as materialized (
            select id::text from private.submission_lock_profile for share
         ), actor_lock as materialized (
            select pg_advisory_xact_lock(hashtextextended(id,0)) held from actor
         ), invoice_lock as materialized (
            select pg_advisory_xact_lock(hashtextextended('invoice:'||id,0)) held
            from actor cross join actor_lock
         )
         select actor.id from actor cross join invoice_lock",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    // An exact retry is confirmed before consulting today's schedule or PDF.
    if let Some(previous) = persist::previous(db, &req).await? {
        return Ok(Value::String(previous));
    }
    let invoice = match &req.source {
        Source::Claims { ids, due } => eligibility::ordinary(db, ids, due).await?,
        Source::Exception(approval) => eligibility::approved(db, approval, false).await?,
        Source::Series(approval) => eligibility::approved(db, approval, true).await?,
    };
    // Match customer registration's document-before-version lock order.
    // Materialize the single owned PDF before taking its version lock,
    // independent of the planner's join order and without an extra trip.
    sqlx::query(
        "with locked_pdf as materialized (
             select d.id from private.submission_lock_pdf d
             join private.submission_lock_version requested on requested.document_id=d.id
             for share of d
         )
         select v.id from locked_pdf d
         join private.submission_lock_version v on v.document_id=d.id
         for share of v",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    // Only the exact, owned PDF is visible here. Never expose another
    // organisation's invoice number, amount, intake identifier or reason.
    let use_state = sqlx::query(
        "select customer_invoice,customer_credit,intake_status from private.submission_evidence",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if use_state.try_get::<bool, _>("customer_invoice")?
        || use_state.try_get::<bool, _>("customer_credit")?
        || matches!(
            use_state.try_get::<Option<&str>, _>("intake_status")?,
            Some("pending" | "approving")
        )
    {
        return Err(STALE);
    }
    persist::insert(db, &req, invoice).await
}
