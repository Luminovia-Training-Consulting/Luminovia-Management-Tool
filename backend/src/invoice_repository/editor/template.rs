use super::{
    BAD, DENIED, Deserialize, EditError, PgConnection, Result, Row, Timestamp, Value, audit,
    bounded, id, json, manager, optional, utc,
};
use crate::invoice_repository::course_edit_dao::{CourseWrite, EditFields};
use crate::invoice_repository::schedule_webhooks as webhooks;
use std::collections::BTreeSet;
#[path = "template/wire_read_dao.rs"]
mod wire_read_dao;
pub use wire_read_dao::edit_template_activity_hooks;
#[path = "template/budget_dao.rs"]
mod budget_dao;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Template {
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    syllabus: String,
    #[serde(default)]
    prerequisites: String,
    #[serde(default)]
    archived: bool,
    exam_required: Option<bool>,
    #[serde(default)]
    topic_ids: Vec<String>,
    #[serde(default)]
    owner_organisation_id: Value,
    #[serde(default)]
    planning_budget: Value,
}
async fn budget(db: &mut PgConnection, template: &str, raw: &Value) -> Result<()> {
    if raw.is_null() {
        budget_dao::remove(db, template).await?;
        return Ok(());
    }
    if raw
        .as_object()
        .ok_or(BAD)?
        .keys()
        .any(|k| !matches!(k.as_str(), "amount" | "currency" | "rate_unit"))
    {
        return Err(BAD);
    }
    let amount = raw["amount"].as_number().ok_or(BAD)?;
    let value = crate::dashboard::cents(amount).map_err(|_| BAD)?;
    let currency = raw["currency"].as_str().ok_or(BAD)?;
    let unit = match raw.get("rate_unit") {
        Some(v) => v.as_str().ok_or(BAD)?,
        None => "fixed_total",
    };
    if !(1..=999_999_999_999).contains(&value)
        || !matches!(currency, "EUR" | "AUD" | "USD" | "CHF")
        || !matches!(
            unit,
            "fixed_total" | "per_day" | "per_hour" | "per_teaching_unit"
        )
    {
        return Err(BAD);
    }
    let exists = crate::invoice_repository::row_dao::edit_budget(template)
        .optional(&mut *db)
        .await?
        .is_some();
    budget_dao::save(db, template, &amount.to_string(), currency, unit, exists).await?;
    Ok(())
}
pub(super) async fn save(db: &mut PgConnection, key: Option<String>, raw: Value) -> Result<Value> {
    let set_owner = raw.get("owner_organisation_id").is_some();
    let set_budget = raw.get("planning_budget").is_some();
    let input: Template = serde_json::from_value(raw).map_err(|_| BAD)?;
    let label = input.title.trim();
    if !(1..=200).contains(&label.chars().count())
        || input.description.chars().count() > 12000
        || input.syllabus.chars().count() > 30000
        || input.prerequisites.chars().count() > 8000
    {
        return Err(BAD);
    }
    let mut owner = optional(&input.owner_organisation_id)?;
    let staff = manager(db, owner.as_deref()).await?;
    let topics = input
        .topic_ids
        .iter()
        .map(|s| id(s))
        .collect::<Result<BTreeSet<_>>>()?;
    if topics.len() > 50 {
        return Err(BAD);
    }
    let archived = input.archived.then(|| utc(Timestamp::now()));
    let creating = key.is_none();
    let template: String = if let Some(current) = key {
        let prior = crate::invoice_repository::projection_dao::edit_template_for_id(&current)
            .row_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        let stored = prior.try_get::<Option<String>, _>("owner_organisation_id")?;
        if !set_owner {
            owner = stored.clone();
        }
        if (stored.is_some() || !staff) && stored != owner {
            return Err(DENIED);
        }
        // The edit view cannot mutate either building-block column.
        if stored != owner {
            let (block, source): (bool, bool) =
                crate::invoice_repository::projection_dao::editor_templates_for_id(&current)
                    .record_optional(&mut *db)
                    .await?
                    .ok_or(DENIED)?;
            if block || source {
                return Err(BAD);
            }
        }
        let links = bounded(
            crate::invoice_repository::projection_dao::editor_bindings_for_template_id(&current)
                .row_all(&mut *db)
                .await?,
        )?;
        for link in links {
            if (owner.is_some()
                && link.try_get::<Option<&str>, _>("organisation_id")? != owner.as_deref())
                || (!staff
                    && link.try_get::<bool, _>("published")?
                    && link.try_get::<bool, _>("active")?)
                || matches!(
                    link.try_get::<Option<&str>, _>("status")?,
                    Some("published" | "filled")
                )
            {
                return Err(EditError::Locked);
            }
        }
        let exam = input
            .exam_required
            .unwrap_or(prior.try_get("exam_required")?);
        let renamed = label != prior.try_get::<&str, _>("title")?;
        if renamed {
            webhooks::arm(db, webhooks::Write::Template).await?;
        }
        let saved = CourseWrite::Template
            .save(
                db,
                EditFields {
                    id: &current,
                    title: label,
                    description: &input.description,
                    syllabus: &input.syllabus,
                    prerequisites: &input.prerequisites,
                    organisation: owner.as_deref(),
                    exam,
                    archived: archived.as_deref(),
                    ..Default::default()
                },
            )
            .await?;
        if renamed {
            webhooks::finish_one(db, &saved, Some(webhooks::Notice::TemplateTitle)).await?;
        }
        saved
    } else {
        wire_read_dao::create(
            db,
            wire_read_dao::CreateTemplateArgs {
                title: label,
                description: input.description,
                syllabus: input.syllabus,
                prerequisites: input.prerequisites,
                owner: owner.as_deref(),
                exam_required: input.exam_required.unwrap_or(false),
                archived,
            },
        )
        .await?
    };
    let prior = if creating {
        BTreeSet::new()
    } else {
        bounded(
            crate::invoice_repository::projection_dao::edit_topic_for_template_id(&template)
                .scalar_all::<String>(&mut *db)
                .await?,
        )?
        .into_iter()
        .collect()
    };
    let remove = prior.difference(&topics).collect::<Vec<_>>();
    let add = topics.difference(&prior).collect::<Vec<_>>();
    if !remove.is_empty() {
        crate::invoice_repository::mutation_dao::delete_edit_topic(&mut *db, &template, &remove)
            .await?;
    }
    if !add.is_empty() {
        crate::invoice_repository::ImportTopics::EditTemplate
            .assign(db, &template, add.into_iter().cloned().collect())
            .await?;
    }
    if set_budget {
        budget(db, &template, &input.planning_budget).await?;
    }
    audit(
        db,
        "course.template.saved",
        &template,
        json!({"created":creating}),
    )
    .await?;
    Ok(json!(template))
}
