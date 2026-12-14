//! Invoice series and exceptions. Each report resolves the selected claims
//! in batches, under one transaction snapshot, including historic credits.
use super::{
    super::{
        parse_uuid_bytes,
        period::{bounded, stamp},
        pricing::money,
        records::{cents, instant},
    },
    *,
};
use sqlx::postgres::PgRow;
use std::collections::BTreeSet;
pub(in crate::invoice_repository) mod facts;
mod notices;
pub(super) use notices::links;
pub(super) mod write;
use facts::{Facts, load};
const DENIED: ReadError = ReadError::Denied;
const LIMIT: i64 = super::super::MAX_PAYMENTS as i64 + 1;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Exception {
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Claim {
    p_claim_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scope {
    p_all: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Corrections {
    p_all: bool,
    p_claim_id: Option<String>,
}
async fn authorize(db: &mut PgConnection, all: bool) -> Result<()> {
    let (teacher, finance): (bool, bool) =
        sqlx::query_as("select lecturer,finance from private.case_actor")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    if if all { finance } else { teacher } {
        Ok(())
    } else {
        Err(DENIED)
    }
}
fn key(id: String) -> Result<String> {
    parse_uuid_bytes(&id).map_err(|_| BAD)?;
    Ok(id.to_ascii_lowercase())
}
fn text<'a>(row: &'a PgRow, name: &str) -> Result<&'a str> {
    Ok(row.try_get(name)?)
}
fn optional<'a>(row: &'a PgRow, name: &str) -> Result<Option<&'a str>> {
    Ok(row.try_get(name)?)
}
fn cash(row: &PgRow, key: &str) -> Result<i128> {
    Ok(i128::from(cents(text(row, key)?)?))
}
fn date(row: &PgRow, key: &str) -> Result<Option<String>> {
    optional(row, key)?.map(instant).transpose()
}
fn flag(row: &PgRow, key: &str) -> Result<bool> {
    Ok(row.try_get(key)?)
}
fn ids<'a>(rows: &'a [PgRow], column: &str) -> Result<Vec<&'a str>> {
    let keys = rows
        .iter()
        .map(|r| text(r, column))
        .collect::<Result<BTreeSet<_>>>()?;
    Ok(keys.into_iter().collect())
}
async fn agreements(db: &mut PgConnection, claim: &str, f: &Facts) -> Result<Vec<Value>> {
    let rows=bounded(sqlx::query("select id::text,version,kind,effective_from::text,expires_at::text,revoked_at::text from private.series_contracts
        where claim_id=$1::text::uuid order by version desc,id limit $2").bind(claim).bind(LIMIT).fetch_all(db).await?)?;
    let mut list = Vec::new();
    for row in rows {
        let id = text(&row, "id")?;
        if let Some(contract) = &f.contract {
            if id != contract {
                continue;
            }
        } else if stamp(text(&row, "effective_from")?)? > f.created
            || optional(&row, "expires_at")?
                .map(stamp)
                .transpose()?
                .is_some_and(|t| t <= f.created)
            || optional(&row, "revoked_at")?
                .map(stamp)
                .transpose()?
                .is_some_and(|t| t <= f.created)
        {
            continue;
        }
        list.push(
            json!({"id":id,"version":row.try_get::<i32,_>("version")?,"kind":text(&row,"kind")?,
            "effective_from":date(&row,"effective_from")?}),
        );
        if list.len() == 100 {
            break;
        }
    }
    Ok(list)
}
pub(super) async fn exception(db: &mut PgConnection, args: Exception) -> Result<Value> {
    authorize(db, true).await?;
    let (id, reason, status): (String, String, String) = sqlx::query_as(
        "select claim_id::text,reason,status from private.case_requests where id=$1::text::uuid",
    )
    .bind(key(args.p_request_id)?)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(BAD)?;
    let f = load(db, &[&id]).await?.remove(&id).ok_or(BAD)?;
    let active = sqlx::query(
        "select id::text,amount::text,due_on::text,contract_version from private.series_exceptions
        where claim_id=$1::text::uuid and revoked_at is null",
    )
    .bind(&id)
    .fetch_optional(&mut *db)
    .await?;
    let approved = if let Some(row) = active {
        json!({"id":text(&row,"id")?,"amount":money(cash(&row,"amount")?)?,"due_on":text(&row,"due_on")?,
            "contract_version":row.try_get::<i32,_>("contract_version")?})
    } else {
        Value::Null
    };
    let mature = (f.status == "cancelled" || (f.status == "confirmed" && f.released)) && !f.future;
    let allowed = !f.internal
        && status == "pending"
        && matches!(reason.as_str(), "cancelled" | "partial_delivery")
        && approved.is_null()
        && !f.reserved
        && f.ceiling > 0
        && mature
        && !f.invoiced;
    Ok(
        json!({"contracts":agreements(db,&id,&f).await?,"maximum_amount":money(f.ceiling)?,"currency":f.currency,
        "active":approved,"can_approve":allowed}),
    )
}
pub(super) async fn exceptions(db: &mut PgConnection, _: Empty) -> Result<Value> {
    authorize(db, false).await?;
    let rows=bounded(sqlx::query("select id::text,claim_id::text,contract_version,amount::text,currency,due_on::text,approved_at::text,basis::text
        from private.series_exceptions where mine and revoked_at is null order by due_on,id limit $1").bind(LIMIT).fetch_all(&mut *db).await?)?;
    let facts = load(db, &ids(&rows, "claim_id")?).await?;
    let mut list = Vec::new();
    for row in rows {
        let claim = text(&row, "claim_id")?;
        let f = facts.get(claim).ok_or(INVALID)?;
        if f.invoiced || !f.current(&row)? {
            continue;
        }
        list.push(json!({"id":text(&row,"id")?,"claim_id":claim,"title":f.title,"contract_version":row.try_get::<i32,_>("contract_version")?,
            "amount":money(cash(&row,"amount")?)?,"currency":text(&row,"currency")?,"due_on":text(&row,"due_on")?,
            "approved_at":date(&row,"approved_at")?}));
    }
    Ok(Value::Array(list))
}
async fn approvals(db: &mut PgConnection, claim: Option<&str>, all: bool) -> Result<Vec<PgRow>> {
    bounded(sqlx::query("select id::text,claim_id::text,currency,kind,contract_version,gross_amount::text,credit_amount::text,
        due_on::text,approved_at::text,note,basis::text,credited_payment_ids::text[] as credits,revoked_at is not null as revoked
        from private.series_approvals where ($1 or mine) and (($2::text is null and revoked_at is null) or claim_id=$2::text::uuid)
        order by approved_at desc,id limit $3").bind(all).bind(claim).bind(LIMIT).fetch_all(db).await?)
}
pub(in crate::invoice_repository) fn usable(row: &PgRow, f: &Facts) -> Result<bool> {
    let id = text(row, "id")?;
    Ok(!flag(row, "revoked")?
        && !f.invoices.contains_key(id)
        && f.current(row)?
        && f.gate(text(row, "kind")?)
        && if text(row, "kind")? == "final" {
            row.try_get::<Vec<String>, _>("credits")? == f.paid
        } else {
            cash(row, "gross_amount")? + f.credited <= f.ceiling
        })
}
fn entry(row: &PgRow, f: &Facts) -> Result<Value> {
    let id = text(row, "id")?;
    let gross = cash(row, "gross_amount")?;
    let credit = cash(row, "credit_amount")?;
    let invoice = f.invoices.get(id);
    let kind = text(row, "kind")?;
    let credits: Vec<String> = row.try_get("credits")?;
    let state = if flag(row, "revoked")? {
        "revoked"
    } else if let Some(invoice) = invoice {
        invoice.status.as_str()
    } else if usable(row, f)? {
        "ready"
    } else {
        "stale"
    };
    Ok(
        json!({"id":id,"claim_id":text(row,"claim_id")?,"title":f.title,"currency":text(row,"currency")?,
        "kind":kind,"contract_version":row.try_get::<i32,_>("contract_version")?,"gross_amount":money(gross)?,
        "credit_amount":money(credit)?,"amount":money(gross-credit)?,"due_on":text(row,"due_on")?,"approved_at":date(row,"approved_at")?,
        "note":text(row,"note")?,"state":state,"invoice_id":invoice.map(|i|&i.id),"invoice_number":invoice.map(|i|&i.number),
        "credits":f.credits(&credits)}),
    )
}
pub(super) async fn records(db: &mut PgConnection, scope: Scope) -> Result<Value> {
    authorize(db, scope.p_all).await?;
    let rows = approvals(db, None, scope.p_all).await?;
    let facts = load(db, &ids(&rows, "claim_id")?).await?;
    let items = rows
        .iter()
        .map(|r| entry(r, facts.get(text(r, "claim_id")?).ok_or(INVALID)?))
        .collect::<Result<Vec<_>>>()?;
    Ok(Value::Array(items))
}
async fn terms(db: &mut PgConnection, id: &str, f: &Facts, correction: bool) -> Result<Value> {
    let contracts = agreements(db, id, f).await?;
    let mut options = json!({"claim_id":id,"currency":f.currency,"ceiling":money(f.ceiling)?,"credited":money(f.credited)?,"contracts":contracts});
    if correction {
        options["can_propose"] = json!(
            f.credited > 0 && !f.mine && f.gate("final") && !f.pending && !contracts.is_empty()
        );
    } else {
        options["can_interim"] = json!(!f.pending && f.ceiling > f.credited && f.gate("interim"));
        options["can_final"] = json!(!f.pending && f.ceiling >= f.credited && f.gate("final"));
        options["approvals"] = Value::Array(
            approvals(db, Some(id), true)
                .await?
                .iter()
                .map(|r| entry(r, f))
                .collect::<Result<_>>()?,
        );
    }
    Ok(options)
}
pub(super) async fn options(db: &mut PgConnection, args: Claim) -> Result<Value> {
    authorize(db, true).await?;
    let id = key(args.p_claim_id)?;
    let f = load(db, &[&id]).await?.remove(&id).ok_or(BAD)?;
    terms(db, &id, &f, false).await
}
#[derive(Default)]
struct Repayments {
    sum: i128,
    rows: Vec<Value>,
}
async fn payments(db: &mut PgConnection, ids: &[&str]) -> Result<BTreeMap<String, Repayments>> {
    let mut result = BTreeMap::<String, Repayments>::new();
    if ids.is_empty() {
        return Ok(result);
    }
    let rows=bounded(sqlx::query("select correction_id::text,id::text,amount::text,received_on::text,reference,recorded_at::text,voided_at::text,void_note
        from private.series_repayments where correction_id=any($1::text[]::uuid[]) order by received_on,id limit $2")
        .bind(ids).bind(LIMIT).fetch_all(db).await?)?;
    for row in rows {
        let group = result.entry(row.try_get("correction_id")?).or_default();
        let amount = cash(&row, "amount")?;
        let voided = date(&row, "voided_at")?;
        if voided.is_none() {
            group.sum += amount
        }
        group.rows.push(json!({"id":text(&row,"id")?,"amount":money(amount)?,"received_on":text(&row,"received_on")?,
            "reference":text(&row,"reference")?,"recorded_at":date(&row,"recorded_at")?,"voided_at":voided,"void_note":optional(&row,"void_note")?}));
    }
    Ok(result)
}
fn correction(row: &PgRow, f: &Facts, paid: Repayments) -> Result<Value> {
    let total = cash(row, "reviewed_total")?;
    let credited = cash(row, "credited")?;
    let withdrawn = date(row, "withdrawn_at")?;
    let credits: Vec<String> = row.try_get("credits")?;
    let state = if withdrawn.is_some() {
        "withdrawn"
    } else {
        match row.try_get::<Option<bool>, _>("accepted")? {
            Some(false) => "disputed",
            Some(true) if credited - total == paid.sum => "settled",
            Some(true) => "acknowledged",
            None if f.final_ready() && f.current(row)? && credits == f.paid => "proposed",
            None => "stale",
        }
    };
    Ok(
        json!({"id":text(row,"id")?,"claim_id":text(row,"claim_id")?,"title":f.title,"currency":text(row,"currency")?,
        "contract_version":row.try_get::<i32,_>("contract_version")?,"reviewed_total":money(total)?,"credited":money(credited)?,
        "balance":money(total-credited)?,"repaid":money(paid.sum)?,"outstanding":money(credited-total-paid.sum)?,
        "due_on":text(row,"due_on")?,"note":text(row,"note")?,"proposed_at":date(row,"proposed_at")?,
        "responded_at":date(row,"responded_at")?,"dispute_note":optional(row,"dispute_note")?,"withdrawn_at":withdrawn,
        "withdrawal_note":optional(row,"withdrawal_note")?,"state":state,"credits":f.credits(&credits),"repayments":paid.rows}),
    )
}
pub(super) async fn corrections(db: &mut PgConnection, q: Corrections) -> Result<Value> {
    if q.p_all && q.p_claim_id.is_none() {
        return Err(BAD);
    }
    authorize(db, q.p_all).await?;
    let claim = q.p_claim_id.map(key).transpose()?;
    let rows=bounded(sqlx::query("select id::text,claim_id::text,currency,contract_version,reviewed_total::text,credited::text,
        due_on::text,note,proposed_at::text,responded_at::text,dispute_note,withdrawn_at::text,withdrawal_note,accepted,
        basis::text,credited_payment_ids::text[] as credits from private.series_corrections c
        where ($1::text is null or claim_id=$1::text::uuid) and ($2 or mine) order by c.proposed_at desc,c.id limit $3")
        .bind(&claim).bind(q.p_all).bind(LIMIT).fetch_all(&mut *db).await?)?;
    let keys = if q.p_all {
        vec![claim.as_deref().ok_or(BAD)?]
    } else {
        ids(&rows, "claim_id")?
    };
    let facts = load(db, &keys).await?;
    let options = if q.p_all {
        let id = claim.as_deref().ok_or(BAD)?;
        terms(db, id, facts.get(id).ok_or(BAD)?, true).await?
    } else {
        Value::Null
    };
    let mut payments = payments(db, &ids(&rows, "id")?).await?;
    let mut entries = Vec::new();
    for r in rows {
        let f = facts.get(text(&r, "claim_id")?).ok_or(INVALID)?;
        entries.push(correction(
            &r,
            f,
            payments.remove(text(&r, "id")?).unwrap_or_default(),
        )?);
    }
    Ok(json!({"options":options,"entries":entries}))
}
