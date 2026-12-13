use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Response {
    p_offer_id: String,
    p_action: String,
    p_quote_hash: Option<String>,
    p_request_id: String,
    #[serde(default)]
    p_accept_terms: bool,
}
fn status(s: &str) -> Value {
    json!({"status":s})
}
fn allowed(row: &PgRow, withdraw: bool) -> Result<bool> {
    if withdraw {
        Ok(flag(row, "proposer")? || flag(row, "original")? || flag(row, "manager")?)
    } else {
        flag(row, "recipient")
    }
}
async fn close(
    db: &mut PgConnection,
    key: &str,
    state: &str,
    users: &[&str],
    details: Value,
) -> Result<Value> {
    let (action, status_name) = match state {
        "decline" => ("assignment.substitution_decline", "declined"),
        "withdraw" => ("assignment.substitution_withdraw", "withdrawn"),
        "accepted" => ("assignment.substitution_accepted", "accepted"),
        _ => return Err(INVALID),
    };
    if state != "accepted" {
        let changed=sqlx::query("update private.handoff_write_offers set status=$2,resolved_at=$3::text::timestamptz where id=$1::text::uuid and status='pending'")
 .bind(key).bind(status_name).bind(utc(Timestamp::now())).execute(&mut *db).await?;
        if changed.rows_affected() != 1 {
            return Err(STALE);
        }
    }
    notice(db, key, "substitution_closed", users).await?;
    audit(db, key, action, details).await?;
    Ok(status(status_name))
}
const PARTIES:&str="select p.original_claim_id::text,p.lecturer_id::text,p.target_user_id::text,p.job_id::text,p.proposed_by::text,p.proposer_can_manage,h.original,h.recipient,h.proposer,h.manager
 from private.handoff_parties p join private.handoff_history h using(id) where p.id=$1::text::uuid";
pub(in crate::invoice_repository::jobs) async fn respond(
    db: &mut PgConnection,
    p: Response,
) -> Result<Value> {
    let key = id(&p.p_offer_id)?;
    let req = id(&p.p_request_id)?;
    let withdraw = match p.p_action.as_str() {
        "accept" | "decline" => false,
        "withdraw" => true,
        _ => return Err(BAD),
    };
    let before = sqlx::query(PARTIES)
        .bind(&key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if !allowed(&before, withdraw)? {
        return Err(DENIED);
    }
    let claim = text(&before, "original_claim_id")?;
    let old = text(&before, "lecturer_id")?;
    let target = text(&before, "target_user_id")?;
    let proposer = text(&before, "proposed_by")?;
    let job = text(&before, "job_id")?;
    locks(db, old, target, proposer, job, claim).await?;
    let parties = sqlx::query(PARTIES)
        .bind(&key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if !allowed(&parties, withdraw)? {
        return Err(DENIED);
    }
    let users = BTreeSet::from([old, target, proposer])
        .into_iter()
        .collect::<Vec<_>>();
    let offer=sqlx::query("select status,expires_at::text,quote::text,quote_hash,pricing_context::text,accepted_claim_id::text from private.handoff_write_offers where id=$1::text::uuid for update")
 .bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let current = text(&offer, "status")?;
    let accept = p.p_action == "accept";
    if (withdraw && current == "withdrawn") || (p.p_action == "decline" && current == "declined") {
        return Ok(status(current));
    }
    if current != "pending" && !(accept && current == "accepted") {
        return Ok(status("unavailable"));
    }
    if current == "pending" && stamp(text(&offer, "expires_at")?)? <= Timestamp::now() {
        sqlx::query("update private.handoff_write_offers set status='expired',resolved_at=$2::text::timestamptz where id=$1::text::uuid")
 .bind(key).bind(utc(Timestamp::now())).execute(db).await?;
        return Ok(status("expired"));
    }
    if !accept {
        return close(db, &key, &p.p_action, &users, json!({})).await;
    }
    if !p.p_accept_terms || p.p_quote_hash.as_deref() != Some(text(&offer, "quote_hash")?) {
        return Err(BAD);
    }
    if !sqlx::query_scalar::<_, bool>("select teacher from private.market_actor")
        .fetch_one(&mut *db)
        .await?
    {
        return Ok(status("not_eligible"));
    }
    if current == "accepted" {
        let accepted = text(&offer, "accepted_claim_id")?;
        let state=sqlx::query_scalar::<_,String>("select status from private.handoff_write_claims where id=$1::text::uuid and job_id=$2::text::uuid and lecturer_id=auth.uid()")
 .bind(accepted).bind(job).fetch_optional(db).await?;
        return Ok(state.map_or_else(
            || status("unavailable"),
            |s| json!({"status":s,"claim_id":accepted}),
        ));
    }
    sqlx::query("select set_config('luminovia.substitution_id',$1,true),set_config('luminovia.teacher_id',$2,true),set_config('luminovia.offer_id',$3,true)")
 .bind(&key).bind(target).bind(job).execute(&mut *db).await?;
    scope(db, claim).await?;
    let Some(source) = Source::load(db, false).await? else {
        return Ok(status("unavailable"));
    };
    if short(source.dates.first) && (old == proposer || !flag(&parties, "proposer_can_manage")?) {
        return Err(BAD);
    }
    let Some(person) = source
        .people(db, "", Some(&[target.to_owned()]))
        .await?
        .pop()
    else {
        return Ok(status("not_eligible"));
    };
    if person.state != "eligible" {
        return Ok(status(person.state));
    }
    let Some(quote) = source.quote(person)? else {
        return Ok(status("terms_changed"));
    };
    for (field, expected) in [("quote", &quote.terms), ("pricing_context", &quote.context)] {
        let raw = offer.try_get::<Option<&str>, _>(field)?;
        if raw
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .as_ref()
            != Some(expected)
        {
            return Ok(status("terms_changed"));
        }
    }
    if !source.reconciles(&quote)? {
        return Ok(status("financial_review"));
    }
    if sqlx::query("select id from private.allocation_history where idempotency_key=$1::text::uuid")
        .bind(&req)
        .fetch_optional(&mut *db)
        .await?
        .is_some()
    {
        return Ok(status("idempotency_conflict"));
    }
    // Keep the offer scoped until all derived writes and chat access changes
    // have succeeded. A concurrent calendar exclusion rolls the savepoint back.
    let mut tx = db.begin().await?;
    let changed=sqlx::query("update private.handoff_write_offers set status='accepting' where id=$1::text::uuid and status='pending' and expires_at>$2::text::timestamptz")
 .bind(&key).bind(utc(Timestamp::now())).execute(&mut *tx).await?;
    if changed.rows_affected() != 1 {
        tx.rollback().await?;
        return Ok(status("expired"));
    }
    release::transfer(&mut tx, claim, true).await?;
    let new = match allocate::transfer(&mut tx, &source.row, req.clone(), target.to_owned(), &quote)
        .await
    {
        Err(ReadError::Conflict) => {
            tx.rollback().await?;
            return Ok(status("conflict"));
        }
        v => v?,
    };
    sqlx::query("delete from private.handoff_write_waiting where job_id=$1::text::uuid")
        .bind(job)
        .execute(&mut *tx)
        .await?;
    for (offer_id,version) in bounded(sqlx::query_as::<_,(String,i32)>("select id::text,version from private.handoff_close_market where status='open' order by id for update").fetch_all(&mut *tx).await?)?{
 let changed=sqlx::query("update private.handoff_close_market set status='cancelled',version=$2 where id=$1::text::uuid and version=$3").bind(&offer_id).bind(version.checked_add(1).ok_or(STALE)?).bind(version).execute(&mut *tx).await?;
 if changed.rows_affected()!=1{return Err(STALE)}
 let info=json!({"substitution_id":key,"original_claim_id":claim,"replacement_claim_id":new,"basis":"accepted_directed_handover","migration_reconciliation":false});
 sqlx::query("insert into private.handoff_close_events(actor_id,action,resource_id,details) values(auth.uid(),'replacement.superseded_by_directed_handover',$1::text::uuid,$2::text::jsonb)").bind(offer_id).bind(info.to_string()).execute(&mut *tx).await?;
 }
    let n=sqlx::query("update private.handoff_write_offers set status='accepted',accepted_claim_id=$2::text::uuid,accept_request_id=$3::text::uuid,resolved_at=$4::text::timestamptz where id=$1::text::uuid and status='accepting'")
 .bind(&key).bind(&new).bind(req).bind(utc(Timestamp::now())).execute(&mut *tx).await?;
    if n.rows_affected() != 1 {
        return Err(STALE);
    }
    close(
        &mut tx,
        &key,
        "accepted",
        &users,
        json!({"source_claim_id":claim,"replacement_claim_id":new}),
    )
    .await?;
    tx.commit().await?;
    Ok(json!({"status":"confirmed","claim_id":new}))
}
