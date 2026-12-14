//! Accounting register. One source-specific scope is bound once per snapshot.
//! Paging and exports use the same validated, minor-unit invoice records.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, parse_uuid_bytes,
    period::{bounded, utc},
    records::{cents, instant},
    settlement::fixed,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::BTreeMap;
mod claims;
mod evidence;
mod expenses;
mod exports;
mod journal;
mod payments;
mod register;

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

super::api_routes::api_routes! {
 ACCOUNTING_ROUTES,AccountingRequest,accounting;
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
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
enum Source {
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
        let (finance, gross): (bool, bool) =
            sqlx::query_as("select finance,gross from private.analytics_actor")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        if self == Self::LecturerAll && !finance {
            return Err(DENIED);
        }
        sqlx::query("select set_config('luminovia.register_source',$1,true)")
            .bind(self.name())
            .execute(db)
            .await?;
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
#[serde(deny_unknown_fields)]
struct List {
    #[serde(default)]
    p_source: Source,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    p_limit: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    p_source: Source,
    #[serde(default)]
    p_search: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    p_limit: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Notes {
    p_invoice_id: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    p_limit: i64,
}
struct Cursor {
    at: Option<String>,
    key: Option<String>,
    limit: i64,
}
impl Cursor {
    fn new(at: Option<String>, key: Option<String>, limit: i64, max: i64) -> Result<Self> {
        if at.is_some() != key.is_some() || !(1..=max).contains(&limit) {
            return Err(BAD);
        }
        let at = at
            .map(|s| s.parse::<jiff::Timestamp>().map(utc).map_err(|_| BAD))
            .transpose()?;
        Ok(Self {
            at,
            key: key.as_deref().map(id).transpose()?,
            limit,
        })
    }
}
fn pattern(s: &str) -> Result<String> {
    let s = s.trim();
    if s.chars().count() > 100 || s.contains('\0') {
        return Err(BAD);
    }
    Ok(format!(
        "%{}%",
        s.replace('!', "!!").replace('%', "!%").replace('_', "!_")
    ))
}
async fn access(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (finance,gross,member,manager):(bool,bool,bool,bool)=sqlx::query_as("select a.finance,a.gross,exists(select from private.dashboard_memberships),c.management and c.jobs and c.companies from private.analytics_actor a cross join private.catalogue_actor c").fetch_optional(db).await?.ok_or(DENIED)?;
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
    let sql = if src.customer() {
        "select id::text from private.register_customer i where ($1::text is null or (i.created_at,i.id)<($1::text::timestamptz,$2::text::uuid)) and (number ilike $3 escape '!' or organisation_name ilike $3 escape '!') order by i.created_at desc,i.id desc limit $4"
    } else {
        "select id::text from private.register_lecturer i where ($1::text is null or (i.created_at,i.id)<($1::text::timestamptz,$2::text::uuid)) and number ilike $3 escape '!' order by i.created_at desc,i.id desc limit $4"
    };
    let mut keys: Vec<String> = sqlx::query_scalar(sql)
        .bind(cursor.at)
        .bind(cursor.key)
        .bind(pattern(&p.p_search)?)
        .bind(cursor.limit + 1)
        .fetch_all(&mut *db)
        .await?;
    let more = keys.len() > cursor.limit as usize;
    keys.truncate(cursor.limit as usize);
    let items = register::load(db, src, &keys, true).await?;
    Ok(json!({"items":items,"has_more":more}))
}
async fn notes(db: &mut PgConnection, p: Notes) -> Result<Value> {
    let key = id(&p.p_invoice_id)?;
    let cursor = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 100)?;
    if !Source::Customer.bind(db).await?
        || sqlx::query("select id from private.register_customer where id=$1::text::uuid")
            .bind(&key)
            .fetch_optional(&mut *db)
            .await?
            .is_none()
    {
        return Err(DENIED);
    }
    let rows=sqlx::query("select id::text,reference,issued_on::text,currency,amount::text,reason,document_id::text,document_version_id::text,document_sha256,created_at::text from private.register_notes n where n.invoice_id=$1::text::uuid and ($2::text is null or (n.created_at,n.id)<($2::text::timestamptz,$3::text::uuid)) order by n.created_at desc,n.id desc limit $4")
 .bind(&key).bind(cursor.at).bind(cursor.key).bind(cursor.limit+1).fetch_all(db).await?;
    let mut items = vec![];
    for r in rows.iter().take(cursor.limit as usize) {
        let s = |i: usize| r.try_get::<&str, _>(i);
        items.push(json!({"id":s(0)?,"invoice_id":key,"reference":s(1)?,"issued_on":s(2)?,"currency":s(3)?,"amount":s(4)?,"reason":s(5)?,"document_id":s(6)?,"document_version_id":s(7)?,"document_sha256":s(8)?,"created_at":instant(s(9)?)?}));
    }
    Ok(json!({"has_more":rows.len()>items.len(),"items":items}))
}
