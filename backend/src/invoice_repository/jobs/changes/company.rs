//! A customer can propose a new price. Only a separate financial decision
//! may alter an accepted gross charge. Normal approval changes course facts.
use super::*;
use crate::invoice_repository::{canonical::canonical, training::receipts::fingerprint};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Proposal {
    p_claim_id: String,
    p_payload: Value,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Decision {
    p_id: String,
    p_action: String,
    p_expected_version: i32,
    p_note: String,
    p_request_id: String,
}
fn prepare(s: &Source, edits: &Value) -> Result<(Value, Value, Value)> {
    let fields = edits.as_object().ok_or(BAD)?;
    if fields.is_empty()
        || fields.keys().any(|k| {
            !matches!(
                k.as_str(),
                "location"
                    | "scope"
                    | "title"
                    | "sessions"
                    | "gross_amount"
                    | "gross_total_amount"
                    | "rate_unit"
            )
        })
    {
        return Err(BAD);
    }
    let mut desired = json!({});
    for k in ["location", "scope", "sessions"] {
        if let Some(value) = fields.get(k) {
            desired[k] = value.clone();
        }
    }
    let mut proposed = validation::normalize(&s.snapshot, &desired)?;
    if let Some(title) = fields.get("title") {
        let title = title.as_str().ok_or(BAD)?.trim();
        if title.contains('\0') || !(1..=200).contains(&title.chars().count()) {
            return Err(BAD);
        }
        proposed["title"] = json!(title);
    }
    let mut patch = json!({});
    for k in ["title", "location", "scope", "sessions"] {
        if s.snapshot[k] != proposed[k] {
            patch[if k == "scope" { "description" } else { k }] = proposed[k].clone();
        }
    }
    let old = s.customer_price()?;
    let mut new = old.clone();
    if ["gross_amount", "gross_total_amount", "rate_unit"]
        .iter()
        .any(|&k| fields.contains_key(k))
    {
        if old.is_null()
            || fields
                .get("rate_unit")
                .is_some_and(|v| *v != old["rate_unit"])
        {
            return Err(BAD);
        }
        let rate = amounts::amount(&edits["gross_amount"])?;
        let total = amounts::amount(&edits["gross_total_amount"])?;
        if !(1..=999_999_999_999).contains(&rate)
            || !(1..=999_999_999_999).contains(&total)
            || old["rate_unit"] == "fixed_total" && rate != total
        {
            return Err(BAD);
        }
        new["amount"] = amounts::cash(rate)?;
        new["total_amount"] = amounts::cash(total)?;
        if amounts::changed(&old, &new)? {
            patch["gross_amount"] = new["amount"].clone();
            patch["gross_total_amount"] = new["total_amount"].clone();
        }
    }
    if patch == json!({}) {
        return Err(BAD);
    }
    Ok((proposed, patch, json!({"original":old,"proposed":new})))
}
async fn audit(db: &mut PgConnection, key: &str, action: &str, details: Value) -> Result<()> {
    sqlx::query("insert into private.proposal_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)").bind(format!("assignment.change.company_{action}")).bind(key).bind(details.to_string()).execute(db).await?;
    Ok(())
}
pub(in crate::invoice_repository::jobs) async fn submit(
    db: &mut PgConnection,
    p: Proposal,
) -> Result<Value> {
    let claim = id(&p.p_claim_id)?;
    let req = id(&p.p_request_id)?;
    let data = &p.p_payload;
    let reason = data["reason"].as_str().ok_or(BAD)?.trim();
    if canonical(data).len() > 65536
        || reason.contains('\0')
        || !(5..=2000).contains(&reason.chars().count())
        || data
            .as_object()
            .ok_or(BAD)?
            .keys()
            .any(|k| !matches!(k.as_str(), "reason" | "changes" | "source_version"))
        || data.get("source_version").is_some_and(|v| {
            !v.as_i64()
                .is_some_and(|n| (1..=i64::from(i32::MAX)).contains(&n))
        })
    {
        return Err(BAD);
    }
    sqlx::query("select id from private.amend_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select set_config('luminovia.amend_claim',$1,true),pg_advisory_xact_lock(hashtextextended('client-membership:'||auth.uid()::text,0))").bind(&claim).execute(&mut *db).await?;
    let company =
        sqlx::query_scalar::<_, String>("select id::text from private.amend_company for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let payload = json!({"action":"company_submit","claim":claim,"company":company,"values":data});
    if let Some(result) = draft::retry(db, &req, &payload).await? {
        return Ok(result);
    }
    let s = source::load(db, std::slice::from_ref(&claim))
        .await?
        .remove(&claim)
        .ok_or(DENIED)?;
    if !s.eligible {
        return Err(BAD);
    }
    if data
        .get("source_version")
        .is_some_and(|v| *v != s.snapshot["job_version"])
    {
        return Err(STALE);
    }
    let (proposed, patch, price) = prepare(&s, &data["changes"])?;
    let encoded = s.encoded()?;
    let key=sqlx::query_scalar::<_,String>("insert into private.proposal_submitted(claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,requested_by_customer,company_review_patch,company_review_organisation_id,company_review_price)
 values($1::text::uuid,auth.uid(),$2::text::uuid,$3,'submitted',$4::text::jsonb,$5::text::jsonb,$6,true,$7::text::jsonb,$8::text::uuid,$9::text::jsonb) returning id::text")
 .bind(&claim).bind(text(&s.row,"lecturer_id")?).bind(reason).bind(&encoded).bind(proposed.to_string()).bind(fingerprint(&encoded)).bind(patch.to_string()).bind(&company).bind(price.to_string()).fetch_one(&mut *db).await?;
    sqlx::query("insert into private.proposal_events(change_id,actor_id,action,previous_version,note) values($1::text::uuid,auth.uid(),'submitted',0,$2)").bind(&key).bind(reason).execute(&mut *db).await?;
    audit(
        db,
        &key,
        "submitted",
        json!({"claim_id":claim,"organisation_id":company}),
    )
    .await?;
    sqlx::query("insert into private.proposal_notifications(user_id,kind,resource_id) select id,'assignment_change',$1::text::uuid from private.proposal_reviewers").bind(&key).execute(&mut *db).await?;
    draft::receipt(db, &req, &payload, &key).await
}
pub(in crate::invoice_repository::jobs) async fn decide(
    db: &mut PgConnection,
    p: Decision,
) -> Result<Value> {
    let key = id(&p.p_id)?;
    let req = id(&p.p_request_id)?;
    let action = p.p_action.as_str();
    let note = p.p_note.trim();
    let version = p.p_expected_version;
    let approve = match action {
        "approve" => true,
        "reject" => false,
        _ => return Err(BAD),
    };
    if version < 1
        || note.contains('\0')
        || note.chars().count() > 2000
        || !approve && note.chars().count() < 5
    {
        return Err(BAD);
    }
    sqlx::query("select id from private.amend_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let actor = Actor::load(db).await?;
    if !actor.reviewer {
        return Err(DENIED);
    }
    sqlx::query("select set_config('luminovia.proposal_id',$1,true)")
        .bind(&key)
        .execute(&mut *db)
        .await?;
    let r=sqlx::query("select status,version,company_review_patch::text,claim_id::text,company_review_organisation_id::text,source_hash,reason from private.proposal_review").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let payload =
        json!({"action":format!("company_{action}"),"id":key,"version":version,"note":note});
    if let Some(result) = draft::retry(db, &req, &payload).await? {
        return Ok(result);
    }
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('company-assignment-review:'||$1,0))",
    )
    .bind(&key)
    .execute(&mut *db)
    .await?;
    if r.try_get::<i32, _>("version")? != version || text(&r, "status")? != "submitted" {
        return Err(STALE);
    }
    let claim = text(&r, "claim_id")?.to_owned();
    let company = text(&r, "company_review_organisation_id")?;
    let applied = if approve {
        let s = source::load(db, std::slice::from_ref(&claim))
            .await?
            .remove(&claim)
            .ok_or(STALE)?;
        let org = optional(&s.row, "ledger_company")?.or(optional(&s.row, "run_company")?);
        if org != Some(company)
            || !s.eligible
            || text(&r, "source_hash")? != fingerprint(&s.encoded()?)
        {
            return Err(STALE);
        }
        let patch = serde_json::from_str::<Value>(text(&r, "company_review_patch")?)
            .map_err(|_| INVALID)?;
        if patch.get("gross_amount").is_some() || patch.get("gross_total_amount").is_some() {
            return Err(STALE);
        }
        let mut native = fingerprint(&format!("company-assignment-change:{key}:{req}"));
        for i in [20, 16, 12, 8] {
            native.insert(i, '-');
        }
        let result = correction::company_edit(
            db,
            text(&s.row, "job_id")?,
            s.row.try_get("lifecycle_version")?,
            native,
            patch,
            text(&r, "reason")?,
        )
        .await?;
        if result["assignment_id"] != claim {
            return Err(STALE);
        }
        result
    } else {
        Value::Null
    };
    let now = utc(Timestamp::now());
    if sqlx::query("update private.proposal_review set status=$1,manager_approved_by=$2::text::uuid,manager_approved_at=$3::text::timestamptz,applied_at=$3::text::timestamptz,updated_at=$4::text::timestamptz,version=$5 where version=$6 and status='submitted' and id=$7::text::uuid")
 .bind(if approve{"applied"}else{"rejected"}).bind(approve.then_some(actor.id)).bind(approve.then_some(&now)).bind(&now).bind(version.checked_add(1).ok_or(STALE)?).bind(version).bind(&key).execute(&mut *db).await?.rows_affected()!=1{return Err(STALE)}
    sqlx::query("insert into private.proposal_events(change_id,actor_id,action,previous_version,note,snapshot) values($1::text::uuid,auth.uid(),$2,$3,$4,$5::text::jsonb)")
 .bind(&key).bind(if approve{"approved"}else{"rejected"}).bind(version).bind(note).bind(approve.then(||applied.to_string())).execute(&mut *db).await?;
    audit(
        db,
        &key,
        action,
        json!({"claim_id":claim,"organisation_id":company,"amendment_id":applied["amendment_id"]}),
    )
    .await?;
    if sqlx::query("update private.proposal_notifications set created_at=$1::text::timestamptz,read_at=null where resource_id=$2::text::uuid and user_id in(select user_id from private.proposal_client)").bind(now).bind(&key).execute(&mut *db).await?.rows_affected()==0{
 sqlx::query("insert into private.proposal_notifications(user_id,kind,resource_id) select user_id,'assignment_change',$1::text::uuid from private.proposal_client").bind(&key).execute(&mut *db).await?;
 }
    draft::receipt(db, &req, &payload, &key).await
}
