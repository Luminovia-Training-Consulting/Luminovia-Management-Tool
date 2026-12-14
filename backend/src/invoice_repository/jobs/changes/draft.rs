use super::*;
use crate::invoice_repository::training::receipts::fingerprint;
use validation::normalize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Save {
    p_id: Option<String>,
    p_claim_id: String,
    p_request_id: String,
    p_payload: Value,
    p_expected_version: i32,
}
pub(super) async fn lock(db: &mut PgConnection, claim: &str) -> Result<Actor> {
    sqlx::query("select id from private.amend_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select set_config('luminovia.amend_claim',$1,true)")
        .bind(claim)
        .execute(&mut *db)
        .await?;
    let staff = sqlx::query_scalar::<_, bool>(
        "select staff from private.change_claims where id=$1::text::uuid",
    )
    .bind(claim)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if !staff {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended('client-membership:'||auth.uid()::text,0))").execute(&mut *db).await?;
        sqlx::query("select id from private.amend_company for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    Actor::load(db).await
}
pub(super) async fn retry(
    db: &mut PgConnection,
    req: &str,
    payload: &Value,
) -> Result<Option<Value>> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('assignment-change-request:'||auth.uid()::text||$1,0))").bind(req).execute(&mut *db).await?;
    if let Some((old,result))=sqlx::query_as::<_,(String,String)>("select payload::text,result::text from private.amend_operations where request_id=$1::text::uuid").bind(req).fetch_optional(db).await?{
 if serde_json::from_str::<Value>(&old).map_err(|_|INVALID)?!=*payload{return Err(BAD)}
 return Ok(Some(json!(result)))
 }
    Ok(None)
}
pub(super) async fn receipt(
    db: &mut PgConnection,
    req: &str,
    payload: &Value,
    key: &str,
) -> Result<Value> {
    sqlx::query("insert into private.amend_operations(actor_id,request_id,payload,result) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid)").bind(req).bind(payload.to_string()).bind(key).execute(db).await?;
    Ok(json!(key))
}
pub(super) fn proposal(
    s: &Source,
    actor: &Actor,
    course: Option<&schedule::Course>,
    changes: &Value,
    new: bool,
) -> Result<Value> {
    let fields = changes.as_object().ok_or(BAD)?;
    let has = |k: &str| fields.contains_key(k);
    let old = &s.snapshot;
    let group = course.is_some_and(schedule::Course::group);
    if !s.staff
        && fields
            .keys()
            .any(|k| k != "sessions" && (group || !matches!(k.as_str(), "location" | "scope")))
    {
        return Err(DENIED);
    }
    if s.staff && has("location") && !s.disclosed {
        return Err(DENIED);
    }
    if group && s.staff && !actor.manager {
        return Err(DENIED);
    }
    let money = has("amount") || has("total_amount") || has("rate_unit");
    if money && old["lecturer_id"] != actor.id && !s.authority(actor) {
        return Err(DENIED);
    }
    if new
        && s.staff
        && ((money || has("terms")) && !has("direct_fee_correction")
            || has("sessions")
                && !has("direct_schedule_correction")
                && (!actor.manager || old["course_run_id"].is_null()))
    {
        return Err(BAD);
    }
    let proposal = if has("retire_session_id") {
        if fields.len() != 1 || !actor.correction || !s.staff {
            return Err(DENIED);
        }
        let key = id(changes["retire_session_id"].as_str().ok_or(BAD)?)?;
        let target = s
            .retirements(actor, course)?
            .into_iter()
            .find(|r| r["session_id"] == key)
            .ok_or(STALE)?;
        let remaining = old["sessions"]
            .as_array()
            .ok_or(INVALID)?
            .iter()
            .filter(|v| v["starts_at"] != target["starts_at"] || v["ends_at"] != target["ends_at"])
            .collect::<Vec<_>>();
        let mut value = normalize(
            old,
            &json!({"sessions":remaining,"total_amount":target["proposed_total_amount"]}),
        )?;
        value["retire_session_id"] = json!(key);
        value
    } else if has("direct_fee_correction") {
        if !s.correction(actor, group)? || !s.authority(actor) {
            return Err(DENIED);
        }
        if changes["direct_fee_correction"] != true
            || !changes["amount"].is_number()
            || !changes["total_amount"].is_number()
            || fields.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "direct_fee_correction" | "amount" | "total_amount" | "rate_unit"
                )
            })
        {
            return Err(BAD);
        }
        let mut values = changes.clone();
        values
            .as_object_mut()
            .ok_or(BAD)?
            .remove("direct_fee_correction");
        let mut value = normalize(old, &values)?;
        if !amounts::changed(old, &value)? {
            return Err(BAD);
        }
        value["direct_fee_correction"] = json!(true);
        value
    } else if has("direct_schedule_correction") {
        if !s.correction(actor, group)? || !s.editable(course)? {
            return Err(DENIED);
        }
        if fields.len() != 2
            || changes["direct_schedule_correction"] != true
            || !changes["sessions"].is_array()
        {
            return Err(BAD);
        }
        let normalized = normalize(old, &json!({"sessions":changes["sessions"]}))?;
        let next = &normalized["sessions"];
        if *next == old["sessions"]
            || next.as_array().ok_or(BAD)?.len() != old["sessions"].as_array().ok_or(INVALID)?.len()
        {
            return Err(BAD);
        }
        let mut value = normalize(
            old,
            &json!({"sessions":next,"total_amount":amounts::cash(amounts::total(old,next)?)?}),
        )?;
        value["direct_schedule_correction"] = json!(true);
        value
    } else {
        normalize(old, changes)?
    };
    if proposal["cancel"] == true && proposal != normalize(old, &json!({"cancel":true}))? {
        return Err(BAD);
    }
    if amounts::changed(old, &proposal)? && old["lecturer_id"] != actor.id && !s.authority(actor) {
        return Err(DENIED);
    }
    if actor.gross {
        validation::commission(s, &proposal)?;
    }
    Ok(proposal)
}
// Freeze the audit shape independently of later changes to the write view.
// Preserve SQL nulls, nested documents and the historical UTC precision.
fn previous_draft(row: &PgRow) -> Result<Value> {
    use crate::invoice_repository::records::instant;
    let mut snapshot = json!({"version":row.try_get::<i32,_>("version")?});
    for key in [
        "id",
        "claim_id",
        "requester_id",
        "lecturer_id",
        "reason",
        "status",
        "source_hash",
    ] {
        snapshot[key] = json!(text(row, key)?);
    }
    for key in [
        "manager_approved_by",
        "shared_schedule_group_id",
        "shared_schedule_offer_hash",
        "company_review_organisation_id",
    ] {
        snapshot[key] = json!(optional(row, key)?);
    }
    for key in [
        "requested_by_customer",
        "requires_coordination",
        "staff_direct",
    ] {
        snapshot[key] = json!(flag(row, key)?);
    }
    for key in [
        "manager_approved_at",
        "lecturer_approved_at",
        "created_at",
        "updated_at",
        "applied_at",
    ] {
        snapshot[key] = json!(optional(row, key)?.map(instant).transpose()?);
    }
    for key in [
        "original",
        "proposed",
        "company_review_patch",
        "company_review_price",
    ] {
        snapshot[key] = optional(row, key)?
            .map(serde_json::from_str::<Value>)
            .transpose()
            .map_err(|_| INVALID)?
            .unwrap_or(Value::Null);
    }
    Ok(snapshot)
}

pub(in crate::invoice_repository::jobs) async fn save(
    db: &mut PgConnection,
    p: Save,
) -> Result<Value> {
    let key = p.p_id.as_deref().map(id).transpose()?;
    let claim = id(&p.p_claim_id)?;
    let req = id(&p.p_request_id)?;
    let actor = lock(db, &claim).await?;
    let version = p.p_expected_version;
    let reason = p.p_payload["reason"].as_str().ok_or(BAD)?.trim();
    let changes = &p.p_payload["changes"];
    if p.p_payload.as_object().ok_or(BAD)?.len() != 2
        || !(5..=2000).contains(&reason.chars().count())
        || reason.contains('\0')
        || !changes.is_object()
    {
        return Err(BAD);
    }
    let payload =
        json!({"action":"save","id":key,"claim":claim,"values":p.p_payload,"version":version});
    if let Some(result) = retry(db, &req, &payload).await? {
        return Ok(result);
    }
    sqlx::query("select id from private.amend_claims for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let s = source::load(db, std::slice::from_ref(&claim))
        .await?
        .remove(&claim)
        .ok_or(DENIED)?;
    let course = if let Some(run) = optional(&s.row, "course_run_id")? {
        Some(
            schedule::load(db, vec![run.to_owned()])
                .await?
                .remove(run)
                .ok_or(STALE)?,
        )
    } else {
        None
    };
    let coordination = !s.staff && course.as_ref().is_some_and(schedule::Course::group);
    let next = proposal(&s, &actor, course.as_ref(), changes, key.is_none())?;
    validation::validate(db, &s, &next, course.as_ref(), coordination).await?;
    let encoded = s.encoded()?;
    let digest = fingerprint(&encoded);
    let (result, before) = if let Some(key) = key {
        let row=sqlx::query(
            "select id::text,claim_id::text,requester_id::text,lecturer_id::text,reason,status,version,
                    original::text,proposed::text,source_hash,manager_approved_by::text,
                    manager_approved_at::text,lecturer_approved_at::text,created_at::text,updated_at::text,
                    applied_at::text,requested_by_customer,shared_schedule_group_id::text,
                    shared_schedule_offer_hash,requires_coordination,staff_direct,company_review_patch::text,
                    company_review_organisation_id::text,company_review_price::text
             from private.amend_requests where id=$1::text::uuid for update"
        ).bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        if text(&row, "status")? != "draft"
            || row.try_get::<i32, _>("version")? != version
            || text(&row, "source_hash")? != digest
        {
            return Err(STALE);
        }
        let previous = previous_draft(&row)?;
        if sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_AMEND_REQUESTS,
        )
        .bind(&key)
        .bind(reason)
        .bind(next.to_string())
        .bind(coordination)
        .bind(version.checked_add(1).ok_or(STALE)?)
        .bind(utc(Timestamp::now()))
        .bind(version)
        .execute(&mut *db)
        .await?
        .rows_affected()
            != 1
        {
            return Err(STALE);
        }
        (key, previous)
    } else {
        if version != 0 {
            return Err(STALE);
        }
        let key = sqlx::query_scalar::<_, String>(
            crate::invoice_repository::business_activity::CREATED_AMEND_REQUESTS,
        )
        .bind(claim)
        .bind(text(&s.row, "lecturer_id")?)
        .bind(reason)
        .bind(encoded)
        .bind(next.to_string())
        .bind(digest)
        .bind(!s.staff)
        .bind(coordination)
        .fetch_one(&mut *db)
        .await?;
        (key, Value::Null)
    };
    let snapshot = json!({"before":before,"reason":reason,"proposed":next});
    sqlx::query("insert into private.amend_events(change_id,actor_id,action,previous_version,snapshot) values($1::text::uuid,auth.uid(),'saved',$2,$3::text::jsonb)").bind(&result).bind(version).bind(snapshot.to_string()).execute(&mut *db).await?;
    receipt(db, &req, &payload, &result).await
}
