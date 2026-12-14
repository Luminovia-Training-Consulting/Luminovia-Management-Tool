use super::{
    BAD, DENIED, Deserialize, EditError, PgConnection, Result, Row, Timestamp, Value, audit,
    bounded, id, json, manager, optional, utc,
};
use crate::invoice_repository::schedule_webhooks as webhooks;
use std::collections::BTreeSet;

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
        sqlx::query("delete from private.edit_budget where template_id=$1::text::uuid")
            .bind(template)
            .execute(db)
            .await?;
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
    let exists = sqlx::query(
        "select template_id from private.edit_budget where template_id=$1::text::uuid for update",
    )
    .bind(template)
    .fetch_optional(&mut *db)
    .await?
    .is_some();
    let sql = if exists {
        "update private.edit_budget set amount=$2::text::numeric,currency=$3,rate_unit=$4 where template_id=$1::text::uuid"
    } else {
        "insert into private.edit_budget(template_id,amount,currency,rate_unit) values($1::text::uuid,$2::text::numeric,$3,$4)"
    };
    sqlx::query(sql)
        .bind(template)
        .bind(amount.to_string())
        .bind(currency)
        .bind(unit)
        .execute(db)
        .await?;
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
        let prior=sqlx::query("select owner_organisation_id::text,exam_required,title from private.edit_template where id=$1::text::uuid for update")
            .bind(&current).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        let stored = prior.try_get::<Option<String>, _>("owner_organisation_id")?;
        if !set_owner {
            owner = stored.clone();
        }
        if (stored.is_some() || !staff) && stored != owner {
            return Err(DENIED);
        }
        // The edit view cannot mutate either building-block column.
        if stored != owner {
            let (block, source): (bool, bool) = sqlx::query_as(
                "select building_block_id is not null,building_block_source_id is not null
                 from private.editor_templates where id=$1::text::uuid",
            )
            .bind(&current)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
            if block || source {
                return Err(BAD);
            }
        }
        let links = bounded(
            sqlx::query(
                "select organisation_id::text,published,archived_at is null as active,status
            from private.editor_bindings where template_id=$1::text::uuid limit 50001",
            )
            .bind(&current)
            .fetch_all(&mut *db)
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
        let saved: String = sqlx::query_scalar(
            crate::invoice_repository::taxonomy::arm(
                db,
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_EDIT_TEMPLATE,
            )
            .await?,
        )
        .bind(label)
        .bind(input.description)
        .bind(input.syllabus)
        .bind(input.prerequisites)
        .bind(&owner)
        .bind(exam)
        .bind(&archived)
        .bind(current)
        .fetch_one(&mut *db)
        .await?;
        if renamed {
            webhooks::finish_one(db, &saved, Some(webhooks::Notice::TemplateTitle)).await?;
        }
        saved
    } else {
        sqlx::query_scalar(crate::invoice_repository::business_activity::CREATED_EDIT_TEMPLATE)
            .bind(label)
            .bind(input.description)
            .bind(input.syllabus)
            .bind(input.prerequisites)
            .bind(&owner)
            .bind(input.exam_required.unwrap_or(false))
            .bind(&archived)
            .fetch_one(&mut *db)
            .await?
    };
    let prior = if creating {
        BTreeSet::new()
    } else {
        bounded(sqlx::query_scalar::<_,String>("select topic_id::text from private.edit_topic where template_id=$1::text::uuid limit 50001")
            .bind(&template).fetch_all(&mut *db).await?)?.into_iter().collect()
    };
    let remove = prior.difference(&topics).collect::<Vec<_>>();
    let add = topics.difference(&prior).collect::<Vec<_>>();
    if !remove.is_empty() {
        sqlx::query("delete from private.edit_topic where template_id=$1::text::uuid and topic_id=any($2::text[]::uuid[])")
            .bind(&template).bind(remove).execute(&mut *db).await?;
    }
    if !add.is_empty() {
        sqlx::query(
            crate::invoice_repository::taxonomy::topics(
                db,
                &add,
                crate::invoice_repository::taxonomy::sql::EDIT_TEMPLATE,
            )
            .await?,
        )
        .bind(&template)
        .bind(add)
        .execute(&mut *db)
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
