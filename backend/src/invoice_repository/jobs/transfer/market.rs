//! Open and invited replacements. Keep the original assignment intact until
//! its successor has accepted the current terms and the whole block is free.
use super::*;
use crate::invoice_repository::preferences::inbox::replacement::{candidate, eligible};
use std::collections::BTreeMap;

pub(in crate::invoice_repository::jobs) async fn assignments(
    db: &mut PgConnection,
    _: Empty,
) -> Result<Value> {
    let rows=bounded(sqlx::query("select id::text,job_id::text,title,display_name,own from private.swap_assignments_v2 order by title,id limit 50001").fetch_all(&mut *db).await?)?;
    let first_start =
        crate::invoice_repository::jobs::release::starts::load(db, &rows, "id").await?;
    let first_job = crate::invoice_repository::jobs::release::starts::jobs(db, &rows).await?;
    let mut list = vec![];
    let now = Timestamp::now();
    for r in rows {
        let Some(start) = first_job.get(text(&r, "job_id")?) else {
            continue;
        };
        if *start <= now
            || (flag(&r, "own")?
                && first_start
                    .get(text(&r, "id")?)
                    .is_none_or(|t| short(t.as_microsecond())))
        {
            continue;
        }
        list.push(json!({"claim_id":text(&r,"id")?,"job_id":text(&r,"job_id")?,"title":text(&r,"title")?,"lecturer":r.try_get::<Option<&str>,_>("display_name")?}));
    }
    Ok(Value::Array(list))
}

fn quote(r: &PgRow, slots: &OrderedSlots, actor: &PgRow) -> Result<Value> {
    let Some(fee) = Offer::from_times(r, &slots.rows, &slots.times)?.for_teacher(actor)? else {
        return Ok(Value::Null);
    };
    Ok(
        json!({"amount":money(fee.rate.into())?,"total_amount":money(fee.total.into())?,"currency":text(r,"currency")?,
 "rate_unit":text(r,"rate_unit")?,"terms":r.try_get::<Option<&str>,_>("terms")?,"terms_version":candidates::terms(r,actor)?}),
    )
}

pub(in crate::invoice_repository::jobs) async fn board(
    db: &mut PgConnection,
    _: Empty,
) -> Result<Value> {
    let actor=sqlx::query("select senior,mode,percent::text,daily_rate::text,currency,compensation_version from private.discovery_identity").fetch_one(&mut *db).await?;
    let mut list = vec![];
    let now = Timestamp::now();
    let mut before = None::<String>;
    let mut after = None::<String>;
    // Page before fetching commercial details. Ineligible rows never consume
    // one of the 200 visible positions.
    while list.len() < 200 {
        let rows=sqlx::query("select id::text,title,status,assignment,job_status,lifecycle_version,job_version,involved,manager,teacher,unblocked,invited,invoiced,assigned,emergency,rejected,
 created_at::text,urgent,version,mode,reason,own,job_id::text,time_zone,terms,terms_version,rate_unit,delivery_type,amount::text,total_amount::text,currency,
 pricing_mode,gross_amount::text,gross_total_amount::text,platform_percent_override::text,platform_share_fixed_total::text,platform_share_per_teaching_day::text,regular_percent::text,senior_percent::text,training_components::text,capacity::int
 from private.swap_board b where $1::text is null or b.created_at<$1::text::timestamptz or (b.created_at=$1::text::timestamptz and b.id>$2::text::uuid)
 order by b.created_at desc,b.id limit 200").bind(&before).bind(&after).fetch_all(&mut *db).await?;
        let Some(last) = rows.last() else { break };
        before = Some(last.try_get("created_at")?);
        after = Some(last.try_get("id")?);
        let mut pending = BTreeSet::new();
        let mut visible = BTreeSet::new();
        for r in &rows {
            if candidate(r)? {
                pending.insert(r.try_get::<String, _>("id")?);
            }
            if flag(r, "manager")? || r.try_get::<Option<bool>, _>("involved")? == Some(true) {
                visible.insert(r.try_get::<String, _>("id")?);
            }
        }
        let ready = eligible(db, now, &pending).await?;
        visible.extend(ready.iter().cloned());
        let mut times = BTreeMap::<String, Vec<PgRow>>::new();
        if !visible.is_empty() {
            for s in bounded(sqlx::query("select offer_id::text,id::text,starts_at::text,ends_at::text,mode,overrides_enabled,override_mode from private.swap_times s where offer_id=any($1::text[]::uuid[]) limit 50001")
 .bind(visible.iter().collect::<Vec<_>>()).fetch_all(&mut *db).await?)?{
 times.entry(s.try_get("offer_id")?).or_default().push(s);
 }
        }
        for r in &rows {
            let key = text(r, "id")?;
            if !visible.contains(key) {
                continue;
            }
            let slots = OrderedSlots::new(times.remove(key).unwrap_or_default())?;
            let offer = if ready.contains(key) {
                quote(r, &slots, &actor)?
            } else {
                Value::Null
            };
            let mut sessions = vec![];
            for s in slots.rows {
                sessions.push(json!({"starts_at":instant(text(&s,"starts_at")?)?,"ends_at":instant(text(&s,"ends_at")?)?}));
            }
            let own = flag(r, "own")?;
            let manager = flag(r, "manager")?;
            let state = text(r, "status")?;
            let reason = if manager || own {
                Some(text(r, "reason")?)
            } else {
                None
            };
            list.push(json!({"id":key,"title":text(r,"title")?,"job_id":text(r,"job_id")?,"time_zone":text(r,"time_zone")?,"status":state,
 "mode":text(r,"mode")?,"emergency":flag(r,"urgent")?,"version":r.try_get::<i32,_>("version")?,"created_at":instant(text(r,"created_at")?)?,
 "can_cancel":state=="open"&&(manager||own&&flag(r,"teacher")?),"can_claim":!offer.is_null(),"quote":offer,"reason":reason,"sessions":sessions}));
            if list.len() == 200 {
                break;
            }
        }
        if rows.len() < 200 {
            break;
        }
    }
    list.sort_by_key(|v| v["emergency"] != true);
    Ok(Value::Array(list))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Open {
    p_claim_id: String,
    p_reason: String,
    p_mode: String,
    p_invited_user_ids: Vec<String>,
    p_emergency: bool,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Cancel {
    p_offer_id: String,
    p_expected_version: i32,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Take {
    p_offer_id: String,
    p_expected_version: i32,
    p_request_id: String,
    p_terms_version: i32,
}

struct Request {
    key: String,
    payload: Value,
    actor: String,
    teacher: bool,
}
impl Request {
    async fn lock(db: &mut PgConnection, raw: &str, payload: Value) -> Result<Self> {
        let key = id(raw)?;
        sqlx::query("select pg_advisory_xact_lock(hashtextextended('replacement:'||auth.uid()::text||$1,0))").bind(&key).execute(&mut *db).await?;
        let actor = sqlx::query_scalar(
            "select id::text from private.swap_write_people where active for share",
        )
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
        let teacher = sqlx::query_scalar("select teacher from private.market_actor")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
        Ok(Self {
            key,
            payload,
            actor,
            teacher,
        })
    }
    async fn receipt(&self, db: &mut PgConnection) -> Result<Option<Value>> {
        let prior=sqlx::query_as::<_,(String,String)>("select payload::text,result::text from private.swap_write_receipts where request_id=$1::text::uuid").bind(&self.key).fetch_optional(db).await?;
        let Some((payload, result)) = prior else {
            return Ok(None);
        };
        if serde_json::from_str::<Value>(&payload).map_err(|_| INVALID)? != self.payload {
            return Err(BAD);
        }
        Ok(Some(serde_json::from_str(&result).map_err(|_| INVALID)?))
    }
    async fn record(
        &self,
        db: &mut PgConnection,
        key: &str,
        event: &str,
        details: Value,
        result: &Value,
    ) -> Result<()> {
        sqlx::query(crate::admin_activity::SWAP_WRITE_EVENTS)
            .bind(event)
            .bind(key)
            .bind(details.to_string())
            .execute(&mut *db)
            .await?;
        sqlx::query("insert into private.swap_write_receipts(actor_id,request_id,payload,result) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::jsonb)").bind(&self.key).bind(self.payload.to_string()).bind(result.to_string()).execute(db).await?;
        Ok(())
    }
}

async fn notify(db: &mut PgConnection, key: &str, kind: &str, people: &[String]) -> Result<()> {
    if !people.is_empty() {
        crate::invoice_repository::notification_create::Notice::Market { kind, people }
            .insert(db, key)
            .await?;
    }
    Ok(())
}

pub(in crate::invoice_repository::jobs) async fn open(
    db: &mut PgConnection,
    p: Open,
) -> Result<Value> {
    let claim = id(&p.p_claim_id)?;
    let reason = p.p_reason.trim();
    let selected = p.p_mode == "selected";
    if !matches!(p.p_mode.as_str(), "open" | "selected")
        || !(5..=1000).contains(&reason.chars().count())
        || reason.contains('\0')
        || p.p_invited_user_ids.len() > 50
        || selected == p.p_invited_user_ids.is_empty()
    {
        return Err(BAD);
    }
    let invited = p
        .p_invited_user_ids
        .iter()
        .map(|s| id(s))
        .collect::<Result<Vec<_>>>()?;
    if invited.iter().collect::<BTreeSet<_>>().len() != invited.len() {
        return Err(BAD);
    }
    let request=Request::lock(db,&p.p_request_id,json!({"action":"request","claim":claim,"reason":reason,"mode":p.p_mode,"invited":invited,"emergency":p.p_emergency})).await?;
    scope(db, &claim).await?;
    let (teacher, job): (String, String) =
        sqlx::query_as("select lecturer_id::text,job_id::text from private.release_target")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if let Some(receipt) = request.receipt(db).await? {
        return Ok(receipt["id"].clone());
    }
    locks(db, &teacher, &teacher, &request.actor, &job, &claim).await?;
    let source = Source::load(db, true).await?.ok_or(BAD)?;
    if sqlx::query("select id from private.release_claims_v2 where id=$1::text::uuid and emergency union all select id from private.swap_write_offers where original_claim_id=$1::text::uuid and status='open'")
 .bind(&claim).fetch_optional(&mut *db).await?.is_some(){return Err(BAD)}
    let people = source
        .people(db, "", selected.then_some(invited.as_slice()))
        .await?;
    let mut recipients = Vec::new();
    for person in people {
        if person.state == "eligible" {
            recipients.push(person.row.try_get::<String, _>("id")?);
        }
    }
    if selected
        && recipients.iter().collect::<BTreeSet<_>>() != invited.iter().collect::<BTreeSet<_>>()
    {
        return Err(BAD);
    }
    let key: String =
        sqlx::query_scalar(crate::invoice_repository::business_activity::CREATED_SWAP_WRITE_NEW)
            .bind(&claim)
            .bind(reason)
            .bind(&p.p_mode)
            .bind(&invited)
            .bind(p.p_emergency)
            .bind(source.row.try_get::<i32, _>("lifecycle_version")?)
            .fetch_one(&mut *db)
            .await?;
    notify(db, &key, "replacement_available", &recipients).await?;
    request
        .record(
            db,
            &key,
            "replacement.opened",
            json!({"claim_id":claim,"mode":p.p_mode}),
            &json!({"id":key}),
        )
        .await?;
    Ok(Value::String(key))
}
async fn current(db: &mut PgConnection, key: &str, version: i32) -> Result<bool> {
    let item = sqlx::query_as::<_, (String, i32)>(
        "select status,version from private.swap_write_offers where id=$1::text::uuid for update",
    )
    .bind(key)
    .fetch_optional(db)
    .await?;
    Ok(item.is_some_and(|(s, v)| s == "open" && v == version))
}
pub(in crate::invoice_repository::jobs) async fn cancel(
    db: &mut PgConnection,
    p: Cancel,
) -> Result<Value> {
    let key = id(&p.p_offer_id)?;
    let version = p.p_expected_version;
    let request = Request::lock(
        db,
        &p.p_request_id,
        json!({"action":"cancel","offer":key,"version":version}),
    )
    .await?;
    sqlx::query("select id from private.swap_parties where id=$1::text::uuid and can_manage")
        .bind(&key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if request.receipt(db).await?.is_some() {
        return Ok(Value::String(key));
    }
    if !current(db, &key, version).await? {
        return Err(STALE);
    }
    let changed = sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_SWAP_WRITE_OFFERS,
    )
    .bind(&key)
    .bind(version.checked_add(1).ok_or(STALE)?)
    .bind(version)
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(STALE);
    }
    request
        .record(
            db,
            &key,
            "replacement.cancelled",
            json!({}),
            &json!({"id":key}),
        )
        .await?;
    Ok(Value::String(key))
}
fn status(value: &str) -> Value {
    json!({"status":value})
}

pub(in crate::invoice_repository::jobs) async fn take(
    db: &mut PgConnection,
    p: Take,
) -> Result<Value> {
    let key = id(&p.p_offer_id)?;
    let version = p.p_expected_version;
    let request = Request::lock(
        db,
        &p.p_request_id,
        json!({"action":"claim","offer":key,"version":version,"terms_version":p.p_terms_version}),
    )
    .await?;
    if !request.teacher {
        return Ok(status("not_eligible"));
    }
    if let Some(mut receipt) = request.receipt(db).await? {
        let state: Option<String> =
            sqlx::query_scalar("select status from private.swap_write_own where id=$1::text::uuid")
                .bind(receipt["claim_id"].as_str().ok_or(INVALID)?)
                .fetch_optional(db)
                .await?;
        receipt["status"] = json!(state.as_deref().unwrap_or("unavailable"));
        return Ok(receipt);
    }
    let Some((job,claim,proposer,teacher))=sqlx::query_as::<_,(String,String,String,String)>("select job_id::text,original_claim_id::text,requested_by::text,lecturer_id::text from private.swap_parties where id=$1::text::uuid")
 .bind(&key).fetch_optional(&mut *db).await? else{return Ok(status("unavailable"))};
    if teacher == request.actor {
        return Ok(status("not_eligible"));
    }
    sqlx::query("select set_config('luminovia.replacement_id',$1,true),set_config('luminovia.offer_id',$2,true),set_config('luminovia.teacher_id',$3,true)").bind(&key).bind(&job).bind(&request.actor).execute(&mut *db).await?;
    scope(db, &claim).await?;
    if sqlx::query("select id from private.release_target")
        .fetch_optional(&mut *db)
        .await?
        .is_none()
    {
        return Ok(status("unavailable"));
    }
    if let Err(e) = locks(db, &teacher, &request.actor, &proposer, &job, &claim).await {
        return match e {
            ReadError::Denied => Ok(status("unavailable")),
            e => Err(e),
        };
    }
    if !current(db, &key, version).await? {
        return Ok(status("unavailable"));
    }
    let Some(source) = Source::load(db, false).await? else {
        return Ok(status("unavailable"));
    };
    if short(source.dates.first)
        && (proposer == teacher
            || !sqlx::query_scalar::<_, bool>(
                "select proposer_can_manage from private.swap_parties where id=$1::text::uuid",
            )
            .bind(&key)
            .fetch_one(&mut *db)
            .await?)
    {
        return Err(BAD);
    }
    let Some(row)=sqlx::query("select status,assignment,job_status,lifecycle_version,job_version,teacher,unblocked,invited,invoiced,assigned,emergency,rejected from private.swap_board where id=$1::text::uuid").bind(&key).fetch_optional(&mut *db).await? else{return Ok(status("not_eligible"))};
    if !candidate(&row)?
        || !eligible(db, Timestamp::now(), &BTreeSet::from([key.clone()]))
            .await?
            .contains(&key)
    {
        return Ok(status("not_eligible"));
    }
    if sqlx::query("select id from private.allocation_history where idempotency_key=$1::text::uuid")
        .bind(&request.key)
        .fetch_optional(&mut *db)
        .await?
        .is_some()
    {
        return Ok(status("idempotency_conflict"));
    }
    let mut tx = db.begin().await?;
    release::transfer(&mut tx, &claim, false).await?;
    let result = match allocate::marketplace(
        &mut tx,
        job,
        request.actor.clone(),
        request.key.clone(),
        p.p_terms_version,
    )
    .await
    {
        Err(ReadError::Conflict) => status("conflict"),
        other => other?,
    };
    if result["status"] != "confirmed" {
        tx.rollback().await?;
        return Ok(result);
    }
    let new = result["claim_id"].as_str().ok_or(INVALID)?;
    if new == claim {
        return Err(STALE);
    }
    notify(&mut tx, &key, "replacement_completed", &[teacher]).await?;
    let changed = sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_SWAP_WRITE_OFFERS_2,
    )
    .bind(&key)
    .bind(version.checked_add(1).ok_or(STALE)?)
    .bind(new)
    .bind(utc(Timestamp::now()))
    .bind(version)
    .execute(&mut *tx)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(STALE);
    }
    request
        .record(
            &mut tx,
            &key,
            "replacement.completed",
            json!({"original_claim_id":claim,"replacement_claim_id":new}),
            &result,
        )
        .await?;
    tx.commit().await?;
    Ok(result)
}
