use super::*;
use crate::invoice_repository::jobs::activity_dao as writes;
#[path = "edit_dao.rs"]
mod edit_dao;
mod wire_read_dao;
use crate::invoice_repository::schedule_webhooks as webhooks;
async fn topics(db: &mut PgConnection, key: &str, raw: &Value) -> Result<()> {
    let topics = raw.as_array().filter(|v| v.len() <= 500).ok_or(BAD)?;
    let mut desired = BTreeSet::new();
    for value in topics {
        desired.insert(id(value.as_str().ok_or(BAD)?)?);
    }
    let existing: BTreeSet<_> = bounded(
        wire_read_dao::topics(key)
            .all(db)
            .await?
            .into_iter()
            .map(|r| r.try_get::<String, _>(0))
            .collect::<std::result::Result<Vec<_>, _>>()?,
    )?
    .into_iter()
    .collect();
    let additions: Vec<_> = desired.difference(&existing).collect();
    let removals: Vec<_> = existing.difference(&desired).collect();
    if !removals.is_empty() {
        edit_dao::remove_subjects(db, key, &removals).await?;
    }
    if !additions.is_empty() {
        let n = crate::invoice_repository::jobs::author_dao::Topic::Edit
            .save(db, key, &additions)
            .await?;
        if n != additions.len() as u64 {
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
    for row in bounded(wire_read_dao::slots(key).all(db).await?)? {
        let a = stamp(row.try_get(2)?)?.as_microsecond();
        let b = stamp(row.try_get(3)?)?.as_microsecond();
        if !desired.remove(&(a, b)) {
            removed.push(row.try_get::<String, _>(0)?);
            if let Some(slot) = row.try_get::<Option<String>, _>(1)? {
                unlinked.push(slot)
            }
        }
    }
    if !removed.is_empty() {
        writes::unlink(key, &removed).apply(db).await?;
    }
    let mut schedule_changed = false;
    let mut marked = false;
    if let Some(course) = run
        && !unlinked.is_empty()
    {
        webhooks::arm(db, webhooks::Write::Sessions).await?;
        marked = true;
        schedule_changed = writes::unplan(course, &unlinked).apply(db).await? > 0;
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
    let count = starts.len() as u64;
    if crate::invoice_repository::jobs::author_dao::slots(key, run, starts, ends)
        .apply(db)
        .await?
        != count
    {
        return Err(STALE);
    }
    if let Some(course) = run {
        webhooks::finish_one(db, course, Some(webhooks::Notice::Schedule)).await?;
    }
    Ok(())
}
async fn is_admin_or_owner(db: &mut PgConnection) -> Result<bool> {
    let roles: Vec<String> = crate::invoice_repository::projection_dao::reader_roles()
        .scalar_all(&mut *db)
        .await?;
    Ok(roles
        .iter()
        .any(|r| matches!(r.as_str(), "admin" | "owner")))
}
pub(super) async fn apply(
    db: &mut PgConnection,
    key: &str,
    row: &PgRow,
    patch: &Value,
    deadline: Option<Timestamp>,
    admin_override: bool,
) -> Result<()> {
    if admin_override && !is_admin_or_owner(db).await? {
        return Err(DENIED);
    }
    let run: Option<&str> = row.try_get("course_run_id")?;
    let has = |k: &str| patch.get(k).is_some();
    let plan = has("course_template_id") || has("time_zone") || has("delivery_type");
    let linked = plan
        || has("sessions")
        || has("organisation_id")
        || (admin_override && has("teaching_language"));
    if let Some(course) = run
        && linked
    {
        crate::invoice_repository::row_dao::lifecycle_runs(course)
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if has("sessions") || plan {
            crate::invoice_repository::row_dao::lifecycle_course_slots(course)
                .drain(&mut *db)
                .await?;
        }
    }
    let s = dispatch::scope(db, key).await?;
    let rights = dispatch::rights::load(db, key, &s).await?;
    if !admin_override
        && (!rights.edit
            || plan && !rights.details
            || has("sessions") && !rights.schedule
            || has("organisation_id") && !rights.company)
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
            let r = crate::invoice_repository::projection_dao::lifecycle_templates_for_id(t)
                .row_optional(&mut *db)
                .await?
                .ok_or(BAD)?;
            let owner: Option<&str> = r.try_get(0)?;
            let org = match patch.get("organisation_id") {
                Some(Value::Null) => None,
                Some(v) => v.as_str(),
                None => s.try_get("organisation_id")?,
            };
            if owner.is_some() && owner != org {
                return Err(DENIED);
            }
        }
        let previous = wire_read_dao::previous(course).required(db).await?;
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
        crate::invoice_repository::taxonomy::arm(
            db,
            crate::invoice_repository::JobCommand::EditRun.signature(),
        )
        .await?;
        let saved =
            crate::invoice_repository::jobs::author_dao::edit(course, template, zone, delivery)
                .apply(db)
                .await?;
        crate::invoice_repository::taxonomy::owners(db, &[course]).await?;
        webhooks::finish_one(db, course, notice.filter(|_| saved == 1)).await?;
    }
    if admin_override && let Some(raw_lang) = patch.get("teaching_language") {
        let lang = raw_lang.as_str().filter(|s| !s.is_empty());
        crate::invoice_repository::jobs::author_dao::language(run.ok_or(BAD)?, lang)
            .apply(db)
            .await?;
    }
    if let Some(times) = patch.get("sessions") {
        slots(db, key, run, times).await?
    }
    if let Some(top) = patch.get("topic_ids") {
        topics(db, key, top).await?
    }
    let cleared_org = admin_override && patch.get("organisation_id") == Some(&Value::Null);
    if cleared_org {
        if s.try_get::<Option<&str>, _>("organisation_id")?.is_some() {
            crate::invoice_repository::taxonomy::arm(
                db,
                crate::invoice_repository::JobCommand::Owner.signature(),
            )
            .await?;
            crate::invoice_repository::jobs::author_dao::owner_opt(run.ok_or(BAD)?, None)
                .apply(db)
                .await?;
            crate::invoice_repository::taxonomy::owners(db, &[run.ok_or(BAD)?]).await?;
            audit(
                db,
                "job.company_assigned",
                key,
                json!({"organisation_id": null, "admin_override": true}),
            )
            .await?;
        }
    } else if let Some(company) = patch["organisation_id"].as_str() {
        customer = crate::invoice_repository::projection_dao::lifecycle_company_for_id(company)
            .scalar_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
        if s.try_get::<Option<&str>, _>("organisation_id")? != Some(company) {
            crate::invoice_repository::taxonomy::arm(
                db,
                crate::invoice_repository::JobCommand::Owner.signature(),
            )
            .await?;
            crate::invoice_repository::jobs::author_dao::owner(run.ok_or(BAD)?, company)
                .apply(db)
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
    let explicit = (!cleared_org && has("organisation_id")) || has("class_id");
    if !cleared_org && (explicit || wire_read_dao::needs_defaults(db, key).await?) {
        dispatch::attach(db, key, patch["class_id"].as_str()).await?;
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
    crate::invoice_repository::jobs::job_revision_dao::Edit {
        title: value("title")?.trim(),
        description: value("description")?,
        customer,
        delivery,
        location: value("location")?,
        zone,
        terms: value("terms")?,
        deadline: deadline.map(utc),
        terms_version: terms,
        version,
        capacity: crate::invoice_repository::single_capacity::Source::Edit
            .capacity(db, key)
            .await?,
    }
    .save(key)
    .apply(db)
    .await?;
    Ok(())
}
