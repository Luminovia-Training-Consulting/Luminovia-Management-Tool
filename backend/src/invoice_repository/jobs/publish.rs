//! Reviewed openings, invitations and cancellations. Serialize edits on the
//! job before changing a plan. Replays return the original receipt.
use super::{
    super::{canonical::canonical, exchange::publication, period::stamp},
    *,
};
use jiff::Timestamp;
use sqlx::postgres::PgRow;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Action {
    p_job_id: String,
    p_request_id: String,
    p_action: String,
    p_expected_version: i32,
    p_payload: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Schedule {
    audience: String,
    opens_at: Option<String>,
    selection_ends_at: Option<String>,
    lecturer_ids: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    lecturer_id: String,
}
fn time(row: &PgRow, key: &str) -> Result<Option<Timestamp>> {
    row.try_get::<Option<&str>, _>(key)?.map(stamp).transpose()
}
pub(super) fn when(raw: Option<&str>) -> Result<Option<Timestamp>> {
    raw.map(|s| {
        let explicit = s.ends_with('Z')
            || s.as_bytes()
                .iter()
                .rev()
                .nth(5)
                .is_some_and(|c| matches!(c, b'+' | b'-'))
                && s.as_bytes().iter().rev().nth(2) == Some(&b':');
        if !explicit {
            return Err(BAD);
        }
        let ts = s.parse::<Timestamp>().map_err(|_| BAD)?;
        if ts.as_nanosecond() % 1000 != 0 {
            return Err(BAD);
        }
        Ok(ts)
    })
    .transpose()
}
pub(super) async fn read(db: &mut PgConnection, p: Job) -> Result<Value> {
    authorize(db, Scope::Manager, false).await?;
    plan(db, &id(&p.p_job_id)?).await
}
async fn plan(db: &mut PgConnection, key: &str) -> Result<Value> {
    let now = Timestamp::now();
    let row=sqlx::query("select status,time_zone,lifecycle_version,state,audience,opens_at::text,selection_ends_at::text
 from private.market_plans where id=$1::text::uuid").bind(key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let state: Option<&str> = row.try_get("state")?;
    let until = time(&row, "selection_ends_at")?;
    let rows=sqlx::query("select lecturer_id::text,display_name,cancelled_at is not null as cancelled,accepted
 from private.market_invitations where job_id=$1::text::uuid order by display_name,lecturer_id limit 41").bind(key).fetch_all(db).await?;
    if rows.len() > 40 {
        return Err(ReadError::TooLarge);
    }
    let mut guests = Vec::with_capacity(rows.len());
    for guest in rows {
        let status = if guest.try_get("accepted")? {
            "accepted"
        } else if guest.try_get::<bool, _>("cancelled")?
            || matches!(state, Some("cancelled" | "blocked"))
        {
            "cancelled"
        } else if until.is_some_and(|t| t <= now) {
            "expired"
        } else if state == Some("scheduled") {
            "scheduled"
        } else {
            "available"
        };
        guests.push(json!({"id":guest.try_get::<&str,_>("lecturer_id")?,"name":guest.try_get::<&str,_>("display_name")?,"status":status}));
    }
    Ok(
        json!({"version":row.try_get::<i32,_>("lifecycle_version")?,"time_zone":row.try_get::<&str,_>("time_zone")?,
 "can_schedule":row.try_get::<&str,_>("status")?=="draft","state":state,"audience":row.try_get::<Option<&str>,_>("audience")?,
 "opens_at":time(&row,"opens_at")?.map(|t|t.to_string()),"selection_ends_at":until.map(|t|t.to_string()),"invitees":guests}),
    )
}
async fn bump(db: &mut PgConnection, key: &str, version: i32) -> Result<i32> {
    let next = version.checked_add(1).ok_or(STALE)?;
    let saved: i32 = sqlx::query_scalar(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_MARKET_WRITE_OFFERS,
    )
    .bind(key)
    .bind(next)
    .bind(version)
    .bind(
        crate::invoice_repository::single_capacity::Source::Publish
            .capacity(db, key)
            .await?,
    )
    .fetch_optional(db)
    .await?
    .ok_or(STALE)?;
    if saved != next {
        return Err(STALE);
    }
    Ok(next)
}
async fn audit(db: &mut PgConnection, key: &str, action: &str, details: Value) -> Result<()> {
    sqlx::query(crate::admin_activity::MARKET_WRITE_AUDIT)
        .bind(key)
        .bind(action)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(())
}

async fn publish_now(
    db: &mut PgConnection,
    key: &str,
    worker: &str,
    version: i32,
    job: &PgRow,
    checked: Option<&crate::invoice_repository::scheduled::OrderedSlots>,
) -> Result<()> {
    let claims: Vec<String> = sqlx::query_scalar(
        "select status from private.publication_claims where job_id=$1::text::uuid limit 50001",
    )
    .bind(key)
    .fetch_all(&mut *db)
    .await?;
    let count = super::super::period::bounded(claims)?.into_iter();
    let history = count.len() > 0;
    let staffed = count.filter(|s| s == "confirmed").count();
    if history && staffed == 0 {
        return Err(BAD);
    }
    if staffed > 0 {
        if job.try_get::<Option<&str>, _>("course_run_id")?.is_none() {
            return Err(BAD);
        }
        publication::staffed_start(db, key, checked).await?;
    }
    let status = if staffed >= job.try_get::<i32, _>("capacity")? as usize {
        "filled"
    } else {
        "published"
    };
    let next = version.checked_add(1).ok_or(STALE)?;
    crate::invoice_repository::authoring::offer(db, key, status).await?;
    let n = sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_MARKET_WRITE_OFFERS_2,
    )
    .bind(key)
    .bind(status)
    .bind(next)
    .bind(version)
    .bind(
        crate::invoice_repository::single_capacity::Source::Publish
            .capacity(db, key)
            .await?,
    )
    .execute(&mut *db)
    .await?;
    crate::invoice_repository::authoring::clear(db).await?;
    if n.rows_affected() != 1 {
        return Err(STALE);
    }
    audit(
        db,
        key,
        "job.lifecycle.published",
        json!({"source_job_id":key,"reason":"","prior_version":version}),
    )
    .await?;
    let payload = json!({"job_id":key,"action":"published","version":version,"values":{}});
    sqlx::query("insert into private.market_write_actions(actor_id,request_id,payload,result) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid)")
 .bind(worker).bind(payload.to_string()).bind(key).execute(db).await?;
    Ok(())
}
async fn schedule(
    db: &mut PgConnection,
    key: &str,
    job: &PgRow,
    mut s: Schedule,
    exists: bool,
) -> Result<()> {
    if s.lecturer_ids.len() > 40
        || !matches!(s.audience.as_str(), "marketplace" | "priority" | "selected")
    {
        return Err(BAD);
    }
    for lecturer in &mut s.lecturer_ids {
        *lecturer = id(lecturer)?;
    }
    s.lecturer_ids.sort_unstable();
    s.lecturer_ids.dedup();
    let opens = when(s.opens_at.as_deref())?;
    let cutoff = when(s.selection_ends_at.as_deref())?;
    // A selected audience already requires the entire locked schedule.
    // Keep the index-only lookup for plans without candidate validation.
    let checked = if s.lecturer_ids.is_empty() {
        None
    } else {
        Some(candidates::validate(db, key, &s.lecturer_ids).await?)
    };
    let first = if let Some(slots) = &checked {
        slots.times.first().ok_or(BAD)?.0
    } else {
        let start:String=sqlx::query_scalar("select starts_at::text from private.publication_slots s where job_id=$1::text::uuid order by s.starts_at limit 1")
            .bind(key).fetch_optional(&mut *db).await?.ok_or(BAD)?;
        stamp(&start)?
    };
    let deadline = time(job, "claim_deadline")?.unwrap_or(first);
    let last = deadline.min(first);
    let market = s.audience == "marketplace";
    let now = Timestamp::now();
    let at = opens.unwrap_or(now);
    if opens.is_some_and(|t| t <= now)
        || at >= last
        || deadline > first
        || (market && (cutoff.is_some() || !s.lecturer_ids.is_empty()))
        || (!market && (cutoff.is_none_or(|t| t <= at || t > last) || s.lecturer_ids.is_empty()))
    {
        return Err(BAD);
    }
    let version = bump(db, key, job.try_get("lifecycle_version")?).await?;
    let stmt = if exists {
        "update private.market_write_plans set reviewed_by=auth.uid(),job_version=$2,state='scheduled',audience=$3,opens_at=$4::text::timestamptz,selection_ends_at=$5::text::timestamptz,worker_request_id=$6::text::uuid
 where job_id=$1::text::uuid returning worker_request_id::text"
    } else {
        "insert into private.market_write_plans(job_id,reviewed_by,job_version,state,audience,opens_at,selection_ends_at,worker_request_id)
 values($1::text::uuid,auth.uid(),$2,'scheduled',$3,$4::text::timestamptz,$5::text::timestamptz,$6::text::uuid) returning worker_request_id::text"
    };
    let worker: String = sqlx::query_scalar(stmt)
        .bind(key)
        .bind(version)
        .bind(s.audience)
        .bind(at.to_string())
        .bind(cutoff.map(|t| t.to_string()))
        .bind(crate::invoice_repository::request_keys::fresh()?)
        .fetch_one(&mut *db)
        .await?;
    if exists {
        sqlx::query("delete from private.market_write_guests where job_id=$1::text::uuid")
            .bind(key)
            .execute(&mut *db)
            .await?;
    }
    if !s.lecturer_ids.is_empty() {
        sqlx::query("insert into private.market_write_guests(job_id,lecturer_id) select $1::text::uuid,person from unnest($2::text[]::uuid[]) person")
 .bind(key).bind(s.lecturer_ids).execute(&mut *db).await?;
    }
    if opens.is_none() {
        if cutoff.is_some_and(|t| t <= Timestamp::now()) {
            return Err(BAD);
        }
        sqlx::query("update private.market_write_plans set state=$2 where job_id=$1::text::uuid")
            .bind(key)
            .bind(if market { "released" } else { "active" })
            .execute(&mut *db)
            .await?;
        publish_now(db, key, &worker, version, job, checked.as_ref()).await?;
    }
    Ok(())
}

pub(super) async fn apply(db: &mut PgConnection, p: Action) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    let key = id(&p.p_job_id)?;
    let req = id(&p.p_request_id)?;
    if !p.p_payload.is_object() || canonical(&p.p_payload).len() > 4096 {
        return Err(BAD);
    }
    let input =
        json!({"action":p.p_action,"job":key,"version":p.p_expected_version,"payload":p.p_payload});
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('job-publication:'||auth.uid()::text||$1,0))").bind(&req).execute(&mut *db).await?;
    if let Some((old,receipt))=sqlx::query_as::<_,(String,String)>("select input::text,receipt::text from private.market_write_requests where request_id=$1::text::uuid")
 .bind(&req).fetch_optional(&mut *db).await?{
 if serde_json::from_str::<Value>(&old).map_err(|_|INVALID)?!=input{return Err(BAD)}
 return serde_json::from_str(&receipt).map_err(|_|INVALID)
 }
    let job=sqlx::query("select lifecycle_version,status,capacity,course_run_id::text,claim_deadline::text from private.market_write_offers where id=$1::text::uuid for update")
 .bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let version = job.try_get::<i32, _>("lifecycle_version")?;
    if version != p.p_expected_version {
        return Err(STALE);
    }
    let draft = job.try_get::<&str, _>("status")? == "draft";
    let prior=sqlx::query("select job_version,state,selection_ends_at::text from private.market_write_plans where job_id=$1::text::uuid for update")
 .bind(&key).fetch_optional(&mut *db).await?;
    let state = prior
        .as_ref()
        .map(|r| r.try_get::<&str, _>("state"))
        .transpose()?;
    match p.p_action.as_str() {
        "schedule" if draft && !matches!(state, Some("scheduled" | "active")) => {
            schedule(
                db,
                &key,
                &job,
                serde_json::from_value(p.p_payload).map_err(|_| BAD)?,
                prior.is_some(),
            )
            .await?;
        }
        "cancel"
            if p.p_payload == json!({})
                && (state == Some("scheduled") || draft && state == Some("active")) =>
        {
            sqlx::query("update private.market_write_plans set state='cancelled' where job_id=$1::text::uuid").bind(&key).execute(&mut *db).await?;
            bump(db, &key, version).await?;
        }
        "cancel_invitation" if matches!(state, Some("scheduled" | "active")) => {
            let Target { lecturer_id } = serde_json::from_value(p.p_payload).map_err(|_| BAD)?;
            let target = id(&lecturer_id)?;
            let row = prior.as_ref().ok_or(BAD)?;
            if time(row, "selection_ends_at")?.is_none_or(|t| t <= Timestamp::now()) {
                return Err(BAD);
            }
            if state == Some("scheduled") && row.try_get::<i32, _>("job_version")? != version {
                return Err(STALE);
            }
            let cancelled_at = jiff::Timestamp::now().to_string();
            let n=sqlx::query("update private.market_write_guests set cancelled_at=$3::text::timestamptz
 where job_id=$1::text::uuid and lecturer_id=$2::text::uuid and cancelled_at is null
 and not exists(select from private.publication_claims c where c.job_id=$1::text::uuid and c.lecturer_id=$2::text::uuid and c.status='confirmed')")
 .bind(&key).bind(target).bind(cancelled_at).execute(&mut *db).await?;
            if n.rows_affected() != 1 {
                return Err(BAD);
            }
            let next = bump(db, &key, version).await?;
            sqlx::query(
                "update private.market_write_plans set job_version=$2 where job_id=$1::text::uuid",
            )
            .bind(&key)
            .bind(next)
            .execute(&mut *db)
            .await?;
        }
        _ => return Err(BAD),
    }
    let result = plan(db, &key).await?;
    audit(
        db,
        &key,
        &format!("job.publication.{}", p.p_action),
        json!({"job_version":result["version"],"state":result["state"]}),
    )
    .await?;
    sqlx::query("insert into private.market_write_requests(actor_id,request_id,job_id,input,receipt) values(auth.uid(),$1::text::uuid,$2::text::uuid,$3::text::jsonb,$4::text::jsonb)")
 .bind(req).bind(key).bind(input.to_string()).bind(result.to_string()).execute(db).await?;
    Ok(result)
}
