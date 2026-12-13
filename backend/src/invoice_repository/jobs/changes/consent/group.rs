use super::*;
pub(super) async fn submit(
    db: &mut PgConnection,
    root: &Case,
    course: &schedule::Course,
) -> Result<()> {
    let run = root.original["course_run_id"].as_str().ok_or(STALE)?;
    let existing=bounded(sqlx::query("select group_id::text,run_id from private.change_details where run_id=$1 and group_id=id limit 50001").bind(run).fetch_all(&mut *db).await?)?;
    if !existing.is_empty()
        && Context::load(db, &existing)
            .await?
            .groups
            .values()
            .any(|g| matches!(g.status(), "ready" | "awaiting_consent"))
    {
        return Err(STALE);
    }
    sqlx::query("select id from private.replan_jobs order by id for update")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select id from private.replan_runs for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(STALE)?;
    let hash = course.token().ok_or(STALE)?;
    if sqlx::query("update private.consent_requests set shared_schedule_group_id=id,shared_schedule_offer_hash=$2 where id=$1::text::uuid and shared_schedule_group_id is null")
 .bind(&root.key).bind(hash).execute(&mut *db).await?.rows_affected()!=1{return Err(STALE)}
    sqlx::query("select set_config('luminovia.amend_group',$1,true)")
        .bind(&root.key)
        .execute(&mut *db)
        .await?;
    let keys = sqlx::query_scalar::<_, String>(
        "select id::text from private.replan_claims where id<>$1::text::uuid order by id limit 21",
    )
    .bind(&root.claim)
    .fetch_all(&mut *db)
    .await?;
    if keys.len() >= 20 {
        return Err(STALE);
    }
    let claims = source::load(db, &keys).await?;
    for key in keys {
        let s = claims.get(&key).ok_or(STALE)?;
        target(db, &key).await?;
        let proposed =
            validation::normalize(&s.snapshot, &json!({"sessions":root.proposed["sessions"]}))?;
        validation::validate(db, s, &proposed, Some(course), false).await?;
        let encoded = s.encoded()?;
        let teacher = text(&s.row, "lecturer_id")?;
        let id=sqlx::query_scalar::<_,String>("insert into private.replan_siblings(claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,shared_schedule_group_id)
 values($1::text::uuid,auth.uid(),$2::text::uuid,$3,'submitted',$4::text::jsonb,$5::text::jsonb,$6,$7::text::uuid) returning id::text")
 .bind(&key).bind(teacher).bind(&root.reason).bind(&encoded).bind(proposed.to_string()).bind(fingerprint(&encoded)).bind(&root.key).fetch_one(&mut *db).await?;
        sqlx::query("insert into private.consent_events(change_id,actor_id,action,previous_version,snapshot) values($1::text::uuid,auth.uid(),'submit',0,$2::text::jsonb)")
 .bind(&id).bind(json!({"reason":root.reason,"proposed":proposed}).to_string()).execute(&mut *db).await?;
        notify(db, &id, BTreeSet::from([teacher.to_owned()]), false).await?;
    }
    target(db, &root.claim).await
}
pub(super) async fn validate(
    db: &mut PgConnection,
    cases: &[Case],
    course: &schedule::Course,
) -> Result<()> {
    let first = cases.first().ok_or(STALE)?;
    let group = first.group.as_deref().ok_or(STALE)?;
    let root = cases.iter().find(|r| r.key == group).ok_or(STALE)?;
    if !course.shared()
        || cases.iter().any(|r| {
            r.group.as_deref() != Some(group)
                || !r.consented()
                || r.proposed["sessions"] != root.proposed["sessions"]
        })
    {
        return Err(STALE);
    }
    if let Some(hash) = root.offer_hash.as_ref() {
        if course.token().as_ref() != Some(hash) {
            return Err(STALE);
        }
    } else if sqlx::query("select id from private.replan_jobs where status<>'filled' limit 1")
        .fetch_optional(&mut *db)
        .await?
        .is_some()
    {
        return Err(STALE);
    }
    let ids = sqlx::query_scalar::<_, String>(
        "select id::text from private.replan_claims order by id limit 21",
    )
    .fetch_all(&mut *db)
    .await?;
    let mut claims = cases.iter().map(|r| r.claim.as_str()).collect::<Vec<_>>();
    claims.sort_unstable();
    if claims != ids {
        return Err(STALE);
    }
    if sqlx::query_scalar::<_, bool>(
        "select active from private.change_courses where id=$1::text::uuid",
    )
    .bind(root.original["course_run_id"].as_str().ok_or(STALE)?)
    .fetch_one(&mut *db)
    .await?
    {
        for sql in [
            "select enabled from private.catalogue_lms_platform for share",
            "select id from private.replan_company for share",
            "select organisation_id from private.replan_premium for share",
        ] {
            sqlx::query(sql)
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        }
    }
    Ok(())
}
pub(super) async fn announce(db: &mut PgConnection, run: &str) -> Result<()> {
    let recipients = bounded(
        sqlx::query_scalar::<_, String>(
            "select user_id::text from private.replan_students limit 50001",
        )
        .fetch_all(&mut *db)
        .await?,
    )?;
    notify(db, run, recipients.into_iter().collect(), true).await
}
