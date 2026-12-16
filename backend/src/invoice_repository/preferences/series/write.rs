//! Financial decisions are versioned against the exact terms of one claim.
//! Persist the original inputs and server-calculated basis in one transaction.
use super::*;
use jiff::{civil::Date, tz::TimeZone};
use serde_json::Number;
#[path = "write/corrections_dao.rs"]
mod corrections_dao;
#[path = "write/dao.rs"]
mod dao;

macro_rules! command{
    ($name:ident{$($field:ident:$ty:ty),+})=>{
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        pub(in crate::invoice_repository::preferences) struct $name{$($field:$ty),+}
    }
}
command!(Approve {
    p_request_id: String,
    p_contract_id: String,
    p_amount: Number,
    p_due_on: String,
    p_note: String
});
command!(Entry {
    p_claim_id: String,
    p_contract_id: String,
    p_amount: Number,
    p_due_on: String,
    p_note: String,
    p_kind: String,
    p_client_id: String
});
command!(Proposal {
    p_claim_id: String,
    p_contract_id: String,
    p_reviewed_total: Number,
    p_due_on: String,
    p_note: String,
    p_client_id: String
});
command!(RevokeException {
    p_exception_id: String,
    p_note: String
});
command!(RevokeEntry {
    p_approval_id: String,
    p_note: String
});
command!(Withdraw {
    p_correction_id: String,
    p_note: String
});
command!(Accept {
    p_correction_id: String
});
command!(Dispute {
    p_correction_id: String,
    p_note: String
});
command!(Payment {
    p_correction_id: String,
    p_amount: Number,
    p_received_on: String,
    p_reference: String,
    p_client_id: String
});
command!(Void {
    p_repayment_id: String,
    p_note: String
});

fn decimal(cents: i128) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}
fn amount(value: &Number, zero: bool) -> Result<i128> {
    let n = i128::from(cents(&value.to_string()).map_err(|_| BAD)?);
    if n > 999_999_999_999 || (!zero && n == 0) {
        return Err(BAD);
    }
    Ok(n)
}
fn note(value: &str) -> Result<&str> {
    let s = value.trim_matches(' ');
    if !(10..=1000).contains(&s.chars().count()) {
        return Err(BAD);
    }
    Ok(s)
}
fn day(value: &str) -> Result<Date> {
    value.parse::<Date>().map_err(|_| BAD)
}
async fn audit(db: &mut PgConnection, event: &str, id: &str, details: Value) -> Result<()> {
    crate::invoice_repository::receipts::decision(db, event, id, &details).await?;
    crate::invoice_repository::journal_dao::SERIES_WRITE_AUDIT
        .record(db, event, id, &details)
        .await?;
    Ok(())
}
async fn facts(db: &mut PgConnection, id: &str) -> Result<Facts> {
    load(db, &[id]).await?.remove(id).ok_or(BAD)
}
async fn version(db: &mut PgConnection, id: &str, contract: &str, f: &Facts) -> Result<i32> {
    agreements(db, id, f)
        .await?
        .iter()
        .find(|row| row["id"] == contract)
        .and_then(|row| row["version"].as_i64())
        .and_then(|n| i32::try_from(n).ok())
        .ok_or(BAD)
}
pub(in crate::invoice_repository::preferences) async fn approve(
    db: &mut PgConnection,
    q: Approve,
) -> Result<Value> {
    authorize(db, true).await?;
    let request = key(q.p_request_id)?;
    let contract = key(q.p_contract_id)?;
    let total = amount(&q.p_amount, false)?;
    let due = day(&q.p_due_on)?.to_string();
    let note = note(&q.p_note)?;
    let (claim, state, reason) = dao::resolve_case(db, &request).await?.ok_or(BAD)?;
    if let Some(old)=sqlx::query("select id::text,request_id::text,contract_id::text,amount::text,due_on::text,approved_by=auth.uid() as mine,approval_note
        from private.series_write_exception where claim_id=$1::text::uuid and revoked_at is null")
        .bind(&claim).fetch_optional(&mut *db).await?{
        if flag(&old,"mine")?&&text(&old,"request_id")?==request&&text(&old,"contract_id")?==contract&&cash(&old,"amount")?==total&&
            text(&old,"due_on")?==due&&text(&old,"approval_note")?==note{return Ok(Value::String(old.try_get("id")?))}
        return Err(STALE)
    }
    let f = facts(db, &claim).await?;
    if f.internal
        || state != "pending"
        || !matches!(reason.as_str(), "cancelled" | "partial_delivery")
        || f.invoiced
        || f.reserved
        || f.future
        || !(f.status == "cancelled" || (f.status == "confirmed" && f.released))
    {
        return Err(STALE);
    }
    if total > f.ceiling {
        return Err(BAD);
    }
    let v = version(db, &claim, &contract, &f).await?;
    let id:String=sqlx::query_scalar("insert into private.series_write_exception(request_id,claim_id,contract_id,contract_version,basis,amount,currency,due_on,approved_by,approval_note)
        values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4,$5::text::jsonb,$6::text::numeric,$7,$8::text::date,auth.uid(),$9) returning id::text")
        .bind(&request).bind(&claim).bind(contract).bind(v).bind(f.basis()?.to_string()).bind(decimal(total)).bind(&f.currency).bind(&due).bind(note)
        .fetch_one(&mut *db).await?;
    crate::invoice_repository::framework::resolve(db, request.clone(), note.into()).await?;
    audit(
        db,
        "invoice.exception_approved",
        &id,
        json!({"claim_id":claim,"review_id":request,"contract_version":v,
        "amount":money(total)?,"currency":f.currency,"due_on":due}),
    )
    .await?;
    Ok(Value::String(id))
}
pub(in crate::invoice_repository::preferences) async fn entry(
    db: &mut PgConnection,
    q: Entry,
) -> Result<Value> {
    authorize(db, true).await?;
    let claim = key(q.p_claim_id)?;
    let contract = key(q.p_contract_id)?;
    let client = key(q.p_client_id)?;
    let total = amount(&q.p_amount, false)?;
    let due = day(&q.p_due_on)?.to_string();
    let note = note(&q.p_note)?;
    let kind = q.p_kind;
    if !matches!(kind.as_str(), "interim" | "final") {
        return Err(BAD);
    }
    if let Some(old) = sqlx::query(
        "select id::text,claim_id::text,contract_id::text,kind,gross_amount::text,due_on::text,note
        from private.series_write_entry where approved_by=auth.uid() and client_id=$1::text::uuid",
    )
    .bind(&client)
    .fetch_optional(&mut *db)
    .await?
    {
        if text(&old, "claim_id")? == claim
            && text(&old, "contract_id")? == contract
            && text(&old, "kind")? == kind
            && cash(&old, "gross_amount")? == total
            && text(&old, "due_on")? == due
            && text(&old, "note")? == note
        {
            return Ok(Value::String(old.try_get("id")?));
        }
        return Err(BAD);
    }
    let f = facts(db, &claim).await?;
    if f.pending || !f.gate(&kind) {
        return Err(STALE);
    }
    let v = version(db, &claim, &contract, &f).await?;
    let (credit, ids) = if kind == "final" {
        if total < f.credited || total > f.ceiling {
            return Err(BAD);
        }
        (f.credited, f.paid.as_slice())
    } else {
        if total + f.credited > f.ceiling {
            return Err(BAD);
        }
        (0, &[][..])
    };
    let id:String=sqlx::query_scalar("insert into private.series_write_entry(claim_id,contract_id,contract_version,kind,currency,gross_amount,
        credit_amount,credited_payment_ids,due_on,basis,note,approved_by,client_id)
        values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6::text::numeric,$7::text::numeric,$8::text[]::uuid[],$9::text::date,$10::text::jsonb,$11,auth.uid(),$12::text::uuid)
        returning id::text").bind(&claim).bind(contract).bind(v).bind(&kind).bind(&f.currency).bind(decimal(total))
        .bind(decimal(credit)).bind(ids).bind(&due).bind(f.basis()?.to_string()).bind(note).bind(client).fetch_one(&mut *db).await?;
    audit(
        db,
        "invoice.series_approved",
        &id,
        json!({"claim_id":claim,"kind":kind,"contract_version":v,"gross_amount":money(total)?,
        "currency":f.currency,"due_on":due}),
    )
    .await?;
    Ok(Value::String(id))
}
pub(in crate::invoice_repository::preferences) async fn revoke_exception(
    db: &mut PgConnection,
    q: RevokeException,
) -> Result<Value> {
    revoke(db, key(q.p_exception_id)?, note(&q.p_note)?, true).await
}
pub(in crate::invoice_repository::preferences) async fn revoke_entry(
    db: &mut PgConnection,
    q: RevokeEntry,
) -> Result<Value> {
    revoke(db, key(q.p_approval_id)?, note(&q.p_note)?, false).await
}
async fn revoke(db: &mut PgConnection, id: String, note: &str, exception: bool) -> Result<Value> {
    authorize(db, true).await?;
    let (read, write, event) = if exception {
        ("select request_id::text,claim_id::text,revoked_at is not null as done,revoked_by=auth.uid() as mine,revocation_note
          from private.series_write_exception where id=$1::text::uuid for update",
         "update private.series_write_exception set revoked_at=$2::text::timestamptz,revoked_by=auth.uid(),revocation_note=$3 where id=$1::text::uuid",
         "invoice.exception_revoked")
    } else {
        ("select claim_id::text,revoked_at is not null as done,revoked_by=auth.uid() as mine,revocation_note
          from private.series_write_entry where id=$1::text::uuid for update",
         "update private.series_write_entry set revoked_at=$2::text::timestamptz,revoked_by=auth.uid(),revocation_note=$3 where id=$1::text::uuid",
         "invoice.series_revoked")
    };
    let row = sqlx::query(read)
        .bind(&id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    if flag(&row, "done")? {
        if flag(&row, "mine")? && optional(&row, "revocation_note")? == Some(note) {
            return Ok(Value::Null);
        }
        return Err(STALE);
    }
    let claim = text(&row, "claim_id")?;
    let f = facts(db, claim).await?;
    if if exception {
        f.invoiced
    } else {
        f.invoices.contains_key(&id)
    } {
        return Err(STALE);
    }
    let result = sqlx::query(write)
        .bind(&id)
        .bind(utc(Timestamp::now()))
        .bind(note)
        .execute(&mut *db)
        .await?;
    if result.rows_affected() != 1 {
        return Err(STALE);
    }
    let mut details = json!({"claim_id":claim});
    if exception {
        let request = text(&row, "request_id")?;
        let pending=sqlx::query("select id from private.case_requests where claim_id=$1::text::uuid and status='pending'")
            .bind(claim).fetch_optional(&mut *db).await?;
        if pending.is_none() {
            sqlx::query("update private.case_resolve set status='pending',resolved_by=null,resolved_at=null,resolution_note=null where id=$1::text::uuid")
                .bind(request).execute(&mut *db).await?;
            crate::invoice_repository::receipts::review(db, request, true).await?;
        }
        details["review_id"] = json!(request);
    }
    audit(db, event, &id, details).await?;
    Ok(Value::Null)
}
pub(in crate::invoice_repository::preferences) async fn propose(
    db: &mut PgConnection,
    q: Proposal,
) -> Result<Value> {
    authorize(db, true).await?;
    let claim = key(q.p_claim_id)?;
    let contract = key(q.p_contract_id)?;
    let client = key(q.p_client_id)?;
    let total = amount(&q.p_reviewed_total, true)?;
    let due = day(&q.p_due_on)?.to_string();
    let note = note(&q.p_note)?;
    let f = facts(db, &claim).await?;
    if f.mine {
        return Err(DENIED);
    }
    if let Some(old) = corrections_dao::prior_proposal(db, &client).await? {
        if text(&old, "claim_id")? == claim
            && text(&old, "contract_id")? == contract
            && cash(&old, "reviewed_total")? == total
            && text(&old, "due_on")? == due
            && text(&old, "note")? == note
        {
            return Ok(Value::String(old.try_get("id")?));
        }
        return Err(BAD);
    }
    if f.pending || !f.gate("final") {
        return Err(STALE);
    }
    if total > f.ceiling || total >= f.credited {
        return Err(BAD);
    }
    let v = version(db, &claim, &contract, &f).await?;
    let id = corrections_dao::proposal(
        db,
        &claim,
        &contract,
        v,
        &f.currency,
        &decimal(total),
        &decimal(f.credited),
        &f.paid,
        &f.basis()?.to_string(),
        &due,
        note,
        &client,
    )
    .await?;
    audit(
        db,
        "invoice.series_correction_proposed",
        &id,
        json!({"claim_id":claim,"balance":money(total-f.credited)?,
        "currency":f.currency,"contract_version":v,"due_on":due}),
    )
    .await?;
    Ok(Value::String(id))
}
pub(in crate::invoice_repository::preferences) async fn withdraw(
    db: &mut PgConnection,
    q: Withdraw,
) -> Result<Value> {
    authorize(db, true).await?;
    let id = key(q.p_correction_id)?;
    let note = note(&q.p_note)?;
    let row = corrections_dao::withdrawal(db, &id).await?.ok_or(DENIED)?;
    if flag(&row, "done")? {
        if flag(&row, "mine")? && optional(&row, "withdrawal_note")? == Some(note) {
            return Ok(Value::Null);
        }
        return Err(STALE);
    }
    if payments(db, &[&id])
        .await?
        .get(&id)
        .is_some_and(|p| p.sum > 0)
    {
        return Err(STALE);
    }
    if !corrections_dao::withdraw(db, &id, &utc(Timestamp::now()), note).await? {
        return Err(STALE);
    }
    audit(
        db,
        "invoice.series_correction_withdrawn",
        &id,
        json!({"claim_id":text(&row,"claim_id")?}),
    )
    .await?;
    Ok(Value::Null)
}
pub(in crate::invoice_repository::preferences) async fn accept(
    db: &mut PgConnection,
    q: Accept,
) -> Result<Value> {
    respond(db, key(q.p_correction_id)?, None).await
}
pub(in crate::invoice_repository::preferences) async fn dispute(
    db: &mut PgConnection,
    q: Dispute,
) -> Result<Value> {
    respond(db, key(q.p_correction_id)?, Some(note(&q.p_note)?)).await
}
async fn respond(db: &mut PgConnection, id: String, reason: Option<&str>) -> Result<Value> {
    authorize(db, false).await?;
    let row = corrections_dao::response(db, &id).await?.ok_or(DENIED)?;
    if flag(&row, "withdrawn")? {
        return Err(STALE);
    }
    let accept = reason.is_none();
    if let Some(saved) = row.try_get::<Option<bool>, _>("accepted")? {
        if saved == accept && optional(&row, "dispute_note")? == reason {
            return Ok(Value::Null);
        }
        return Err(STALE);
    }
    let claim = text(&row, "claim_id")?;
    let f = facts(db, claim).await?;
    if !f.final_ready() || !f.current(&row)? || row.try_get::<Vec<String>, _>("credits")? != f.paid
    {
        return Err(STALE);
    }
    if !corrections_dao::respond(db, &id, &utc(Timestamp::now()), accept, reason).await? {
        return Err(STALE);
    }
    audit(
        db,
        if accept {
            "invoice.series_correction_acknowledged"
        } else {
            "invoice.series_correction_disputed"
        },
        &id,
        json!({"claim_id":claim}),
    )
    .await?;
    Ok(Value::Null)
}
pub(in crate::invoice_repository::preferences) async fn repay(
    db: &mut PgConnection,
    q: Payment,
) -> Result<Value> {
    authorize(db, true).await?;
    let correction = key(q.p_correction_id)?;
    let client = key(q.p_client_id)?;
    let paid = amount(&q.p_amount, false)?;
    let reference = q.p_reference.trim_matches(' ');
    let zone = corrections_dao::zone(db).await?.ok_or(DENIED)?;
    let today = TimeZone::get(&zone)
        .map_err(|_| INVALID)?
        .to_datetime(Timestamp::now())
        .date();
    let received = day(&q.p_received_on)?;
    if received > today || !(3..=200).contains(&reference.chars().count()) {
        return Err(BAD);
    }
    let date = received.to_string();
    let row = corrections_dao::repayable(db, &correction)
        .await?
        .ok_or(DENIED)?;
    if let Some(old) = corrections_dao::prior_repayment(db, &client).await? {
        if text(&old, "correction_id")? == correction
            && cash(&old, "amount")? == paid
            && text(&old, "received_on")? == date
            && text(&old, "reference")? == reference
        {
            return Ok(Value::String(old.try_get("id")?));
        }
        return Err(BAD);
    }
    if flag(&row, "withdrawn")? || row.try_get::<Option<bool>, _>("accepted")? != Some(true) {
        return Err(STALE);
    }
    let mut remaining = cash(&row, "credited")? - cash(&row, "reviewed_total")?;
    let active = bounded(corrections_dao::active(db, &correction).await?)?;
    for (prior, reference_used) in active {
        if reference_used == reference {
            return Err(STALE);
        }
        remaining -= i128::from(cents(&prior)?);
    }
    if paid > remaining {
        return Err(STALE);
    }
    let id =
        corrections_dao::repay(db, &correction, &decimal(paid), &date, reference, &client).await?;
    audit(
        db,
        "invoice.series_repayment_recorded",
        &id,
        json!({"correction_id":correction,"amount":money(paid)?,
        "received_on":date,"currency":text(&row,"currency")?}),
    )
    .await?;
    Ok(Value::String(id))
}
pub(in crate::invoice_repository::preferences) async fn void(
    db: &mut PgConnection,
    q: Void,
) -> Result<Value> {
    authorize(db, true).await?;
    let id = key(q.p_repayment_id)?;
    let note = note(&q.p_note)?;
    let r = corrections_dao::voidable(db, &id).await?.ok_or(DENIED)?;
    if flag(&r, "done")? {
        if flag(&r, "mine")? && optional(&r, "void_note")? == Some(note) {
            return Ok(Value::Null);
        }
        return Err(STALE);
    }
    if !corrections_dao::void(db, &id, &utc(Timestamp::now()), note).await? {
        return Err(STALE);
    }
    audit(
        db,
        "invoice.series_repayment_voided",
        &id,
        json!({"correction_id":text(&r,"correction_id")?}),
    )
    .await?;
    Ok(Value::Null)
}
