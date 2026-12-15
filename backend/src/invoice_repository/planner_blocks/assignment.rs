use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Response {
    p_job_id: String,
    p_action: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Confirm {
    p_job_id: String,
    p_lecturer_id: String,
    p_version: i32,
    p_request_id: String,
    p_reason: String,
}
pub(crate) const OFFER: &str = "select status,authorized_publication,claim_deadline::text,starts_at::text,allowed,provisional,qualification
 from private.block_offer_slots where job_id=$1::text::uuid";
pub(crate) const PRIOR: &str =
    "select status,authorized_publication,claim_deadline::text,assigned,boundary::text
 from private.block_prior_windows where job_id=$1::text::uuid and boundary>$2::text::timestamptz";

pub(super) async fn eligibility(db: &mut PgConnection, key: &str) -> Result<&'static str> {
    let now = Timestamp::now();
    let mut slots = sqlx::query(OFFER).bind(key).fetch(db);
    let mut offer = None;
    while let Some(row) = std::future::poll_fn(|cx| slots.as_mut().poll_next(cx)).await {
        let row = row?;
        if row
            .try_get::<Option<&str>, _>("starts_at")?
            .map(stamp)
            .transpose()?
            .is_some_and(|start| start <= now)
        {
            return Ok("unavailable");
        }
        offer = Some(row);
    }
    let Some(row) = offer else {
        return Ok("unavailable");
    };
    let past = |index: usize| -> Result<bool> {
        Ok(row
            .try_get::<Option<&str>, _>(index)?
            .map(stamp)
            .transpose()?
            .is_some_and(|t| t <= now))
    };
    if row.try_get::<&str, _>(0)? != "published"
        || !row.try_get::<bool, _>(1)?
        || past(2)?
        || !row.try_get::<bool, _>(4)?
    {
        return Ok("unavailable");
    }
    if row.try_get::<bool, _>(5)? {
        return Ok("interest");
    }
    Ok(match row.try_get::<Option<&str>, _>(6)? {
        Some("completed") => "self_claim",
        Some("qualified") => "reserve",
        _ => "interest",
    })
}
async fn in_progress(db: &mut PgConnection, key: &str) -> Result<bool> {
    let now = Timestamp::now();
    // Two independent streams of boundaries avoid multiplying job and
    // assignment sessions. A single future match prevents a reservation.
    let mut windows = sqlx::query(PRIOR).bind(key).bind(utc(now)).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| windows.as_mut().poll_next(cx)).await {
        let row = row?;
        if row.try_get::<bool, _>("assigned")?
            || (row.try_get::<&str, _>("status")? == "published"
                && row.try_get::<bool, _>("authorized_publication")?
                && row
                    .try_get::<Option<&str>, _>("claim_deadline")?
                    .map(stamp)
                    .transpose()?
                    .is_none_or(|t| t > now))
        {
            return Ok(true);
        }
    }
    Ok(false)
}
pub(super) async fn respond(db: &mut PgConnection, p: Response) -> Result<Value> {
    let (person, _, teacher) = actor(db).await?;
    if !teacher {
        return Err(DENIED);
    }
    let key = id(&p.p_job_id)?;
    target(db, &key).await?;
    let desired = match p.p_action.as_str() {
        "reserve" => "reserved",
        "interest" => "interested",
        _ => return Err(BAD),
    };
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(person)
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.block_respond_job where id=$1::text::uuid for update")
        .bind(&key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let access = eligibility(db, &key).await?;
    if access == "unavailable" || desired == "reserved" && access != "reserve" {
        return Err(DENIED);
    }
    if desired == "reserved" && in_progress(db, &key).await? {
        return Err(BAD);
    }
    let action_at = jiff::Timestamp::now().to_string();
    let result=sqlx::query("insert into private.block_respond_answers as a(job_id,lecturer_id,response) values($1::text::uuid,auth.uid(),$2) on conflict(job_id,lecturer_id) do update set response=excluded.response,changed_at=$3::text::timestamptz where a.response is distinct from excluded.response").bind(&key).bind(desired).bind(action_at).execute(&mut *db).await?;
    if result.rows_affected() != 0 {
        audit(db, &key, desired, json!({})).await?
    }
    review::detail(db, &key).await
}
pub(super) async fn confirm(db: &mut PgConnection, p: Confirm) -> Result<Value> {
    manager(db).await?;
    let key = id(&p.p_job_id)?;
    let person = id(&p.p_lecturer_id)?;
    let token = id(&p.p_request_id)?;
    let reason = p.p_reason.trim_matches(' ');
    if !(5..=1000).contains(&reason.chars().count()) {
        return Err(BAD);
    }
    target(db, &key).await?;
    sqlx::query("select set_config('luminovia.offer_id',$1,true),set_config('luminovia.teacher_id',$2,true)").bind(&key).bind(&person).execute(&mut *db).await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(&person)
        .execute(&mut *db)
        .await?;
    let prior:Option<(String,String,String)>=sqlx::query_as("select id::text,job_id::text,status from private.allocation_history where idempotency_key=$1::text::uuid")
 .bind(&token).fetch_optional(&mut *db).await?;
    if let Some((claim, job, status)) = prior {
        if job != key {
            return Ok(json!({"status":"idempotency_conflict"}));
        }
        sqlx::query("select job_id from private.block_assign_approvals where job_id=$1::text::uuid and lecturer_id=$2::text::uuid and request_id=$3::text::uuid").bind(&key).bind(&person).bind(&token).fetch_optional(db).await?.ok_or(DENIED)?;
        return Ok(json!({"status":status,"claim_id":claim}));
    }
    let (terms,lifecycle):(i32,i32)=sqlx::query_as("select terms_version,lifecycle_version from private.block_assign_job where id=$1::text::uuid for update").bind(&key).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    let version: i32 = sqlx::query_scalar(
        "select version from private.block_assign_import where job_id=$1::text::uuid for share",
    )
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(BAD)?;
    if version != p.p_version {
        return Err(STALE);
    }
    match eligibility(db, &key).await? {
        "self_claim" => (),
        "reserve" => {
            sqlx::query("select job_id from private.block_answers where job_id=$1::text::uuid and lecturer_id=$2::text::uuid and response='reserved'").bind(&key).bind(&person).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        }
        _ => return Err(DENIED),
    }
    sqlx::query("insert into private.block_assign_approvals(job_id,lecturer_id,request_id,approved_by,reason) values($1::text::uuid,$2::text::uuid,$3::text::uuid,auth.uid(),$4)").bind(&key).bind(&person).bind(&token).bind(reason).execute(&mut *db).await?;
    let outcome=jobs::block_manual(db,json!({"p_job_id":key,"p_lecturer_id":person,"p_terms_version":terms,"p_expected_job_version":lifecycle,"p_request_id":token})).await?;
    if outcome["status"] == "confirmed" {
        audit(
            db,
            &key,
            "assignment_confirmed",
            json!({"lecturer_id":person,"claim_id":outcome["claim_id"],"reason":reason}),
        )
        .await?;
    } else {
        sqlx::query("delete from private.block_assign_approvals where job_id=$1::text::uuid and lecturer_id=$2::text::uuid and request_id=$3::text::uuid and approved_by=auth.uid()").bind(key).bind(person).bind(token).execute(db).await?;
    }
    Ok(outcome)
}
