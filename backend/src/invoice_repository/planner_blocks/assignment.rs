use super::*;
mod offer;
mod wire_read_dao;
use offer::Access;
pub(in crate::invoice_repository) use wire_read_dao::signatures;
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
pub(super) async fn eligibility(db: &mut PgConnection, key: &str) -> Result<&'static str> {
    Ok(decision(db, key).await?.label())
}

async fn decision(db: &mut PgConnection, key: &str) -> Result<Access> {
    let now = Timestamp::now();
    let mut slots = wire_read_dao::eligibility(db, key, None);
    let mut outcome = None;
    while let Some(row) = std::future::poll_fn(|cx| slots.as_mut().poll_next(cx)).await {
        let access = offer::access(&row?, now)?;
        if access == Access::Unavailable || outcome.is_some_and(|prior| prior != access) {
            return Ok(Access::Unavailable);
        }
        outcome = Some(access);
    }
    Ok(outcome.unwrap_or(Access::Unavailable))
}
async fn in_progress(db: &mut PgConnection, key: &str) -> Result<bool> {
    let now = Timestamp::now();
    // Two independent streams of boundaries avoid multiplying job and
    // assignment sessions. A single future match prevents a reservation.
    let mut windows = wire_read_dao::eligibility(db, key, Some(utc(now)));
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
    crate::invoice_repository::context_dao::Lock::key(person)
        .acquire(&mut *db)
        .await?;
    crate::invoice_repository::row_dao::block_respond_job(&key)
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let access = decision(db, &key).await?;
    if access == Access::Unavailable || desired == "reserved" && access != Access::Reserve {
        return Err(DENIED);
    }
    if desired == "reserved" && in_progress(db, &key).await? {
        return Err(BAD);
    }
    let action_at = jiff::Timestamp::now().to_string();
    if wire_read_dao::respond(db, &key, desired, action_at).await? {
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
    local_context!(&mut *db,
        "offer_id" => &key,
        "teacher_id" => &person,
    )
    .await?;
    crate::invoice_repository::context_dao::Lock::key(&person)
        .acquire(&mut *db)
        .await?;
    let prior: Option<(String, String, String)> =
        crate::invoice_repository::projection_dao::allocation_history_for_idempotency_key_details(
            &token,
        )
        .record_optional(&mut *db)
        .await?;
    if let Some((claim, job, status)) = prior {
        if job != key {
            return Ok(json!({"status":"idempotency_conflict"}));
        }
        wire_read_dao::approval(db, &key, &person, &token)
            .await?
            .ok_or(DENIED)?;
        return Ok(json!({"status":status,"claim_id":claim}));
    }
    let (terms, lifecycle): (i32, i32) =
        crate::invoice_repository::projection_dao::block_assign_job_for_id(&key)
            .record_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
    let version: i32 =
        crate::invoice_repository::projection_dao::block_assign_import_for_job_id(&key)
            .scalar_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
    if version != p.p_version {
        return Err(STALE);
    }
    match decision(db, &key).await? {
        Access::SelfClaim => (),
        Access::Reserve => {
            wire_read_dao::reserved(&mut *db, &key, &person)
                .await?
                .ok_or(DENIED)?;
        }
        _ => return Err(DENIED),
    }
    crate::invoice_repository::insert_dao::block_assign_approvals(
        &mut *db, &key, &person, &token, reason,
    )
    .await?;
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
        wire_read_dao::remove_approval(db, &key, &person, &token).await?;
    }
    Ok(outcome)
}
