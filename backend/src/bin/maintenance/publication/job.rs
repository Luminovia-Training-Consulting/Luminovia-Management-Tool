use super::*;
use Failure::Blocked;
use sqlx::postgres::PgRow;
pub(super) async fn run(db: &mut PgConnection) -> Result<u32> {
    let mut completed = 0;
    let due = sqlx::query_as::<_, (String, Option<String>)>(
        "select j.id::text,p.reviewed_by::text
      from portal_publication.jobs j join portal_publication.due_jobs p on p.job_id=j.id
      where p.state='scheduled' order by p.opens_at,p.job_id limit 20 for update of j skip locked",
    )
    .fetch_all(&mut *db)
    .await?;
    for (id, reviewer) in due {
        target(db, &id, 0, 0, "open").await?;
        let mut save = db.begin().await?;
        match publish(&mut save, &id, reviewer.as_deref()).await {
            Ok(()) => {
                save.commit().await?;
                completed += 1;
            }
            Err(error) => {
                save.rollback().await?;
                let code = error.resolve(true)?;
                sqlx::query(
                    "update portal_publication.plan set state='blocked' where state='scheduled'",
                )
                .execute(&mut *db)
                .await?;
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
    let ending=sqlx::query_as::<_,(String,String,String)>("select j.id::text,p.audience,j.status
      from portal_publication.jobs j join portal_publication.due_jobs p on p.job_id=j.id
      where p.state='active' order by p.selection_ends_at,p.job_id limit 20 for update of j skip locked")
        .fetch_all(&mut *db).await?;
    for (id, audience, status) in ending {
        target(db, &id, 0, 0, "close").await?;
        let priority = audience == "priority";
        let changed=sqlx::query("update portal_publication.plan set state=$1 where state='active' and selection_ends_at<=clock_timestamp()")
            .bind(if priority{"released"}else{"expired"}).execute(&mut *db).await?;
        if changed.rows_affected() == 0 {
            continue;
        }
        if priority && status == "published" {
            matching::recipients(db, &id, false).await?;
        }
        completed += 1;
    }
    Ok(completed)
}

async fn publish(db: &mut PgConnection, id: &str, actor: Option<&str>) -> Attempt<()> {
    let actor = actor.ok_or(Blocked("42501"))?;
    reviewer(db).await?;
    let plan=sqlx::query("select reviewed_by::text,worker_request_id::text,job_version,audience,selection_ends_at::text,clock_timestamp()::text
       from portal_publication.plan where state='scheduled' and opens_at<=clock_timestamp() for update")
        .fetch_optional(&mut *db).await?.ok_or(Blocked("P0002"))?;
    if plan.try_get::<Option<&str>, _>(0)? != Some(actor) {
        return Err(Blocked("42501"));
    }
    let request: &str = plan.try_get(1)?;
    let version: i32 = plan.try_get(2)?;
    let market = plan.try_get::<&str, _>(3)? == "marketplace";
    if let Some(end) = plan.try_get::<Option<&str>, _>(4)?
        && timestamp(end)? <= timestamp(plan.try_get(5)?)?
    {
        return Err(Blocked("22023"));
    }
    if !market && !matching::recipients(db, id, true).await? {
        return Err(Blocked("22023"));
    }
    // Scheduled publications have only AAL1. Do not invent a session, grant
    // extra roles or bypass a privileged reviewer's current MFA requirement.
    lock(db, "select id from portal_publication.permitted").await?;
    let prior: Option<String> =
        sqlx::query_scalar("select current_setting('request.jwt.claims',true)")
            .fetch_one(&mut *db)
            .await?;
    sqlx::query("select set_config('request.jwt.claims',$1,true),pg_advisory_xact_lock(hashtextextended('job-request:'||$2||$3,0))")
        .bind(json!({"sub":actor,"role":"authenticated","aal":"aal1"}).to_string()).bind(actor).bind(request).execute(&mut *db).await?;
    one(
        sqlx::query("update portal_publication.plan set state=$1 where state='scheduled'")
            .bind(if market { "released" } else { "active" })
            .execute(&mut *db)
            .await?,
    )?;
    let payload =
        json!({"job_id":id,"action":"published","version":version,"values":{}}).to_string();
    let replay = sqlx::query_scalar::<_, bool>(
        "select payload=$1::text::jsonb from portal_publication.receipts",
    )
    .bind(&payload)
    .fetch_optional(&mut *db)
    .await?;
    match replay {
        Some(false) => return Err(Blocked("22023")),
        Some(true) => {}
        None => {
            let job = sqlx::query("select * from portal_publication.offer")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(Blocked("22023"))?;
            if job.try_get::<i32, _>("lifecycle_version")? != version {
                return Err(Blocked("40001"));
            }
            let state = validate(db, id, &job).await?;
            let revision = version.checked_add(1).ok_or(Blocked("22003"))?;
            one(
                sqlx::query(luminovia_backend::admin_activity::SCHEDULED_OFFER_UPDATE)
                    .bind(state)
                    .bind(version)
                    .bind(revision)
                    .execute(&mut *db)
                    .await?,
            )?;
            audit(
                db,
                Some(actor),
                "job.lifecycle.published",
                id,
                json!({"source_job_id":id,"reason":"","prior_version":version}),
            )
            .await?;
            one(sqlx::query(
                "insert into portal_publication.receipts(actor_id,request_id,payload,result)
              values($1::text::uuid,$2::text::uuid,$3::text::jsonb,$4::text::uuid)",
            )
            .bind(actor)
            .bind(request)
            .bind(payload)
            .bind(id)
            .execute(&mut *db)
            .await?)?;
        }
    }
    sqlx::query("select set_config('request.jwt.claims',$1,true)")
        .bind(prior.unwrap_or_default())
        .execute(db)
        .await?;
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
    sqlx::query("select set_config('luminovia.publication_materials',$1,true)")
        .bind(id)
        .execute(&mut *db)
        .await?;
    let facts = sqlx::query_as::<_, (String, String)>(
        "select category,sha256 from portal_publication.offer
         where category is not null and sha256 is not null limit 50001",
    )
    .fetch_all(&mut *db)
    .await?;
    // A database error aborts the enclosing savepoint, including its scope.
    sqlx::query("select set_config('luminovia.publication_materials','',true)")
        .execute(db)
        .await?;
    if facts.len() > 50000 {
        return Err(Blocked("22023"));
    }
    Ok(facts.into_iter().any(|(category, digest)| {
        category == "material"
            && digest.len() == 64
            && digest.bytes().all(|c| matches!(c,b'0'..=b'9'|b'a'..=b'f'))
    }))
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
    let staffed = claims.iter().filter(|s| s.as_str() == "confirmed").count();
    if staffed == 0 && !claims.is_empty() {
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
        if job.try_get::<bool, _>("company_internal")? {
            if sqlx::query("select id from portal_publication.company for share")
                .fetch_optional(&mut *db)
                .await?
                .is_none()
                || !job.try_get::<bool, _>("roster")?
            {
                return Err(Blocked("22023"));
            }
        }
    }
    let first=sqlx::query_as::<_,(String,String)>("select starts_at::text,clock_timestamp()::text from portal_publication.slots s order by s.starts_at limit 1")
      .fetch_optional(db).await?.ok_or(Blocked("22023"))?;
    let now = timestamp(&first.1)?;
    let start = timestamp(&first.0)?;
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
