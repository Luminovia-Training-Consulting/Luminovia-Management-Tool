pub(super) mod dao;
use super::*;
use Failure::Blocked;
use dao::Transition;
use sqlx::postgres::PgRow;
pub(super) async fn run(db: &mut PgConnection) -> Result<u32> {
    let mut completed = 0;
    let due = dao::due(db).await?;
    for id in due {
        target(db, &id, 0, 0, "open").await?;
        // A cancelled, rescheduled or busy plan is not a failed publication.
        // Keep this lock if publishing rolls back to its savepoint.
        let Some(plan) = dao::plan(db).await? else {
            continue;
        };
        let mut save = db.begin().await?;
        match publish(&mut save, &id, &plan).await {
            Ok(()) => {
                save.commit().await?;
                completed += 1;
            }
            Err(error) => {
                save.rollback().await?;
                let code = error.resolve(true)?;
                let changed = dao::advance(db, Transition::Block).await?;
                if !transitioned(changed.rows_affected())? {
                    continue;
                }
                audit(
                    db,
                    None,
                    "job.publication.blocked",
                    &id,
                    json!({"result":code}),
                )
                .await?;
            }
        }
    }
    let ending = dao::ending(db).await?;
    for (id, status) in ending {
        target(db, &id, 0, 0, "close").await?;
        let Some(audience) = dao::closing_audience(db).await? else {
            continue;
        };
        let priority = audience == "priority";
        let changed = dao::advance(db, Transition::Close(priority)).await?;
        if !transitioned(changed.rows_affected())? {
            continue;
        }
        if priority && status == "published" {
            matching::recipients(db, &id, false).await?;
        }
        completed += 1;
    }
    Ok(completed)
}

fn transitioned(count: u64) -> Result<bool> {
    match count {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(refused()),
    }
}

async fn publish(db: &mut PgConnection, id: &str, plan: &PgRow) -> Attempt<()> {
    let actor = plan
        .try_get::<Option<&str>, _>("reviewer")?
        .ok_or(Blocked("42501"))?;
    reviewer(db).await?;
    let request: &str = plan.try_get("request")?;
    let version: i32 = plan.try_get("job_version")?;
    let market = plan.try_get::<&str, _>("audience")? == "marketplace";
    if let Some(end) = plan.try_get::<Option<&str>, _>("deadline")?
        && timestamp(end)? <= jiff::Timestamp::now()
    {
        return Err(Blocked("22023"));
    }
    if !market && !matching::recipients(db, id, true).await? {
        return Err(Blocked("22023"));
    }
    // Scheduled publications have only AAL1. Do not invent a session, grant
    // extra roles or bypass a privileged reviewer's current MFA requirement.
    if !dao::permitted(db).await? {
        return Err(Blocked("42501"));
    }
    let prior = dao::prior(db).await?;
    dao::claims(
        db,
        json!({"sub":actor,"role":"authenticated","aal":"aal1"}).to_string(),
        Some((actor, request)),
    )
    .await?;
    one(dao::advance(db, Transition::Open(market)).await?)?;
    let payload =
        json!({"job_id":id,"action":"published","version":version,"values":{}}).to_string();
    let replay = dao::replay(db, &payload).await?;
    match replay {
        Some(false) => return Err(Blocked("22023")),
        Some(true) => {}
        None => {
            let job = dao::offer(db).await?.ok_or(Blocked("22023"))?;
            if job.try_get::<i32, _>("lifecycle_version")? != version {
                return Err(Blocked("40001"));
            }
            let state = validate(db, id, &job).await?;
            let revision = version.checked_add(1).ok_or(Blocked("22003"))?;
            one(dao::publish(db, state, version, revision).await?)?;
            audit(
                db,
                Some(actor),
                "job.lifecycle.published",
                id,
                json!({"source_job_id":id,"reason":"","prior_version":version}),
            )
            .await?;
            one(dao::record(db, actor, request, &payload, id).await?)?;
        }
    }
    dao::claims(db, prior.unwrap_or_default(), None).await?;
    Ok(())
}

/// Use the same evidence rules as the interactive publication preview.
/// The view limits the evidence to this run, audience and clean materials.
/// Neither the digest nor the category is copied to a receipt or audit.
async fn content(db: &mut PgConnection, id: &str, job: &PgRow) -> Attempt<bool> {
    if job.try_get::<Option<&str>, _>("creation_origin")? != Some("company")
        || job.try_get::<bool, _>("has_block")?
        || job.try_get::<bool, _>("has_source")?
    {
        return Ok(true);
    }
    for k in ["description", "template_description", "syllabus"] {
        if job
            .try_get::<Option<&str>, _>(k)?
            .is_some_and(|s| !s.trim().is_empty())
        {
            return Ok(true);
        }
    }
    dao::materials(db, id).await?;
    let found = luminovia_backend::invoice_repository::scheduled::material_evidence(db).await?;
    // A database error aborts the enclosing savepoint, including its scope.
    dao::materials(db, "").await?;
    found.ok_or(Blocked("22023"))
}

async fn validate(db: &mut PgConnection, id: &str, job: &PgRow) -> Attempt<&'static str> {
    if job.try_get::<&str, _>("status")? != "draft" {
        return Err(Blocked("22023"));
    }
    let capacity = usize::try_from(job.try_get::<i32, _>("capacity")?)
        .ok()
        .filter(|n| *n > 0)
        .ok_or(Blocked("22023"))?;
    let claims = matching::claims(db).await?;
    let staffed = claims.confirmed;
    if staffed == 0 && claims.total > 0 {
        return Err(Blocked("22023"));
    }
    if staffed > 0 {
        if !job.try_get::<bool, _>("linked")? {
            return Err(Blocked("22023"));
        }
        if !job.try_get::<bool, _>("course_access")? {
            return Err(Blocked("42501"));
        }
        if !content(db, id, job).await? {
            return Err(Blocked("22023"));
        }
        if job.try_get::<bool, _>("company_internal")?
            && (!dao::company(db).await? || !job.try_get::<bool, _>("roster")?)
        {
            return Err(Blocked("22023"));
        }
    }
    // Refresh after binding the publishing actor and locking the request.
    // The earlier audience check ran under the scheduler's identity.
    let start = timestamp(&dao::first(db).await?.ok_or(Blocked("22023"))?)?;
    let now = jiff::Timestamp::now();
    if start <= now {
        return Err(Blocked("22023"));
    }
    if let Some(s) = job.try_get::<Option<&str>, _>("deadline")? {
        let deadline = timestamp(s).map_err(|_| Blocked("22023"))?;
        if deadline <= now || deadline > start {
            return Err(Blocked("22023"));
        }
    }
    Ok(if staffed >= capacity {
        "filled"
    } else {
        "published"
    })
}

#[test]
fn only_a_single_plan_transition_can_emit_audit_or_notifications() {
    assert!(!transitioned(0).unwrap());
    assert!(transitioned(1).unwrap());
    assert!(transitioned(2).is_err());
}
