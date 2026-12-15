//! Reconcile an assignment without allocating a grouped customer bill twice.
use super::{
    Balance, Deserialize, Entry, InvoiceRepository, InvoiceSession, MAX_PAYMENTS, PgRow, ReadError,
    Row, Value, bounded, cents, json, parse_uuid_bytes,
};
use crate::invoice_repository::period::{elapsed, stamp};
use sqlx::PgConnection;
use std::collections::{BTreeMap, HashMap, HashSet};
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReconcileRequest {
    p_claim_id: String,
}
impl ReconcileRequest {
    pub fn parse(body: &[u8]) -> Option<Self> {
        let mut v: Self = super::super::arguments(body)?;
        parse_uuid_bytes(&v.p_claim_id).ok()?;
        v.p_claim_id.make_ascii_lowercase();
        Some(v)
    }
}
pub(in crate::invoice_repository) fn decimal(n: i128) -> String {
    let sign = if n < 0 { "-" } else { "" };
    format!(
        "{}{}.{:02}",
        sign,
        n.unsigned_abs() / 100,
        n.unsigned_abs() % 100
    )
}
fn amount(raw: &str) -> Result<i128, ReadError> {
    Ok(i128::from(cents(raw)?))
}
fn minutes(start: &str, end: &str) -> Result<i64, ReadError> {
    let duration = elapsed(stamp(start)?, stamp(end)?);
    if duration < 0 {
        return Err(ReadError::Invalid);
    }
    Ok(duration / 60_000_000)
}
fn hours(facts: &Facts, out: &mut Value) -> Result<(), ReadError> {
    let mut recorded = None;
    let mut approved = None;
    let mut delivered = None;
    for r in &facts.times {
        let n = minutes(r.try_get(0)?, r.try_get(1)?)? - r.try_get::<i64, _>(2)?;
        if n < 0 {
            return Err(ReadError::Invalid);
        }
        *recorded.get_or_insert(0i64) += n;
        if r.try_get::<&str, _>(3)? == "approved" {
            *approved.get_or_insert(0i64) += n;
        }
    }
    for r in &facts.deliveries {
        let pair = r
            .try_get::<Option<&str>, _>(0)?
            .zip(r.try_get::<Option<&str>, _>(1)?);
        *delivered.get_or_insert(0i64) += pair
            .map(|(a, b)| minutes(a, b))
            .transpose()?
            .unwrap_or_default();
    }
    out["recorded_teaching_minutes"] = json!(recorded);
    out["approved_timesheet_minutes"] = json!(approved);
    out["delivered_minutes"] = json!(delivered);
    Ok(())
}
fn expenses(facts: &Facts) -> Result<Vec<Value>, ReadError> {
    let mut sums = BTreeMap::<String, (i128, i128)>::new();
    for row in &facts.expenses {
        let totals = sums.entry(row.try_get(0)?).or_default();
        let n = amount(row.try_get(1)?)?;
        totals.0 += n;
        if row.try_get::<&str, _>(2)? == "reimbursed" {
            totals.1 += n;
        }
    }
    Ok(sums.into_iter().map(|(currency,(approved,paid))|json!({"currency":currency,"approved":decimal(approved),"paid":decimal(paid),"outstanding":decimal(approved-paid)})).collect())
}
fn item_amount(r: &PgRow) -> Result<i128, ReadError> {
    if r.try_get::<Option<&str>, _>("exception_approval_id")?
        .is_some()
        || r.try_get::<Option<&str>, _>("series_approval_id")?
            .is_some()
    {
        amount(r.try_get("total")?)
    } else {
        amount(
            r.try_get::<Option<&str>, _>("amended")?
                .unwrap_or(r.try_get("base")?),
        )
    }
}
pub(in crate::invoice_repository) struct Bill {
    pub total: i128,
    pub paid: i128,
    pub items: Vec<(String, i128)>,
}
impl Bill {
    // Largest remainder allocation with UUID tie-breaking, no floating-point division.
    pub fn distribute(&self, mut credit: impl FnMut(&str, i128)) -> Result<(), ReadError> {
        if self.total == 0 || self.paid == 0 {
            return Ok(());
        }
        let mut left = self.paid;
        let mut shares = Vec::with_capacity(self.items.len());
        for (id, weight) in &self.items {
            let numerator = self.paid.checked_mul(*weight).ok_or(ReadError::Invalid)?;
            let base = numerator / self.total;
            left = left.checked_sub(base).ok_or(ReadError::Invalid)?;
            shares.push((std::cmp::Reverse(numerator % self.total), id, base));
        }
        shares.sort_unstable();

        for (index, (_, id, base)) in shares.into_iter().enumerate() {
            credit(id, base + i128::from((index as i128) < left));
        }
        Ok(())
    }
}
const TIMES: &str = "select starts_at::text,ends_at::text,break_minutes::bigint,state::text,claim_id::text from private.reconcile_time where claim_id=any($1::text[]::uuid[]) limit $2";
const DELIVERIES: &str = "select actual_start::text,actual_end::text,claim_id::text from private.reconcile_delivery where claim_id=any($1::text[]::uuid[]) limit $2";
const EXPENSES: &str = "select currency,approved_amount::text,state::text,claim_id::text from private.reconcile_expenses where claim_id=any($1::text[]::uuid[]) limit $2";
#[derive(Default)]
struct Facts {
    times: Vec<PgRow>,
    deliveries: Vec<PgRow>,
    expenses: Vec<PgRow>,
    bills: Vec<PgRow>,
    paid: i128,
    customer: Option<(PgRow, bool)>,
}
fn render(
    row: &PgRow,
    facts: &Facts,
    balances: &HashMap<String, Balance>,
) -> Result<Value, ReadError> {
    let id: &str = row.try_get("id")?;
    let currency: &str = row.try_get(0)?;
    let status: &str = row.try_get(1)?;
    let original = amount(row.try_get(2)?)?;
    let current = row
        .try_get::<Option<&str>, _>(3)?
        .map(amount)
        .transpose()?
        .unwrap_or(original);
    let gross = row
        .try_get::<Option<&str>, _>(5)?
        .or(row.try_get(4)?)
        .map(amount)
        .transpose()?;
    let compensation = if status == "cancelled" {
        row.try_get::<Option<&str>, _>(6)?
    } else {
        None
    };
    let mut data = json!({"claim_id":id,"currency":currency,"claim_status":status,"agreed_lecturer":decimal(current),
 "adjustment_lecturer":decimal(current-original),"agreed_customer":gross.map(decimal),"contract_margin":gross.map(|g|decimal(g-current)),
 "cancellation_compensation":compensation,"customer_invoice_id":null,"customer_invoice_number":null,"customer_invoice_grouped":null,
 "customer_invoiced":null,"customer_net_invoiced":null,"customer_received":null,"customer_retained":null,"customer_outstanding":null});

    hours(facts, &mut data)?;
    data["expenses"] = Value::Array(expenses(facts)?);
    let mut billed = 0;
    let mut invoices = vec![];
    for item in &facts.bills {
        if item.try_get::<&str, _>("currency")? != currency {
            continue;
        }
        let value = item_amount(item)?;
        billed += value;
        invoices.push(
            json!({"id":item.try_get::<&str,_>("id")?,"number":item.try_get::<&str,_>("number")?,
 "state":item.try_get::<&str,_>("status")?,"amount":decimal(value)}),
        );
    }
    let exists = !invoices.is_empty();
    data["lecturer_invoices"] = Value::Array(invoices);
    data["lecturer_invoiced"] = json!(exists.then(|| decimal(billed)));
    data["lecturer_paid"] = json!(exists.then(|| decimal(facts.paid)));
    data["lecturer_outstanding"] = json!(exists.then(|| decimal((billed - facts.paid).max(0))));
    if let Some((item, grouped)) = &facts.customer {
        let id: &str = item.try_get("id")?;
        data["customer_invoice_id"] = json!(id);
        data["customer_invoice_number"] = json!(item.try_get::<&str, _>("number")?);
        data["customer_invoice_grouped"] = json!(grouped);
        if !*grouped {
            let balance = balances.get(id).ok_or(ReadError::Invalid)?;
            data["customer_invoiced"] = json!(decimal(balance.original));
            data["customer_net_invoiced"] = json!(decimal(balance.net()));
            data["customer_received"] = json!(decimal(balance.received));
            data["customer_retained"] = json!(decimal(balance.retained()));
            data["customer_outstanding"] = json!(decimal(balance.outstanding()));
        }
    }
    Ok(data)
}
use crate::invoice_repository::period::{date, midnight, utc};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dates {
    p_from: String,
    p_through: String,
}
pub struct AssignmentExport {
    from: Date,
    through: Date,
}
impl AssignmentExport {
    pub fn parse(body: &[u8]) -> Option<Self> {
        let args: Dates = super::super::arguments(body)?;
        let from = date(&args.p_from)?;
        let through = date(&args.p_through)?;
        (through >= from && from.duration_until(through).as_secs() < 93 * 86400)
            .then_some(Self { from, through })
    }
}
pub(in crate::invoice_repository) const VERSIONS: &str = "select id::text,version from private.reconcile_versions where id=any($1::text[]::uuid[]) limit 50001";
pub(in crate::invoice_repository) const PRICES: &str = "select id::text,created_at::text,amendment_id::text from private.reconcile_prices where id=any($1::text[]::uuid[]) limit $2";
pub(in crate::invoice_repository) const CLAIMS:&str="select c.currency,c.status::text,c.total_amount::text,m.revised,c.gross_total_amount::text,p.gross_total_amount::text as revised_gross,c.compensation::text,c.gross,
 c.id::text,c.job_id::text,c.title,c.customer_name,c.display_name from private.reconcile_base c
 join unnest($1::text[]::uuid[],$2::integer[],$3::text[]::uuid[]) picked(claim_key,revision_number,price_id) on c.id=picked.claim_key
 left join private.reconcile_terms m on c.id=m.id and m.version=picked.revision_number
 left join private.reconcile_gross p on c.id=p.id and p.amendment_id=picked.price_id
 where (picked.revision_number is null or m.id is not null) and (picked.price_id is null or p.id is not null)
 order by c.title,c.id limit $4";

// Financial changes and lecturer terms have independent histories.
// For equal financial timestamps the lowest UUID wins, as before.
async fn claims(db: &mut PgConnection, ids: &[String]) -> Result<Vec<PgRow>, ReadError> {
    let versions =
        super::super::amendments::reduce(db, sqlx::query(VERSIONS).bind(ids), ids.len()).await?;
    if versions.len() != ids.len() {
        return Err(ReadError::Denied);
    }
    let mut prices = HashMap::<String, (Timestamp, std::cmp::Reverse<String>)>::new();
    for row in rows(db, PRICES, ids).await? {
        let id: String = row.try_get(0)?;
        let key = (stamp(row.try_get(1)?)?, std::cmp::Reverse(row.try_get(2)?));
        let current = prices.entry(id).or_insert_with(|| key.clone());
        if key > *current {
            *current = key
        }
    }
    let (keys, numbers): (Vec<_>, Vec<_>) = versions.into_iter().unzip();
    let price_ids: Vec<Option<String>> = keys
        .iter()
        .map(|id| prices.remove(id).map(|(_, std::cmp::Reverse(id))| id))
        .collect();
    if !prices.is_empty() {
        return Err(ReadError::Invalid);
    }
    bounded(
        sqlx::query(CLAIMS)
            .bind(keys)
            .bind(numbers)
            .bind(price_ids)
            .bind(LIMIT)
            .fetch_all(db)
            .await?,
    )
}
const SELECTED:&str="select distinct claim_id::text from private.reconcile_slots where starts_at<$2::text::timestamptz and ends_at>$1::text::timestamptz
 union all select c.id::text from private.reconcile_base c where c.created_at>=$1::text::timestamptz and c.created_at<$2::text::timestamptz
 and not exists(select from private.reconcile_slots s where s.claim_id=c.id) limit 1001";
const BILLS:&str="select id::text,claim_id::text,number,status::text,currency,total_amount::text as total,base_amount::text as base,amended,
 exception_approval_id::text,series_approval_id::text
 from private.reconcile_bills b where claim_id=any($1::text[]::uuid[]) order by b.created_at desc,b.id limit $2";
const ITEMS: &str =
    "select id::text,claim_id::text,total_amount::text as total,base_amount::text as base,amended,
 exception_approval_id::text,series_approval_id::text
 from private.reconcile_bills where id=any($1::text[]::uuid[]) limit $2";
const PAYMENTS: &str = "select invoice_id::text,amount::text from private.reconcile_payments where invoice_id=any($1::text[]::uuid[]) limit $2";
const CUSTOMER:&str="select item.claim_id::text,item.id::text,item.number,item.total_amount::text from private.reconcile_customer item
 join private.reconcile_base c on c.id=item.claim_id and c.currency=item.currency
 where item.claim_id=any($1::text[]::uuid[]) limit $2";

async fn rows(
    db: &mut PgConnection,
    query: &'static str,
    ids: &[String],
) -> Result<Vec<PgRow>, ReadError> {
    bounded(
        sqlx::query(query)
            .bind(ids)
            .bind(LIMIT)
            .fetch_all(db)
            .await?,
    )
}
fn target<'a>(
    facts: &'a mut HashMap<String, Facts>,
    r: &PgRow,
) -> Result<&'a mut Facts, ReadError> {
    facts
        .get_mut(r.try_get::<&str, _>("claim_id")?)
        .ok_or(ReadError::Invalid)
}
async fn payments(
    db: &mut PgConnection,
    ids: &[String],
    facts: &mut HashMap<String, Facts>,
) -> Result<(), ReadError> {
    let mut bills = HashMap::new();
    for r in rows(db, BILLS, ids).await? {
        let id: String = r.try_get("id")?;
        bills.entry(id).or_insert(Bill {
            total: amount(r.try_get("total")?)?,
            paid: 0,
            items: vec![],
        });
        target(facts, &r)?.bills.push(r);
    }
    if bills.is_empty() {
        return Ok(());
    }
    // Include every line of a shared invoice, even if its assignment falls
    // outside the export window. Only selected claims receive output rows.
    let keys: Vec<_> = bills.keys().cloned().collect();
    for r in rows(db, ITEMS, &keys).await? {
        let bill = bills
            .get_mut(r.try_get::<&str, _>("id")?)
            .ok_or(ReadError::Invalid)?;
        bill.items.push((r.try_get("claim_id")?, item_amount(&r)?));
    }
    for r in rows(db, PAYMENTS, &keys).await? {
        bills
            .get_mut(r.try_get::<&str, _>(0)?)
            .ok_or(ReadError::Invalid)?
            .paid += amount(r.try_get(1)?)?;
    }
    for bill in bills.into_values() {
        bill.distribute(|id, n| {
            if let Some(claim) = facts.get_mut(id) {
                claim.paid += n;
            }
        })?;
    }
    Ok(())
}

async fn customer_balances(
    db: &mut PgConnection,
    ids: &[String],
    facts: &mut HashMap<String, Facts>,
) -> Result<HashMap<String, Balance>, ReadError> {
    let mut balances = HashMap::new();
    // A claim can have several customer links. Preserve the lowest UUID
    // preference before loading the full item sets for the selected bills.
    let mut selected = HashMap::<String, (String, PgRow)>::new();
    for row in rows(db, CUSTOMER, ids).await? {
        let claim: &str = row.try_get("claim_id")?;
        let id: &str = row.try_get("id")?;
        if selected
            .get(claim)
            .is_none_or(|(best, _)| id < best.as_str())
        {
            selected.insert(claim.to_owned(), (id.to_owned(), row));
        }
    }
    if selected.is_empty() {
        return Ok(balances);
    }
    // An invoice remains grouped if any other assignment falls outside the
    // requested export, or has a different currency. Read all its item keys
    // in one bounded query, without duplicating the invoice amounts.
    let mut first = HashMap::<String, String>::new();
    for (claim, (id, _)) in &selected {
        first.entry(id.clone()).or_insert_with(|| claim.clone());
    }
    let keys: Vec<_> = first.keys().cloned().collect();
    let mut grouped = HashSet::new();
    let item_keys = "select id::text,claim_id::text from private.reconcile_customer where id=any($1::text[]::uuid[]) limit $2";
    for row in rows(db, item_keys, &keys).await? {
        let id: &str = row.try_get("id")?;
        if first.get(id).ok_or(ReadError::Invalid)? != row.try_get::<&str, _>("claim_id")? {
            grouped.insert(id.to_owned());
        }
    }
    for (id, r) in selected.into_values() {
        let f = target(facts, &r)?;
        let shared = grouped.contains(&id);
        if !shared {
            balances.insert(
                id,
                Balance {
                    original: amount(r.try_get("total_amount")?)?,
                    ..Default::default()
                },
            );
        }
        f.customer = Some((r, shared));
    }
    load_balances(db, &mut balances).await?;
    Ok(balances)
}

pub(in crate::invoice_repository) async fn load_balances(
    db: &mut PgConnection,
    balances: &mut HashMap<String, Balance>,
) -> Result<(), ReadError> {
    if balances.is_empty() {
        return Ok(());
    }
    let keys: Vec<_> = balances.keys().cloned().collect();
    for (kind, q) in [
        (
            Entry::Credit,
            "select invoice_id::text,amount::text,reverses_id::text from private.settlement_credits where invoice_id=any($1::text[]::uuid[]) limit $2",
        ),
        (
            Entry::Payment,
            "select invoice_id::text,amount::text,reverses_id::text from private.settlement_payments where invoice_id=any($1::text[]::uuid[]) limit $2",
        ),
        (
            Entry::Refund,
            "select invoice_id::text,amount::text,reverses_id::text from private.settlement_refunds where invoice_id=any($1::text[]::uuid[]) limit $2",
        ),
    ] {
        for r in rows(db, q, &keys).await? {
            let b = balances
                .get_mut(r.try_get::<&str, _>("invoice_id")?)
                .ok_or(ReadError::Invalid)?;
            kind.apply(&r, b)?;
        }
    }
    Ok(())
}

async fn report(db: &mut PgConnection, ids: &[String]) -> Result<Vec<Value>, ReadError> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let claims = claims(db, ids).await?;
    if claims.len() != ids.len() {
        return Err(ReadError::Denied);
    }
    let mut facts: HashMap<_, _> = ids
        .iter()
        .map(|id| (id.clone(), Facts::default()))
        .collect();
    for row in rows(db, TIMES, ids).await? {
        target(&mut facts, &row)?.times.push(row);
    }
    for row in rows(db, DELIVERIES, ids).await? {
        target(&mut facts, &row)?.deliveries.push(row);
    }
    for row in rows(db, EXPENSES, ids).await? {
        target(&mut facts, &row)?.expenses.push(row);
    }
    payments(db, ids, &mut facts).await?;
    let balances = if claims[0].try_get::<bool, _>("gross")? {
        customer_balances(db, ids, &mut facts).await?
    } else {
        HashMap::new()
    };
    let mut result = Vec::with_capacity(ids.len());
    for claim in claims {
        let id: &str = claim.try_get("id")?;
        let fact = facts.remove(id).ok_or(ReadError::Invalid)?;
        result.push(json!({"claim_id":id,"job_id":claim.try_get::<&str,_>("job_id")?,
 "title":claim.try_get::<&str,_>("title")?,"customer_name":claim.try_get::<&str,_>("customer_name")?,
 "lecturer_name":claim.try_get::<&str,_>("display_name")?,"finance":render(&claim,&fact,&balances)?}));
    }
    Ok(result)
}
impl InvoiceRepository {
    pub async fn reconcile(
        &self,
        session: InvoiceSession,
        request: ReconcileRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let mut tx = self
            .scoped(&session, true, "/rpc/assignment_finance_reconciliation")
            .await?;
        let mut row = report(&mut tx, &[request.p_claim_id])
            .await?
            .pop()
            .ok_or(ReadError::Denied)?;
        tx.commit().await?;
        serde_json::to_vec(&row["finance"].take()).map_err(|_| ReadError::Invalid)
    }
    pub async fn assignment_export(
        &self,
        session: InvoiceSession,
        range: AssignmentExport,
    ) -> Result<Vec<u8>, ReadError> {
        let mut tx = self
            .scoped(&session, true, "/rpc/assignment_finance_export")
            .await?;
        let now = Timestamp::now();
        let name: String =
            sqlx::query_scalar("select time_zone from private.analytics_actor where finance")
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(ReadError::Denied)?;
        let zone = TimeZone::get(&name).map_err(|_| ReadError::Invalid)?;
        let start = midnight(range.from, &zone)?;
        let end = midnight(
            range
                .through
                .tomorrow()
                .map_err(|_| ReadError::BadRequest)?,
            &zone,
        )?;
        let ids: Vec<String> = sqlx::query_scalar(SELECTED)
            .bind(start.to_string())
            .bind(end.to_string())
            .fetch_all(&mut *tx)
            .await?;
        if ids.len() > 1000 {
            return Err(ReadError::TooLarge);
        }
        let assignments = report(&mut tx, &ids).await?;
        tx.commit().await?;
        serde_json::to_vec(&json!({"schema_version":1,"from":range.from.to_string(),"through":range.through.to_string(),"time_zone":name,"generated_at":utc(now),"assignments":assignments})).map_err(|_|ReadError::Invalid)
    }
}
