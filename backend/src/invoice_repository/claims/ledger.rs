use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Staffing {
    released: BTreeMap<String, i128>,
    conflicts: BTreeSet<String>,
}
impl Staffing {
    async fn load(db: &mut PgConnection, ids: &[String]) -> Result<Self> {
        let mut out = Self::default();
        let releases=sqlx::query_as::<_,(String,Option<String>)>("select source_claim_id::text,released_gross::text from private.receivable_releases where source_claim_id=any($1::text[]::uuid[]) limit $2")
 .bind(ids).bind(LIMIT).fetch_all(&mut *db).await?;
        for (key, n) in bounded(releases)? {
            *out.released.entry(key).or_default() +=
                i128::from(n.as_deref().map(cents).transpose()?.unwrap_or(0));
        }
        // A replacement conflicts only when *every* session of the earlier
        // cancelled assignment was released before it started and by acceptance.
        let mut pairs = BTreeMap::<(String, String), bool>::new();
        let rows=sqlx::query("select claim_id::text,other::text,first_at::text,second_at::text,source::text,starts_at::text,released_at::text
 from private.receivable_replacements where claim_id=any($1::text[]::uuid[]) limit $2").bind(ids).bind(LIMIT).fetch_all(db).await?;
        for r in bounded(rows)? {
            let first = text(&r, "claim_id")?;
            let second = text(&r, "other")?;
            let a = stamp(text(&r, "first_at")?)?;
            let b = stamp(text(&r, "second_at")?)?;
            if text(&r, "source")? != if a < b { first } else { second } {
                continue;
            }
            let start = stamp(text(&r, "starts_at")?)?;
            let released = r
                .try_get::<Option<&str>, _>("released_at")?
                .map(stamp)
                .transpose()?;
            *pairs
                .entry((first.to_owned(), second.to_owned()))
                .or_insert(true) &= released.is_some_and(|t| t < start && t <= a.max(b));
        }
        for ((claim, _), conflict) in pairs {
            if conflict {
                out.conflicts.insert(claim);
            }
        }
        Ok(out)
    }
}
pub(super) struct Group {
    pub org: String,
    pub accepted: i128,
    pub refs: Value,
}
pub(super) async fn group(
    db: &mut PgConnection,
    bill: &register::Bill,
    org: Option<&str>,
    intake: Option<&str>,
    submit: bool,
) -> Result<Group> {
    sqlx::query("select set_config('luminovia.bill_selected',$1,true)")
        .bind(format!("{{{}}}", bill.ids.join(",")))
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.receivable_jobs order by id for update")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select id from private.receivable_claims order by id for update")
        .fetch_all(&mut *db)
        .await?;
    let rows=sqlx::query("select claim_id::text,job_id::text,title,organisation_id::text,currency,gross_total_amount::text,accepted_at::text,billed,reserved::text from private.receivable_ledger order by claim_id").fetch_all(&mut *db).await?;
    let invalid = if submit { DENIED } else { BAD };
    if rows.len() != bill.ids.len() {
        return Err(invalid);
    }
    let company = text(rows.first().ok_or(BAD)?, "organisation_id")?.to_owned();
    if org.is_some_and(|v| v != company) {
        return Err(DENIED);
    }
    let mut accepted = 0;
    let mut refs = vec![];
    for (r, id) in rows.iter().zip(&bill.ids) {
        if text(r, "claim_id")? != id
            || text(r, "organisation_id")? != company
            || text(r, "currency")? != bill.currency
        {
            return Err(invalid);
        }
        if r.try_get::<bool, _>("billed")? || r.try_get::<Option<&str>, _>("reserved")? != intake {
            return Err(STALE);
        }
        let charge = text(r, "gross_total_amount")?;
        accepted += i128::from(cents(charge)?);
        refs.push(json!({"claim_id":id,"job_id":text(r,"job_id")?,"title":text(r,"title")?,"accepted_charge":charge,"accepted_at":instant(text(r,"accepted_at")?)?}));
    }
    let staffing = Staffing::load(db, &bill.ids).await?;
    if !staffing.conflicts.is_empty() {
        return Err(STALE);
    }
    if submit {
        if !(1..1_000_000_000_000i128).contains(&accepted) {
            return Err(BAD);
        }
        if sqlx::query("select 1 from private.receivable_numbers where number=$1")
            .bind(&bill.number)
            .fetch_optional(db)
            .await?
            .is_some()
        {
            return Err(STALE);
        }
    }
    if !staffing.released.is_empty()
        && (bill.total > accepted - staffing.released.values().sum::<i128>()
            || (!submit && bill.reason.chars().count() < 5))
    {
        return Err(if submit { STALE } else { BAD });
    }
    if !submit && bill.total != accepted && bill.reason.chars().count() < 5 {
        return Err(BAD);
    }
    Ok(Group {
        org: company,
        accepted,
        refs: Value::Array(refs),
    })
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Company {
    p_organisation_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_organisation_id: String,
    p_search: String,
    p_before_at: Value,
    p_before_id: Value,
    p_selected_ids: Vec<String>,
}
pub(super) fn optional(s: Value) -> Result<Option<String>> {
    match s {
        Value::String(s) => Ok(Some(s)),
        Value::Null => Ok(None),
        _ => Err(BAD),
    }
}
pub(super) async fn all(db: &mut PgConnection, _: Empty) -> Result<Value> {
    scope(db, None, None, false).await?;
    let rows=sqlx::query("select claim_id::text,job_id::text,title,organisation_id::text,organisation_name,currency,gross_total_amount::text,accepted_at::text
 from private.receivable_ledger l where not billed order by l.accepted_at desc,l.claim_id limit $1").bind(LIMIT).fetch_all(&mut *db).await?;
    Ok(Value::Array(eligible(db, &bounded(rows)?, true).await?))
}
async fn eligible(db: &mut PgConnection, rows: &[PgRow], finance: bool) -> Result<Vec<Value>> {
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let ids = rows
        .iter()
        .map(|r| Ok(text(r, "claim_id")?.to_owned()))
        .collect::<Result<Vec<_>>>()?;
    let staffing = Staffing::load(db, &ids).await?;
    let mut result = vec![];
    for (r, key) in rows.iter().zip(ids) {
        let gross = text(r, "gross_total_amount")?;
        let n = i128::from(cents(gross)?);
        if staffing.conflicts.contains(&key) || staffing.released.get(&key).is_some_and(|x| *x >= n)
        {
            continue;
        }
        let mut item = json!({"claim_id":key,"job_id":text(r,"job_id")?,"title":text(r,"title")?,"currency":text(r,"currency")?,"accepted_charge":gross});
        if finance {
            item["organisation_id"] = json!(text(r, "organisation_id")?);
            item["organisation_name"] = json!(text(r, "organisation_name")?);
        } else {
            item["accepted_at"] = json!(instant(text(r, "accepted_at")?)?);
        }
        result.push(item);
    }
    Ok(result)
}
pub(super) async fn page(db: &mut PgConnection, p: Page) -> Result<Value> {
    let org = id(&p.p_organisation_id)?;
    scope(db, Some(&org), None, false).await?;
    if p.p_search.chars().count() > 100 || p.p_search.contains('\0') || p.p_selected_ids.len() > 50
    {
        return Err(BAD);
    }
    let cursor = Cursor::new(optional(p.p_before_at)?, optional(p.p_before_id)?, 25, 25)?;
    let selected = p
        .p_selected_ids
        .iter()
        .map(|s| id(s))
        .collect::<Result<Vec<_>>>()?;
    let mut items = candidates(db, p.p_search.trim_matches(' '), cursor, 26).await?;
    let next = if items.len() > 25 {
        items.truncate(25);
        json!({"accepted_at":items[24]["accepted_at"],"claim_id":items[24]["claim_id"]})
    } else {
        Value::Null
    };
    let mut selected = if selected.is_empty() {
        Vec::new()
    } else {
        let rows=sqlx::query("select claim_id::text,job_id::text,title,currency,gross_total_amount::text,accepted_at::text from private.receivable_ledger l
 where not billed and reserved is null and claim_id=any($1::text[]::uuid[]) order by l.accepted_at desc,l.claim_id limit 50").bind(selected).fetch_all(&mut *db).await?;
        eligible(db, &rows, false).await?
    };
    for item in items.iter_mut().chain(&mut selected) {
        item.as_object_mut().ok_or(INVALID)?.remove("accepted_at");
    }
    Ok(json!({"items":items,"next_cursor":next,"selected":selected}))
}

/// The cap applies to eligible claims after release and replacement checks.
/// Sharing the cursor walk prevents the two API shapes disagreeing when
/// the first batch contains ineligible or fully released assignments.
async fn candidates(
    db: &mut PgConnection,
    search: &str,
    mut cursor: Cursor,
    requested: usize,
) -> Result<Vec<Value>> {
    let batch = if requested > 100 { 200_i64 } else { 100 };
    let search = crate::invoice_repository::text_case::Case::term(db, search).await?;
    let mut items = vec![];
    let mut seen = 0;
    while items.len() < requested {
        let rows=sqlx::query("select claim_id::text,job_id::text,title,currency,gross_total_amount::text,accepted_at::text from private.receivable_ledger l
 where not billed and reserved is null and strpos(lower(title),$1)>0
 and ($2::text is null or accepted_at<$2::text::timestamptz or (accepted_at=$2::text::timestamptz and claim_id>$3::text::uuid))
 order by l.accepted_at desc,l.claim_id limit $4").bind(&search).bind(&cursor.at).bind(&cursor.key).bind(batch).fetch_all(&mut *db).await?;
        seen += rows.len();
        if seen > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        items.extend(eligible(db, &rows, false).await?);
        if rows.len() < batch as usize {
            break;
        }
        let last = rows.last().ok_or(INVALID)?;
        cursor.at = Some(instant(text(last, "accepted_at")?)?);
        cursor.key = Some(text(last, "claim_id")?.to_owned());
    }
    items.truncate(requested);
    Ok(items)
}

pub(super) async fn agreements(db: &mut PgConnection, p: Company) -> Result<Value> {
    let org = id(&p.p_organisation_id)?;
    scope(db, Some(&org), None, false).await?;
    let mut items = candidates(db, "", Cursor::new(None, None, 25, 25)?, 200).await?;
    for item in &mut items {
        item.as_object_mut().ok_or(INVALID)?.remove("accepted_at");
    }
    Ok(Value::Array(items))
}
