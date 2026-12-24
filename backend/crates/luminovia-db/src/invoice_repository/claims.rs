//! Customer receivables. Money is exact in minor units. Each write, its
//! idempotency receipt and the matching audit event share one transaction.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments,
    canonical::canonical,
    parse_uuid_bytes,
    period::{Cursor, bounded, stamp, utc},
    records::{cents, instant},
    settlement::decimal,
};
use jiff::{Timestamp, civil::Date};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod commerce;
pub use commerce::commerce_signature;
pub(crate) mod intake;
pub(crate) mod ledger;
mod ledger_dao;
pub(crate) mod movements;
pub(crate) mod register;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

super::api_routes::api_routes! {
 CLAIMS_ROUTES,ClaimsRequest,claims;
 All(Empty),"accounting_customer_claims",false,ledger::all;
 Agreements(ledger::Company),"company_invoice_intake_candidates",false,ledger::agreements;
 Candidates(ledger::Page),"company_invoice_intake_candidates_page",false,ledger::page;
 Intakes(intake::List),"company_invoice_intakes",false,intake::list;
 Submit(intake::Submit),"submit_company_invoice_intake",true,intake::submit;
 Review(intake::Review),"review_company_invoice_intake",true,intake::review;
 Register(register::New),"register_customer_invoice",true,register::invoice;
 Note(register::Credit),"register_customer_credit_note",true,register::credit;
 Apply(movements::Apply),"apply_customer_invoice_credit_note",true,movements::apply;
 Unapply(movements::Unapply),"reverse_customer_invoice_credit_note",true,movements::unapply;
 Pay(movements::Pay),"record_customer_invoice_payment",true,movements::pay;
 Reverse(movements::Reverse),"reverse_customer_invoice_payment",true,movements::reverse;
 Refund(movements::Refund),"record_customer_invoice_refund",true,movements::refund;
 Cancel(movements::Cancel),"reverse_customer_invoice_refund",true,movements::cancel;
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ClaimsEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn digest(v: &Value) -> String {
    luminovia_domain::hex::encode_lower(&Sha256::digest(canonical(v).as_bytes()))
}
fn money(s: &str) -> Result<i128> {
    if !s
        .split_once('.')
        .is_some_and(|(a, b)| a.len() <= 10 && b.len() == 2)
    {
        return Err(BAD);
    }
    let n = cents(s).map_err(|_| BAD)?;
    if n <= 0 {
        return Err(BAD);
    }
    Ok(i128::from(n))
}
fn valid(s: &str, min: usize, max: usize) -> bool {
    !s.contains('\0') && (min..=max).contains(&s.trim_matches(' ').chars().count())
}
fn date(s: &str) -> Result<Date> {
    let d = s.parse::<Date>().map_err(|_| BAD)?;
    if s.len() != 10 || d.to_string() != s || d.year() < 1 {
        return Err(BAD);
    }
    Ok(d)
}
async fn require(db: &mut PgConnection, q: crate::invoice_repository::row_dao::Rows) -> Result<()> {
    q.optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn scope(
    db: &mut PgConnection,
    org: Option<&str>,
    key: Option<&str>,
    write: bool,
) -> Result<()> {
    local_context!(&mut *db,
        "bill_org" => org.unwrap_or(""),
        "bill_key" => key.unwrap_or(""),
    )
    .await?;
    require(
        db,
        if write {
            crate::invoice_repository::row_dao::receivable_actor_lock_share()
        } else {
            crate::invoice_repository::row_dao::receivable_actor()
        },
    )
    .await
}
async fn audit(db: &mut PgConnection, action: &str, key: &str) -> Result<()> {
    crate::invoice_repository::journal_dao::receivable_audit(db, action, key).await?;
    Ok(())
}
async fn retry(db: &mut PgConnection, request: &str, command: &Value) -> Result<Option<Value>> {
    crate::invoice_repository::context_dao::Lock::actor("accounting-actor:", "")
        .acquire(&mut *db)
        .await?;
    let prior: Option<(String, String)> =
        crate::invoice_repository::projection_dao::receivable_operations_for_request_id(request)
            .record_optional(db)
            .await?;
    let Some((payload, result)) = prior else {
        return Ok(None);
    };
    let mut old = parse(&payload)?;
    for field in ["paid_at", "refunded_at"] {
        if let (Some(a), Some(b)) = (old[field].as_str(), command[field].as_str())
            && a.parse::<Timestamp>()
                .is_ok_and(|at| b.parse::<Timestamp>().ok() == Some(at))
        {
            old[field] = command[field].clone();
        }
    }
    if old != *command {
        return Err(BAD);
    }
    Ok(Some(parse(&result)?))
}
async fn finish(
    db: &mut PgConnection,
    request: &str,
    command: Value,
    action: &str,
    key: &str,
) -> Result<Value> {
    let result = json!({"id":key});
    crate::invoice_repository::insert_dao::receivable_operations(
        &mut *db,
        request,
        &command.to_string(),
        &result.to_string(),
    )
    .await?;
    audit(db, action, key).await?;
    Ok(result)
}
