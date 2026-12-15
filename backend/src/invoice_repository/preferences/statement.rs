//! Civil-date statements are selected by the first non-superseded session.
//! Load complete invoices to allocate partial payments across period boundaries.
use super::{
    super::{
        MAX_PAYMENTS,
        canonical::canonical,
        ordered_rows::InvoiceRank,
        period::{bounded, date, elapsed, midnight, stamp},
        pricing::money,
        records::cents,
        settlement::Bill,
    },
    *,
};
use sha2::{Digest, Sha256};
use sqlx::postgres::PgRow;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    p_from: String,
    p_until: String,
    #[serde(default)]
    p_all: bool,
    #[serde(default)]
    p_render_lines: bool,
}
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;
type Dates = BTreeMap<String, (Timestamp, Timestamp)>;
async fn window(
    db: &mut PgConnection,
    from: Timestamp,
    until: Timestamp,
    all: bool,
) -> Result<Dates> {
    let mut dates = Dates::new();
    let slots=bounded(sqlx::query("select s.claim_id::text,s.starts_at::text,s.ends_at::text from private.earning_session_inputs s
 where s.superseded is null and s.claim_id in (
 select x.claim_id from private.earning_session_inputs x join private.earning_base c on c.claim_id=x.claim_id
 where x.superseded is null and x.starts_at >= $1::text::timestamptz and x.starts_at < $2::text::timestamptz and ($3 or c.lecturer_id=auth.uid())) limit $4")
 .bind(utc(from)).bind(utc(until)).bind(all).bind(LIMIT).fetch_all(db).await?)?;
    for row in slots {
        let begin = stamp(row.try_get(1)?)?;
        let end = stamp(row.try_get(2)?)?;
        dates
            .entry(row.try_get(0)?)
            .and_modify(|(a, b)| {
                *a = (*a).min(begin);
                *b = (*b).max(end);
            })
            .or_insert((begin, end));
    }
    dates.retain(|_, (first, _)| *first >= from && *first < until);
    if dates.len() > 1000 {
        return Err(ReadError::TooLarge);
    }
    Ok(dates)
}
#[derive(Default)]
struct Payment {
    current: Option<(InvoiceRank, PgRow)>,
    series: i128,
    paid: i128,
    reserved: bool,
}
macro_rules! invoices {($condition:literal)=>{concat!("select id::text,claim_id::text,number,status::text,total_amount::text,due_on::text,series_approval_id::text,exception_approval_id::text,kind::text,gross_amount::text,base_amount::text,amended,interim,created_at::text from private.statement_invoices", $condition)}}
async fn payments(db: &mut PgConnection, keys: &[String]) -> Result<BTreeMap<String, Payment>> {
    let mut ledger = BTreeMap::<String, Payment>::new();
    if keys.is_empty() {
        return Ok(ledger);
    }
    for key in bounded(sqlx::query_scalar("select claim_id::text from private.statement_reservations where claim_id=any($1::text[]::uuid[]) limit $2").bind(keys).bind(LIMIT).fetch_all(&mut *db).await?)? {
   ledger.entry(key).or_default().reserved=true;
 }
    let mut bills = BTreeMap::new();
    let query = invoices!(" where claim_id=any($1::text[]::uuid[]) limit $2");
    for row in bounded(
        sqlx::query(query)
            .bind(keys)
            .bind(LIMIT)
            .fetch_all(&mut *db)
            .await?,
    )? {
        let line = ledger.entry(row.try_get(1)?).or_default();
        let total = i128::from(cents(row.try_get(4)?)?);
        if row.try_get::<Option<&str>, _>(6)?.is_some() {
            line.series += total;
        }
        if matches!(row.try_get::<&str, _>(3)?, "cancelled" | "rejected") {
            continue;
        }
        bills.entry(row.try_get::<String, _>(0)?).or_insert(Bill {
            total,
            paid: 0,
            items: vec![],
        });
        let rank = InvoiceRank::read(&row)?;
        if line.current.as_ref().is_none_or(|(best, _)| rank < *best) {
            line.current = Some((rank, row));
        }
    }
    if bills.is_empty() {
        return Ok(ledger);
    }
    let ids: Vec<_> = bills.keys().cloned().collect();
    let query = invoices!(" where id=any($1::text[]::uuid[]) limit $2");
    for row in bounded(
        sqlx::query(query)
            .bind(&ids)
            .bind(LIMIT)
            .fetch_all(&mut *db)
            .await?,
    )? {
        let bill = bills.get_mut(row.try_get::<&str, _>(0)?).ok_or(INVALID)?;
        let weight = if row.try_get::<Option<&str>, _>(6)?.is_some()
            || row.try_get::<Option<&str>, _>(7)?.is_some()
        {
            bill.total
        } else {
            i128::from(cents(
                row.try_get::<Option<&str>, _>(11)?
                    .unwrap_or(row.try_get(10)?),
            )?)
        };
        bill.items.push((row.try_get(1)?, weight));
    }
    for row in bounded(sqlx::query("select invoice_id::text,amount::text from private.statement_payments where invoice_id=any($1::text[]::uuid[]) limit $2").bind(&ids).bind(LIMIT).fetch_all(db).await?)?{
  bills.get_mut(row.try_get::<&str,_>(0)?).ok_or(INVALID)?.paid+=i128::from(cents(row.try_get(1)?)?);
 }
    for bill in bills.into_values() {
        bill.distribute(|id, n| {
            if let Some(line) = ledger.get_mut(id) {
                line.paid += n;
            }
        })?;
    }
    Ok(ledger)
}
async fn minutes(db: &mut PgConnection, ids: &[String], all: bool) -> Result<Vec<Value>> {
    let mut minutes = BTreeMap::<String, i64>::new();
    for r in bounded(sqlx::query("select claim_id::text,starts_at::text,ends_at::text,break_minutes::bigint from private.statement_time where claim_id=any($1::text[]::uuid[]) and ($2 or lecturer_id=auth.uid()) limit $3").bind(ids).bind(all).bind(LIMIT).fetch_all(db).await?)?{
   let duration=elapsed(stamp(r.try_get(1)?)?,stamp(r.try_get(2)?)?);
   *minutes.entry(r.try_get(0)?).or_default()+=duration.div_euclid(60_000_000)-r.try_get::<i64,_>(3)?;
 }
    Ok(minutes
        .into_iter()
        .map(|(claim_id, n)| json!({"claim_id":claim_id,"minutes":n}))
        .collect())
}
#[derive(Default)]
struct Total {
    expected: i128,
    completed: i128,
    invoiced: i128,
    paid: i128,
}
pub(in crate::invoice_repository) const VERSIONS: &str = "select claim_id::text,version from private.earning_versions where claim_id=any($1::text[]::uuid[]) and ($2 or lecturer_id=auth.uid()) limit 50001";
pub(in crate::invoice_repository) const CLAIMS: &str = "select claim_id::text,lecturer_id::text,lecturer_name,title,customer_name,status::text,amount::text,rate_unit::text,total_amount::text,currency,revised_amount,revised_unit,revised_total,created_at::text from private.earning_base
 join unnest($1::text[]::uuid[],$3::integer[]) picked(k,rev) on claim_id=picked.k
 left join private.earning_terms m on claim_id=m.amended_claim and m.version=picked.rev
 where (picked.rev is null or m.version is not null) and ($2 or lecturer_id=auth.uid()) limit 1001";
pub(super) async fn read(db: &mut PgConnection, args: Input) -> Result<Value> {
    let me =
        sqlx::query("select a.finance,a.time_zone,a.display_name from private.analytics_actor a")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(ReadError::Denied)?;
    if args.p_all && !me.try_get::<bool, _>(0)? {
        return Err(ReadError::Denied);
    }
    let name: &str = me.try_get(1)?;
    let zone = jiff::tz::TimeZone::get(name).map_err(|_| INVALID)?;
    let now = jiff::Timestamp::now();
    let from = date(&args.p_from).ok_or(BAD)?;
    let until = date(&args.p_until).ok_or(BAD)?;
    if until <= from || from.duration_until(until).as_secs() > 93 * 86400 {
        return Err(BAD);
    }
    let dates = window(
        db,
        midnight(from, &zone)?,
        midnight(until, &zone)?,
        args.p_all,
    )
    .await?;
    let keys: Vec<_> = dates.keys().cloned().collect();
    let mut ledger = payments(db, &keys).await?;
    let mut entries = BTreeMap::new();
    let mut totals = BTreeMap::<String, Total>::new();
    let heads = super::super::amendments::reduce(
        db,
        sqlx::query(VERSIONS).bind(&keys).bind(args.p_all),
        keys.len(),
    )
    .await?;
    if heads.len() != keys.len() {
        return Err(INVALID);
    }
    let (ids, versions): (Vec<_>, Vec<_>) = heads.into_iter().unzip();
    let claims = sqlx::query(CLAIMS)
        .bind(ids)
        .bind(args.p_all)
        .bind(versions)
        .fetch_all(&mut *db)
        .await?;
    if claims.len() != keys.len() {
        return Err(INVALID);
    }
    for row in claims {
        let text = |i: usize| row.try_get::<&str, _>(i);
        let revised = |i: usize| row.try_get::<Option<&str>, _>(i);
        let id = text(0)?;
        let &(start, end) = dates.get(id).ok_or(INVALID)?;
        let payment = ledger.remove(id).unwrap_or_default();
        let field = |i: usize| -> Result<Option<&str>> {
            Ok(payment
                .current
                .as_ref()
                .map(|(_, r)| r.try_get::<Option<&str>, _>(i))
                .transpose()?
                .flatten())
        };
        let gross = if field(8)? == Some("final") {
            field(9)?
        } else {
            None
        };
        let amount = i128::from(cents(revised(10)?.unwrap_or(text(6)?))?);
        let total = i128::from(cents(gross.or(revised(12)?).unwrap_or(text(8)?))?);
        let status = text(5)?;
        let bucket = totals.entry(text(9)?.to_owned()).or_default();
        let stage = if status == "cancelled" {
            "cancelled"
        } else if end <= now {
            bucket.completed += total;
            "completed"
        } else {
            bucket.expected += total;
            "expected"
        };
        bucket.paid += payment.paid;
        if payment.reserved {
            bucket.invoiced += payment.series;
        } else if status == "confirmed" && payment.current.is_some() {
            bucket.invoiced += total;
        }
        entries.insert((start,id.to_owned()),json!({"claim_id":id,"lecturer_id":text(1)?,"lecturer_name":text(2)?,"title":text(3)?,"customer_name":revised(4)?.unwrap_or(""),"status":status,
  "amount":money(amount)?,"total_amount":money(total)?,"currency":text(9)?,"rate_unit":revised(11)?.unwrap_or(text(7)?),
  "accepted_at":utc(stamp(text(13)?)?),"starts_at":utc(start),"ends_at":utc(end),"stage":stage,"invoice_id":field(0)?,"invoice_number":field(2)?,"invoice_status":field(3)?,"due_on":field(5)?,"paid_amount":money(payment.paid)?}));
    }
    if entries.len() != dates.len() {
        return Err(INVALID);
    }
    let totals=totals.into_iter().map(|(currency,t)|Ok(json!({"currency":currency,"expected":money(t.expected)?,"completed":money(t.completed)?,"invoiced":money(t.invoiced)?,"paid":money(t.paid)?}))).collect::<Result<Vec<_>>>()?;
    let data = json!({"type":"finance_statement","from":args.p_from,"until":args.p_until,"time_zone":name,"scope":if args.p_all{"management"}else{"own"},"account_name":me.try_get::<&str,_>(2)?,"period_basis":"assignment_start","claims":entries.into_values().collect::<Vec<_>>(),"totals":totals,"approved_minutes":minutes(db,&keys,args.p_all).await?});
    let hash = format!("{:x}", Sha256::digest(canonical(&data).as_bytes()));
    let lines = args
        .p_render_lines
        .then(|| crate::document_lines::statement(&data, &hash));
    let mut result = json!({"hash":hash});
    result["data"] = data;
    if let Some(lines) = lines {
        result["render_lines"] = Value::Array(lines.into_iter().map(Value::String).collect());
    }
    Ok(result)
}
