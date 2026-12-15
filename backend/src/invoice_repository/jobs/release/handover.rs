//! Batch eligibility for staff replacements. Cancellation and the new
//! acceptance run in a savepoint so a failed handover retains the original.
use super::*;
use sqlx::Connection;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Search {
    p_claim_id: String,
    #[serde(default)]
    p_search: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Command {
    p_claim_id: String,
    p_lecturer_id: String,
    p_terms_version: i32,
    p_expected_job_version: i32,
    p_request_id: String,
    p_reason: String,
}
fn status(s: &str) -> Value {
    json!({"status":s})
}
async fn source(db: &mut PgConnection, key: &str) -> Result<PgRow> {
    let row=sqlx::query("select job_id::text,lecturer_id::text,status,invoiced,emergency,job_status,billed,occupied,block,courses,staff from private.handover_claims where id=$1::text::uuid")
 .bind(key).fetch_optional(db).await?.ok_or(BAD)?;
    if flag(&row, "block")? && (!flag(&row, "courses")? || !flag(&row, "staff")?) {
        return Err(DENIED);
    }
    Ok(row)
}
pub(in crate::invoice_repository::jobs) async fn replaceable(
    db: &mut PgConnection,
    key: &str,
    row: &PgRow,
) -> Result<bool> {
    if text(row, "status")? != "confirmed"
        || !matches!(text(row, "job_status")?, "published" | "filled")
        || flag(row, "invoiced")?
        || flag(row, "billed")?
        || flag(row, "occupied")?
        || flag(row, "emergency")?
    {
        return Ok(false);
    }
    let actual=bounded(sqlx::query_as::<_,(String,String,bool)>("select s.starts_at::text,s.ends_at::text,s.released_at is not null from private.handover_sessions s
 where s.id=$1::text::uuid order by s.starts_at,s.ends_at limit 50001").bind(key).fetch_all(&mut *db).await?)?;
    if actual.is_empty() || actual.iter().any(|r| r.2) || stamp(&actual[0].0)? <= Timestamp::now() {
        return Ok(false);
    }
    let expected = bounded(
        sqlx::query_as::<_, (String, String)>(
            "select s.starts_at::text,s.ends_at::text from private.publication_slots s
 where s.job_id=$1::text::uuid order by s.starts_at,s.ends_at limit 50001",
        )
        .bind(text(row, "job_id")?)
        .fetch_all(db)
        .await?,
    )?;
    Ok(actual.into_iter().map(|(a, b, _)| (a, b)).eq(expected))
}

pub(in crate::invoice_repository::jobs) async fn allowed(
    db: &mut PgConnection,
    key: &str,
    now: Timestamp,
) -> Result<Option<BTreeSet<String>>> {
    let Some((provisional,approved,deadline))=sqlx::query_as::<_,(bool,bool,Option<String>)>("select b.provisional,b.authorized_publication,j.claim_deadline::text
 from private.handover_blocks b join private.publication_jobs j on j.id=b.job_id where b.job_id=$1::text::uuid").bind(key).fetch_optional(&mut *db).await? else{return Ok(None)};
    let mut ids = BTreeSet::new();
    if !provisional
        && approved
        && deadline
            .as_deref()
            .map(stamp)
            .transpose()?
            .is_none_or(|d| d > now)
    {
        let rows = bounded(
            sqlx::query_as::<_, (String, String, bool, Option<String>)>(
                "select lecturer_id::text,state,reserved,ends_at::text
 from private.handover_training_ends where job_id=$1::text::uuid limit 50001",
            )
            .bind(key)
            .fetch_all(db)
            .await?,
        )?;
        let mut latest =
            std::collections::HashMap::<String, (String, bool, Option<Timestamp>)>::new();
        for (id, state, reserved, end) in rows {
            let end = end.as_deref().map(stamp).transpose()?;
            let entry = latest.entry(id).or_insert((state, reserved, None));
            if let Some(end) = end {
                entry.2 = Some(entry.2.map_or(end, |current| current.max(end)));
            }
        }
        for (id, (state, reserved, end)) in latest {
            if state == "completed"
                || state == "qualified" && reserved && end.is_none_or(|t| t <= now)
            {
                ids.insert(id);
            }
        }
    }
    Ok(Some(ids))
}

pub(in crate::invoice_repository::jobs) async fn list(
    db: &mut PgConnection,
    p: Search,
) -> Result<Value> {
    authorize(db, Scope::Manager, false).await?;
    let key = id(&p.p_claim_id)?;
    let row = source(db, &key).await?;
    if !replaceable(db, &key, &row).await? {
        return Err(BAD);
    }
    candidates::replacements(
        db,
        text(&row, "job_id")?.into(),
        text(&row, "lecturer_id")?.into(),
        p.p_search,
    )
    .await
}

pub(in crate::invoice_repository::jobs) async fn replace(
    db: &mut PgConnection,
    p: Command,
) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    let request = id(&p.p_request_id)?;
    let key = id(&p.p_claim_id)?;
    let target = id(&p.p_lecturer_id)?;
    let why = reason(&p.p_reason, 5)?;
    let payload = json!({"action":"replace_lecturer","claim_id":key,"lecturer_id":target,"terms_version":p.p_terms_version,"version":p.p_expected_job_version,"reason":why});
    request_lock(db, &request).await?;
    let row = source(db, &key).await?;
    if let Some((old,claim,state))=sqlx::query_as::<_,(String,String,String)>("select r.payload::text,c.id::text,c.status from private.release_write_actions r join private.release_claims_v2 c on c.id=r.result where request_id=$1::text::uuid")
 .bind(&request).fetch_optional(&mut *db).await?{
 if serde_json::from_str::<Value>(&old).map_err(|_|INVALID)?!=payload{return Err(BAD)}
 return Ok(json!({"claim_id":claim,"status":state}))
 }
    let teacher = text(&row, "lecturer_id")?;
    if teacher == target {
        return Err(BAD);
    }
    sqlx::query("select set_config('luminovia.offer_id',$1,true),set_config('luminovia.teacher_id',$2,true)").bind(text(&row,"job_id")?).bind(&target).execute(&mut *db).await?;
    if sqlx::query("select id from private.allocate_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .is_none()
    {
        return Ok(status("not_eligible"));
    }
    let mut locks = [teacher, target.as_str()];
    locks.sort_unstable();
    for id in locks {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(id)
            .execute(&mut *db)
            .await?;
    }
    if !replaceable(db, &key, &row).await? {
        return Ok(status("unavailable"));
    }
    let old = Locked::load(db, key).await?;
    if old.version != p.p_expected_job_version {
        return Ok(status("terms_changed"));
    }
    let allowed = allowed(db, &old.job, Timestamp::now()).await?;
    if allowed.as_ref().is_some_and(|ids| !ids.contains(&target)) {
        return Ok(status("not_eligible"));
    }
    if sqlx::query("select id from private.allocation_history where idempotency_key=$1::text::uuid")
        .bind(&request)
        .fetch_optional(&mut *db)
        .await?
        .is_some()
    {
        return Err(BAD);
    }
    let mut tx = db.begin().await?;
    let cancellation: String = crate::invoice_repository::request_keys::fresh()?;
    old.release(&mut tx, &cancellation, why, false).await?;
    if allowed.is_some() {
        sqlx::query("update private.handover_write_blocks set authorized_publication=true where job_id=$1::text::uuid and not authorized_publication").bind(&old.job).execute(&mut *tx).await?;
        sqlx::query("insert into private.handover_write_approvals(job_id,lecturer_id,request_id,approved_by,reason) values($1::text::uuid,$2::text::uuid,$3::text::uuid,auth.uid(),$4)")
 .bind(&old.job).bind(&target).bind(&request).bind(why).execute(&mut *tx).await?;
    }
    let version: i32 = sqlx::query_scalar(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_RELEASE_WRITE_JOBS_3,
    )
    .bind(old.version.checked_add(2).ok_or(STALE)?)
    .bind(
        crate::invoice_repository::single_capacity::Source::Release
            .capacity(&mut tx, &old.job)
            .await?,
    )
    .fetch_one(&mut *tx)
    .await?;
    let result = allocate::replace(
        &mut tx,
        &old.job,
        &target,
        &request,
        p.p_terms_version,
        version,
    )
    .await?;
    if result["status"] != "confirmed" {
        tx.rollback().await?;
        return Ok(result);
    }
    let new = result["claim_id"].as_str().ok_or(INVALID)?;
    sqlx::query("insert into private.release_write_events(claim_id,actor_id,event_type) values ($1::text::uuid,auth.uid(),'substituted_out')").bind(&old.claim).execute(&mut *tx).await?;
    sqlx::query("insert into private.release_write_actions(actor_id,request_id,payload,result) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid)")
 .bind(request).bind(payload.to_string()).bind(new).execute(&mut *tx).await?;
    audit(
        &mut tx,
        "assignment.lecturer_replaced",
        &old.job,
        json!({"source_claim_id":old.claim,"replacement_claim_id":new}),
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}
