//! Accounting register. One source-specific scope is bound once per snapshot.
//! Paging and exports use the same validated, minor-unit invoice records.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, parse_uuid_bytes,
    period::{Cursor, bounded, utc},
    records::{cents, instant},
    settlement::fixed,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::BTreeMap;
pub(super) mod activity_dao;
mod approval;
pub(crate) mod browser;
pub(crate) mod claims;
mod customer_links {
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
}
mod dao;
pub(crate) mod evidence;
pub(crate) mod expenses;
pub(crate) mod exports;
pub(crate) mod journal;
pub(crate) mod payments;
mod register;

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

super::api_routes::api_routes! {
 ACCOUNTING_ROUTES,AccountingRequest,accounting;
    Browser(browser::Request),"invoice_browser_inputs",false,browser::snapshot;
    SessionList(evidence::List),"delivery_sessions",false,evidence::list;
    Session(evidence::Key),"delivery_session",false,evidence::one;
    SessionHistory(evidence::Key),"delivery_history",false,evidence::history;
    SaveDelivery(evidence::write::Draft),"save_delivery_draft",true,evidence::write::draft;
    SubmitDelivery(evidence::write::Request),"submit_delivery",true,evidence::write::submit;
    ReviewDelivery(evidence::write::Review),"review_delivery",true,evidence::write::review;
    CustomerDelivery(evidence::write::Request),"confirm_customer_delivery",true,evidence::write::customer;
    Review(payments::Review),"review_invoice",true,payments::review;
    Labels(payments::Labels),"set_invoice_labels",true,payments::labels;
    Pay(payments::Payment),"record_invoice_payment",true,payments::pay;
    Void(payments::Void),"void_invoice_payment",true,payments::void;
    ExpenseAction(expenses::write::Input),"lecturer_expense_action",true,expenses::write::execute;
    ExpenseReport(expenses::Filters),"lecturer_expense_report",false,expenses::report;
    ExpenseOptions(Empty),"lecturer_expense_options",false,expenses::options;
    ExpenseInvoices(expenses::Key),"lecturer_expense_invoices",false,expenses::invoices;
    Claims(claims::Input),"accounting_customer_claims_page",false,claims::read;
    Journal(journal::Range),"accounting_settlement_journal",false,journal::read;
    WithExpenses(journal::Range),"accounting_settlement_with_expenses",false,journal::with_expenses;
    Snapshot(exports::Read),"accounting_export",false,exports::read;
    Export(exports::Create),"create_accounting_export",true,exports::create;
 Access(Empty),"accounting_access",false,access;
 Invoices(List),"accounting_invoices",false,list;
 Search(Search),"accounting_invoice_search",false,search;
 Notes(Notes),"accounting_customer_credit_notes",false,notes;
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AccountingEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AccountingInvoiceSource"))]
#[serde(rename_all = "snake_case")]
pub(crate) enum Source {
    #[default]
    Own,
    LecturerAll,
    Customer,
    Company,
}
impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Own => "own",
            Self::LecturerAll => "lecturer_all",
            Self::Customer => "customer",
            Self::Company => "company",
        }
    }
    fn customer(self) -> bool {
        matches!(self, Self::Company | Self::Customer)
    }
    async fn bind(self, db: &mut PgConnection) -> Result<bool> {
        let (finance, gross) = dao::permissions(db).await?;
        if self == Self::LecturerAll && !finance {
            return Err(DENIED);
        }
        local_context!(db, "register_source" => self.name()).await?;
        Ok(self == Self::Customer && gross)
    }
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn default_limit() -> i64 {
    40
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AccountingInvoicesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct List {
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<Source>", optional))]
    p_source: Source,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_at: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i64>", optional))]
    p_limit: i64,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AccountingInvoiceSearchInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    p_source: Source,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_at: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i64>", optional))]
    p_limit: i64,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "AccountingCustomerCreditNotesInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Notes {
    p_invoice_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_at: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i64>", optional))]
    p_limit: i64,
}
fn pattern(s: &str) -> Result<String> {
    let s = s.trim();
    if s.chars().count() > 100 || s.contains('\0') {
        return Err(BAD);
    }
    Ok(crate::invoice_repository::builder::literal_pattern(s))
}
#[cfg(test)]
#[test]
fn search_treats_wildcards_and_escape_characters_literally() {
    assert_eq!(pattern(r" 50%!_\test ").unwrap(), r"%50\%!\_\\test%");
    assert_eq!(pattern("").unwrap(), "%%");
    assert!(pattern(&"a".repeat(101)).is_err());
}
async fn access(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (finance, gross, membership, management, jobs, companies) = dao::access(db).await?;
    let member = membership.is_some();
    let manager = management && jobs && companies;
    Ok(
        json!({"can_export_all_lecturers":finance,"can_manage_customer_invoices":gross,"can_export_customer":gross||member,"can_review_company_invoice_intakes":gross||manager}),
    )
}
async fn list(db: &mut PgConnection, p: List) -> Result<Value> {
    search(
        db,
        Search {
            p_source: p.p_source,
            p_search: String::new(),
            p_before_at: p.p_before_at,
            p_before_id: p.p_before_id,
            p_limit: p.p_limit,
        },
    )
    .await
}
async fn search(db: &mut PgConnection, p: Search) -> Result<Value> {
    let cursor = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 100)?;
    let src = p.p_source;
    src.bind(db).await?;
    let mut keys = dao::search(db, src.customer(), pattern(&p.p_search)?, &cursor).await?;
    let more = keys.len() > cursor.limit as usize;
    keys.truncate(cursor.limit as usize);
    let items = register::load(db, src, &keys, true).await?;
    Ok(json!({"items":items,"has_more":more}))
}
async fn notes(db: &mut PgConnection, p: Notes) -> Result<Value> {
    let key = id(&p.p_invoice_id)?;
    let cursor = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 100)?;
    if !Source::Customer.bind(db).await?
        || crate::invoice_repository::row_dao::register_customer(&key)
            .optional(&mut *db)
            .await?
            .is_none()
    {
        return Err(DENIED);
    }
    let rows = dao::notes(db, &key, &cursor).await?;
    let mut items = vec![];
    for r in rows.iter().take(cursor.limit as usize) {
        let s = |i: usize| r.try_get::<&str, _>(i);
        items.push(json!({"id":s(0)?,"invoice_id":key,"reference":s(1)?,"issued_on":s(2)?,"currency":s(3)?,"amount":s(4)?,"reason":s(5)?,"document_id":s(6)?,"document_version_id":s(7)?,"document_sha256":s(8)?,"created_at":instant(s(9)?)?}));
    }
    Ok(json!({"has_more":rows.len()>items.len(),"items":items}))
}
