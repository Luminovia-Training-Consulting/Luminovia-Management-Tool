use super::{
    BAD, DENIED, Deserialize, EditError, PgConnection, Result, Row, STALE, Timestamp, Value, audit,
    id, json, manager, optional, snapshot, stamp, utc,
};
use crate::invoice_repository::course_edit_dao::{CourseWrite, EditFields};
use crate::invoice_repository::schedule_webhooks as webhooks;
use std::collections::BTreeMap;

mod wire_read_dao;
pub use wire_read_dao::exam_activity_hooks;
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
    #[serde(default)]
    pub(super) p_admin_override: bool,
}
fn iso(us: i64) -> Result<String> {
    Ok(utc(Timestamp::from_microsecond(us).map_err(|_| BAD)?))
}
async fn update_slots(db: &mut PgConnection, run: &str, slots: &[(i64, i64)]) -> Result<()> {
    let rows = crate::invoice_repository::projection_dao::edit_slot_for_course_run_id(run)
        .record_all::<(String, String, String)>(&mut *db)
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
    let mut additions = Vec::new();
    for &(a, b) in slots {
        if existing.remove(&(a, b)).is_none() {
            additions.push((iso(a)?, iso(b)?));
        }
    }
    // Preserve row identities, attendance links and per-session overrides
    // for every retained interval, even if the form reordered its rows.
    crate::invoice_repository::course_series::edit_slots(
        db,
        run,
        existing.into_values().collect(),
        additions,
    )
    .await?;
    Ok(())
}
pub(super) async fn save(db: &mut PgConnection, key: Option<String>, raw: Value) -> Result<Value> {
    let set_language = raw.get("teaching_language").is_some();
    let input: Run = serde_json::from_value(raw).map_err(|_| BAD)?;
    let template = id(&input.template_id)?;
    let org = optional(&input.organisation_id)?;
    let staff = manager(db, org.as_deref()).await?;
    let admin_override = if input.p_admin_override {
        if staff && super::template::is_admin_or_owner(db).await? {
            true
        } else {
            return Err(DENIED);
        }
    } else {
        false
    };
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
    let t = wire_read_dao::template(db, &template)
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
        if super::linked::save_if_linked(db, current, &input, &slots, set_language, admin_override)
            .await?
        {
            return Ok(json!(current));
        }
    } else if input.job_request_id.is_some() || input.expected_job_version.is_some() {
        return Err(BAD);
    }
    let mut language = input.teaching_language.filter(|s| !s.is_empty());
    let archived = input.archived.then(|| utc(Timestamp::now()));
    let creating = key.is_none();
    let run: String = if let Some(current) = key {
        let previous = crate::invoice_repository::projection_dao::edit_run_for_id(&current)
            .row_optional(&mut *db)
            .await?
            .ok_or(EditError::Locked)?;
        if previous.try_get::<Option<&str>, _>("organisation_id")? != org.as_deref()
            || (!admin_override && input.exam_required.is_some())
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
        let saved = CourseWrite::Edit
            .update(
                db,
                EditFields {
                    id: &current,
                    template: &template,
                    zone: &input.time_zone,
                    delivery: &input.delivery_type,
                    venue: &input.venue,
                    language: language.as_deref(),
                    archived: archived.as_deref(),
                    ..Default::default()
                },
            )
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
        let inserted = CourseWrite::Create
            .save(
                db,
                EditFields {
                    organisation: org.as_deref(),
                    origin,
                    template: &template,
                    zone: &input.time_zone,
                    delivery: &input.delivery_type,
                    venue: &input.venue,
                    language: language.as_deref(),
                    archived: archived.as_deref(),
                    ..Default::default()
                },
            )
            .await?;
        crate::invoice_repository::taxonomy::owners(db, &[&inserted]).await?;
        crate::invoice_repository::authoring::clear(db).await?;
        crate::invoice_repository::job_effects::inserted(db).await?;
        inserted
    };
    update_slots(db, &run, &slots).await?;
    if creating && input.exam_required.unwrap_or(t.try_get("exam_required")?) {
        wire_read_dao::create_exam(db, &run).await?;
    } else if !creating
        && admin_override
        && let Some(required) = input.exam_required
    {
        super::super::catalogue::courses::set_exam(db, &run, required).await?;
    }
    if input.published {
        crate::invoice_repository::authoring::publish_run(db, &run).await?;
        webhooks::arm(db, webhooks::Write::Run).await?;
        let saved = CourseWrite::Publish
            .update(
                db,
                EditFields {
                    id: &run,
                    ..Default::default()
                },
            )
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
    let details = if admin_override {
        json!({"created":creating,"session_count":slots.len(),"admin_override":true})
    } else {
        json!({"created":creating,"session_count":slots.len()})
    };
    audit(db, "course.run.saved", &run, details).await?;
    Ok(json!(run))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_admin_override_defaults_false_and_accepts_true() {
        let base = json!({
            "template_id": "00000000-0000-0000-0000-000000000001",
            "organisation_id": null,
            "time_zone": "Europe/Berlin",
            "delivery_type": "online",
            "sessions": []
        });
        let default_input: Run = serde_json::from_value(base.clone()).unwrap();
        assert!(!default_input.p_admin_override);
        let mut with_override = base;
        with_override["p_admin_override"] = json!(true);
        let override_input: Run = serde_json::from_value(with_override).unwrap();
        assert!(override_input.p_admin_override);
    }
}
