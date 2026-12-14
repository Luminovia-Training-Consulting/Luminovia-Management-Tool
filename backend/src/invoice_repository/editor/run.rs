use super::{
    BAD, DENIED, Deserialize, EditError, PgConnection, Result, Row, STALE, Timestamp, Value, audit,
    id, json, manager, optional, snapshot, stamp, utc,
};
use crate::invoice_repository::schedule_webhooks as webhooks;
use std::collections::BTreeMap;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Run {
    pub(super) job_request_id: Option<String>,
    pub(super) expected_job_version: Option<i32>,
    pub(super) template_id: String,
    pub(super) organisation_id: Value,
    pub(super) time_zone: String,
    pub(super) delivery_type: String,
    #[serde(default)]
    pub(super) venue: String,
    pub(super) teaching_language: Option<String>,
    pub(super) exam_required: Option<bool>,
    #[serde(default)]
    pub(super) published: bool,
    #[serde(default)]
    pub(super) archived: bool,
    pub(super) sessions: Value,
    pub(super) expected_revision: Option<String>,
}
fn iso(us: i64) -> Result<String> {
    Ok(utc(Timestamp::from_microsecond(us).map_err(|_| BAD)?))
}
async fn update_slots(db: &mut PgConnection, run: &str, slots: &[(i64, i64)]) -> Result<()> {
    let rows = sqlx::query_as::<_, (String, String, String)>(
        "select id::text,starts_at::text,ends_at::text
        from private.edit_slot where course_run_id=$1::text::uuid limit 61",
    )
    .bind(run)
    .fetch_all(&mut *db)
    .await?;
    if rows.len() > 60 {
        return Err(EditError::Locked);
    }
    let mut existing = BTreeMap::new();
    for (key, a, b) in rows {
        if existing
            .insert(
                (stamp(&a)?.as_microsecond(), stamp(&b)?.as_microsecond()),
                key,
            )
            .is_some()
        {
            return Err(EditError::Locked);
        }
    }
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    for &(a, b) in slots {
        if existing.remove(&(a, b)).is_none() {
            starts.push(iso(a)?);
            ends.push(iso(b)?);
        }
    }
    // Preserve row identities, attendance links and per-session overrides
    // for every retained interval, even if the form reordered its rows.
    if !existing.is_empty() {
        sqlx::query(crate::invoice_repository::business_activity::DELETED_EDIT_SLOT)
            .bind(run)
            .bind(existing.into_values().collect::<Vec<_>>())
            .execute(&mut *db)
            .await?;
    }
    if !starts.is_empty() {
        sqlx::query(crate::invoice_repository::business_activity::CREATED_EDIT_SLOT)
            .bind(run)
            .bind(starts)
            .bind(ends)
            .execute(&mut *db)
            .await?;
    }
    Ok(())
}
pub(super) async fn save(db: &mut PgConnection, key: Option<String>, raw: Value) -> Result<Value> {
    let set_language = raw.get("teaching_language").is_some();
    let input: Run = serde_json::from_value(raw).map_err(|_| BAD)?;
    let template = id(&input.template_id)?;
    let org = optional(&input.organisation_id)?;
    let staff = manager(db, org.as_deref()).await?;
    if !staff && (input.published || (key.is_none() && input.archived)) {
        return Err(DENIED);
    }
    if !matches!(input.delivery_type.as_str(), "online" | "onsite")
        || !matches!(
            input.teaching_language.as_deref(),
            None | Some("" | "de" | "en")
        )
        || input.venue.chars().count() > 500
    {
        return Err(BAD);
    }
    crate::invoice_repository::period::arm_zone(db, &input.time_zone).await?;
    let slots = crate::invoice_repository::exchange::schedule(&input.sessions, true)?;
    if slots.is_empty() || slots.windows(2).any(|s| s[1].0 < s[0].1) {
        return Err(BAD);
    }
    let t = sqlx::query(
        "select owner_organisation_id::text,exam_required,archived_at is not null as archived,
        building_block_id is not null or building_block_source_id is not null as from_catalogue
        from private.editor_templates where id=$1::text::uuid",
    )
    .bind(&template)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let owner = t.try_get::<Option<&str>, _>("owner_organisation_id")?;
    if owner.is_some() && owner != org.as_deref()
        || !staff
            && (owner.is_none()
                || t.try_get::<bool, _>("archived")?
                || t.try_get::<bool, _>("from_catalogue")?)
    {
        return Err(DENIED);
    }
    if staff && let Some(current) = key.as_deref() {
        if super::linked::save_if_linked(db, current, &input, &slots, set_language).await? {
            return Ok(json!(current));
        }
    } else if input.job_request_id.is_some() || input.expected_job_version.is_some() {
        return Err(BAD);
    }
    let mut language = input.teaching_language.filter(|s| !s.is_empty());
    let archived = input.archived.then(|| utc(Timestamp::now()));
    let creating = key.is_none();
    let run: String = if let Some(current) = key {
        let previous=sqlx::query("select template_id::text,organisation_id::text,teaching_language,archived_at::text from private.edit_run where id=$1::text::uuid for update")
            .bind(&current).fetch_optional(&mut *db).await?.ok_or(EditError::Locked)?;
        if previous.try_get::<Option<&str>, _>("organisation_id")? != org.as_deref()
            || input.exam_required.is_some()
        {
            return Err(EditError::Locked);
        }
        if !staff {
            if previous.try_get::<&str, _>("template_id")? != template {
                return Err(DENIED);
            }
            let revision = input.expected_revision.as_deref().ok_or(BAD)?;
            let state = snapshot(db, org.as_deref().ok_or(DENIED)?, &current, false).await?;
            if state["revision"] != revision {
                return Err(STALE);
            }
        }
        if !set_language {
            language = previous.try_get("teaching_language")?;
        }
        let archived = if input.archived {
            previous
                .try_get::<Option<String>, _>("archived_at")?
                .or(archived)
        } else {
            None
        };
        crate::invoice_repository::authoring::template(db, &template, Some(&current)).await?;
        webhooks::arm(db, webhooks::Write::Run).await?;
        let saved = sqlx::query(
            crate::invoice_repository::taxonomy::arm(
                db,
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_EDIT_RUN,
            )
            .await?,
        )
        .bind(template)
        .bind(&input.time_zone)
        .bind(&input.delivery_type)
        .bind(&input.venue)
        .bind(language)
        .bind(archived)
        .bind(&current)
        .execute(&mut *db)
        .await?;
        crate::invoice_repository::taxonomy::owners(db, &[&current]).await?;
        crate::invoice_repository::authoring::clear(db).await?;
        webhooks::finish_one(
            db,
            &current,
            (saved.rows_affected() == 1).then_some(webhooks::Notice::Cancel),
        )
        .await?;
        current
    } else {
        if input.expected_revision.is_some() {
            return Err(BAD);
        }
        let origin = crate::invoice_repository::job_effects::origin(db, org.as_deref()).await?;
        crate::invoice_repository::authoring::template(db, &template, None).await?;
        let inserted: String = sqlx::query_scalar(
            crate::invoice_repository::taxonomy::arm(
                db,
                crate::invoice_repository::business_activity::REVIEWED_CREATED_EDIT_RUN,
            )
            .await?,
        )
        .bind(template)
        .bind(org)
        .bind(input.time_zone)
        .bind(input.delivery_type)
        .bind(input.venue)
        .bind(language)
        .bind(archived)
        .bind(origin)
        .fetch_one(&mut *db)
        .await?;
        crate::invoice_repository::taxonomy::owners(db, &[&inserted]).await?;
        crate::invoice_repository::authoring::clear(db).await?;
        crate::invoice_repository::job_effects::inserted(db).await?;
        inserted
    };
    update_slots(db, &run, &slots).await?;
    if creating && input.exam_required.unwrap_or(t.try_get("exam_required")?) {
        sqlx::query(crate::invoice_repository::business_activity::CREATED_EDIT_EXAM)
            .bind(&run)
            .execute(&mut *db)
            .await?;
    }
    if input.published {
        crate::invoice_repository::authoring::publish_run(db, &run).await?;
        webhooks::arm(db, webhooks::Write::Run).await?;
        let saved = sqlx::query(
            crate::invoice_repository::taxonomy::arm(
                db,
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_EDIT_RUN_2,
            )
            .await?,
        )
        .bind(&run)
        .execute(&mut *db)
        .await?;
        crate::invoice_repository::taxonomy::publication(
            db,
            &run,
            !input.archived && saved.rows_affected() == 1,
        )
        .await?;
        crate::invoice_repository::authoring::clear(db).await?;
        if saved.rows_affected() != 1 {
            return Err(STALE);
        }
        let notice = webhooks::visibility(false, input.archived, true, input.archived);
        webhooks::finish_one(db, &run, notice).await?;
    }
    audit(
        db,
        "course.run.saved",
        &run,
        json!({"created":creating,"session_count":slots.len()}),
    )
    .await?;
    Ok(json!(run))
}
