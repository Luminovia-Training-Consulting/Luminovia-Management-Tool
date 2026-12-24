//! Windowed personal calendar and assignment links. Only the authenticated
//! owner's active assignment intervals are visible, never claim pricing.
use super::*;
mod dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PersonalCalendarWindowKind"))]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Personal,
    Assignments,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PersonalCalendarWindowInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    p_actor: String,
    p_kind: Kind,
    p_from: String,
    p_to: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_after_at: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_after_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct First {
    p_actor: String,
    p_job_id: String,
}

pub(in super::super) async fn first(db: &mut PgConnection, p: First) -> Result<Value> {
    let start = dao::first(db, &key(&p.p_actor)?, &key(&p.p_job_id)?).await?;
    Ok(json!(start.map(utc)))
}

pub(in super::super) async fn page(db: &mut PgConnection, p: Page) -> Result<Value> {
    let (from, to) = range(&p.p_from, &p.p_to)?;
    if p.p_after_at.is_some() != p.p_after_id.is_some() {
        return Err(BAD);
    }
    let after = p.p_after_at.as_deref().map(moment).transpose()?.map(utc);
    let cursor = p.p_after_id.as_deref().map(key).transpose()?;
    let rows = dao::page(
        db,
        &p.p_kind,
        &key(&p.p_actor)?,
        from,
        to,
        after.zip(cursor),
    )
    .await?;
    let mut items = Vec::with_capacity(rows.len());
    for r in rows.iter().take(250) {
        let mut item = json!({"id":text(r,"id")?,"starts_at":instant(text(r,"starts_at")?)?,"ends_at":instant(text(r,"ends_at")?)?});
        match p.p_kind {
            Kind::Personal => {
                for field in [
                    "title",
                    "user_id",
                    "description",
                    "meeting_url",
                    "time_zone",
                    "recurrence_series_id",
                ] {
                    item[field] = json!(r.try_get::<Option<&str>, _>(field)?);
                }
                item["edit_version"] = json!(r.try_get::<i32, _>("edit_version")?);
            }
            Kind::Assignments => {
                let organisation_id = r.try_get::<Option<&str>, _>("organisation_id")?;
                let organisation_name = r
                    .try_get::<Option<&str>, _>("organisation_name")?
                    .or(r.try_get::<Option<&str>, _>("customer_name_fallback")?);
                item["job_claims"] = json!({
                    "job_id": text(r, "job_id")?,
                    "title": r.try_get::<Option<&str>, _>("job_title")?,
                    "course_run_id": r.try_get::<Option<&str>, _>("course_run_id")?,
                    "organisation_id": organisation_id,
                    "organisation_name": organisation_name,
                });
            }
        }
        items.push(item);
    }
    Ok(json!({"items":items,"has_more":rows.len()>250}))
}
