use super::*;
use crate::invoice_repository::schedule_webhooks as webhooks;
async fn topics(db: &mut PgConnection, key: &str, raw: &Value) -> Result<()> {
    let topics = raw.as_array().filter(|v| v.len() <= 500).ok_or(BAD)?;
    let mut desired = BTreeSet::new();
    for value in topics {
        desired.insert(id(value.as_str().ok_or(BAD)?)?);
    }
    let existing:BTreeSet<_>=bounded(sqlx::query_scalar::<_,String>("select topic_id::text from private.lifecycle_subjects where job_id=$1::text::uuid limit 50001").bind(key).fetch_all(&mut *db).await?)?.into_iter().collect();
    let additions: Vec<_> = desired.difference(&existing).collect();
    let removals: Vec<_> = existing.difference(&desired).collect();
    if !removals.is_empty() {
        sqlx::query("delete from private.lifecycle_subjects where job_id=$1::text::uuid and topic_id=any($2::text[]::uuid[])").bind(key).bind(removals).execute(&mut *db).await?;
    }
    if !additions.is_empty() {
        let n = sqlx::query(
            crate::invoice_repository::taxonomy::topics(
                db,
                &additions,
                crate::invoice_repository::taxonomy::sql::EDIT_JOB,
            )
            .await?,
        )
        .bind(key)
        .bind(&additions)
        .execute(db)
        .await?;
        if n.rows_affected() != additions.len() as u64 {
            return Err(BAD);
        }
    }
    Ok(())
}

async fn slots(db: &mut PgConnection, key: &str, run: Option<&str>, times: &Value) -> Result<()> {
    let mut desired: BTreeSet<_> = schedule(times, false)?.into_iter().collect();
    if desired
        .first()
        .is_none_or(|t| t.0 <= Timestamp::now().as_microsecond())
    {
        return Err(BAD);
    }
    let mut removed = vec![];
    let mut unlinked = vec![];
    for row in bounded(sqlx::query("select id::text,course_session_id::text,starts_at::text,ends_at::text from private.lifecycle_slots where job_id=$1::text::uuid limit 50001").bind(key).fetch_all(&mut *db).await?)?{
 let a=stamp(row.try_get(2)?)?.as_microsecond();
 let b=stamp(row.try_get(3)?)?.as_microsecond();
 if !desired.remove(&(a,b)){
 removed.push(row.try_get::<String,_>(0)?);
 if let Some(slot)=row.try_get::<Option<String>,_>(1)?{unlinked.push(slot)}
 }
 }
    if !removed.is_empty() {
        sqlx::query(crate::invoice_repository::business_activity::DELETED_LIFECYCLE_SLOTS_2)
            .bind(key)
            .bind(removed)
            .execute(&mut *db)
            .await?;
    }
    let mut schedule_changed = false;
    let mut marked = false;
    if let Some(course) = run
        && !unlinked.is_empty()
    {
        webhooks::arm(db, webhooks::Write::Sessions).await?;
        marked = true;
        schedule_changed = sqlx::query(
            crate::invoice_repository::business_activity::DELETED_LIFECYCLE_COURSE_SLOTS,
        )
        .bind(course)
        .bind(unlinked)
        .execute(&mut *db)
        .await?
        .rows_affected()
            > 0;
    }
    if desired.is_empty() {
        if let Some(course) = run.filter(|_| marked) {
            webhooks::finish_one(
                db,
                course,
                schedule_changed.then_some(webhooks::Notice::Schedule),
            )
            .await?;
        }
        return Ok(());
    }
    let iso = |n| Timestamp::from_microsecond(n).map(utc).map_err(|_| BAD);
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    for (a, b) in desired {
        starts.push(iso(a)?);
        ends.push(iso(b)?)
    }
    if run.is_some() && !marked {
        webhooks::arm(db, webhooks::Write::Sessions).await?;
    }
    let statement = if run.is_some() {
        crate::invoice_repository::business_activity::REVIEWED_LINKED_SESSIONS
    } else {
        crate::invoice_repository::business_activity::CREATED_LIFECYCLE_SLOTS_3
    };
    let mut q = sqlx::query(statement).bind(key).bind(&starts).bind(ends);
    if let Some(course) = run {
        q = q.bind(course)
    }
    if q.execute(&mut *db).await?.rows_affected() != starts.len() as u64 {
        return Err(STALE);
    }
    if let Some(course) = run {
        webhooks::finish_one(db, course, Some(webhooks::Notice::Schedule)).await?;
    }
    Ok(())
}
pub(super) async fn apply(
    db: &mut PgConnection,
    key: &str,
    row: &PgRow,
    patch: &Value,
    deadline: Option<Timestamp>,
) -> Result<()> {
    let run: Option<&str> = row.try_get("course_run_id")?;
    let has = |k: &str| patch.get(k).is_some();
    let plan = has("course_template_id") || has("time_zone") || has("delivery_type");
    let linked = plan || has("sessions") || has("organisation_id");
    if let Some(course) = run
        && linked
    {
        sqlx::query("select id from private.lifecycle_runs where id=$1::text::uuid for update")
            .bind(course)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if has("sessions") || plan {
            sqlx::query("select id from private.lifecycle_course_slots where course_run_id=$1::text::uuid order by id for update").bind(course).fetch_all(&mut *db).await?;
        }
    }
    let s = dispatch::scope(db, key).await?;
    let rights = dispatch::rights::load(db, key, &s).await?;
    if !rights.edit
        || plan && !rights.details
        || has("sessions") && !rights.schedule
        || has("organisation_id") && !rights.company
    {
        return Err(BAD);
    }
    let mut customer = row.try_get::<String, _>("customer_name")?;
    let value = |k: &str| -> Result<&str> { Ok(patch[k].as_str().unwrap_or(row.try_get(k)?)) };
    let zone = value("time_zone")?;
    if has("time_zone") {
        crate::invoice_repository::period::arm_zone(db, zone).await?;
    } else {
        crate::invoice_repository::period::arm_stored_zone(db, zone).await?;
    }
    let delivery = value("delivery_type")?;
    if plan {
        let course = run.ok_or(BAD)?;
        let template = patch["course_template_id"].as_str();
        if let Some(t) = template {
            let r=sqlx::query("select owner_organisation_id::text from private.lifecycle_templates where id=$1::text::uuid for share").bind(t).fetch_optional(&mut *db).await?.ok_or(BAD)?;
            let owner: Option<&str> = r.try_get(0)?;
            let org = patch["organisation_id"]
                .as_str()
                .or(s.try_get("organisation_id")?);
            if owner.is_some() && owner != org {
                return Err(DENIED);
            }
        }
        let previous = sqlx::query(
            "select published,archived_at is not null archived,template_id::text,time_zone
          from private.lifecycle_runs where id=$1::text::uuid",
        )
        .bind(course)
        .fetch_one(&mut *db)
        .await?;
        let previous_template: &str = previous.try_get("template_id")?;
        let previous_zone: &str = previous.try_get("time_zone")?;
        let notice = if !previous.try_get::<bool, _>("published")?
            || previous.try_get::<bool, _>("archived")?
        {
            Some(webhooks::Notice::Cancel)
        } else if template.is_some_and(|id| id != previous_template) || zone != previous_zone {
            Some(webhooks::Notice::Update)
        } else {
            None
        };
        webhooks::arm(db, webhooks::Write::Run).await?;
        let saved = sqlx::query(
            crate::invoice_repository::taxonomy::arm(
                db,
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_LIFECYCLE_RUNS,
            )
            .await?,
        )
        .bind(course)
        .bind(template)
        .bind(zone)
        .bind(delivery)
        .execute(&mut *db)
        .await?;
        crate::invoice_repository::taxonomy::owners(db, &[course]).await?;
        webhooks::finish_one(db, course, notice.filter(|_| saved.rows_affected() == 1)).await?;
    }
    if let Some(times) = patch.get("sessions") {
        slots(db, key, run, times).await?
    }
    if let Some(top) = patch.get("topic_ids") {
        topics(db, key, top).await?
    }
    if let Some(company) = patch["organisation_id"].as_str() {
        customer = sqlx::query_scalar(
            "select name from private.lifecycle_company where id=$1::text::uuid for share",
        )
        .bind(company)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
        if s.try_get::<Option<&str>, _>("organisation_id")? != Some(company) {
            sqlx::query(
                crate::invoice_repository::taxonomy::arm(
                    db,
                    crate::invoice_repository::business_activity::REVIEWED_UPDATED_LIFECYCLE_RUNS_2,
                )
                .await?,
            )
            .bind(run.ok_or(BAD)?)
            .bind(company)
            .execute(&mut *db)
            .await?;
            crate::invoice_repository::taxonomy::owners(db, &[run.ok_or(BAD)?]).await?;
            audit(
                db,
                "job.company_assigned",
                key,
                json!({"organisation_id":company}),
            )
            .await?;
        }
    }
    let explicit = has("organisation_id") || has("class_id");
    if explicit||sqlx::query_scalar::<_,bool>("select exists(select from private.dispatch_scope a join private.lifecycle_defaults d using(organisation_id) where a.id=$1::text::uuid and a.active and not exists(select from private.dispatch_write_details where job_id=a.id))")
 .bind(key).fetch_one(&mut *db).await?{
 dispatch::attach(db,key,patch["class_id"].as_str()).await?;
 }
    let revision =
        linked || has("topic_ids") || value("terms")? != row.try_get::<&str, _>("terms")?;
    let terms = row
        .try_get::<i32, _>("terms_version")?
        .checked_add(i32::from(revision))
        .ok_or(STALE)?;
    let version = row
        .try_get::<i32, _>("lifecycle_version")?
        .checked_add(1)
        .ok_or(STALE)?;
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_LIFECYCLE_OFFER)
        .bind(key)
        .bind(value("title")?.trim())
        .bind(value("description")?)
        .bind(customer)
        .bind(delivery)
        .bind(value("location")?)
        .bind(zone)
        .bind(value("terms")?)
        .bind(deadline.map(utc))
        .bind(terms)
        .bind(version)
        .bind(
            crate::invoice_repository::single_capacity::Source::Edit
                .capacity(db, key)
                .await?,
        )
        .execute(db)
        .await?;
    Ok(())
}
