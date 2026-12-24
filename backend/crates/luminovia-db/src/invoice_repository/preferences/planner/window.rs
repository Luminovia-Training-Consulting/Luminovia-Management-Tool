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
    let actor = key(&p.p_actor)?;
    let (items, has_more) = match p.p_kind {
        Kind::Personal => {
            let rows = dao::personal_page(db, &actor, from, to, after.zip(cursor)).await?;
            let has_more = rows.len() > 250;
            let items = rows
                .into_iter()
                .take(250)
                .map(|r| {
                    Ok(json!({
                        "id": r.id,
                        "starts_at": instant(&r.starts_at)?,
                        "ends_at": instant(&r.ends_at)?,
                        "title": r.title,
                        "user_id": r.user_id,
                        "description": r.description,
                        "meeting_url": r.meeting_url,
                        "time_zone": r.time_zone,
                        "recurrence_series_id": r.recurrence_series_id,
                        "edit_version": r.edit_version,
                    }))
                })
                .collect::<Result<Vec<_>>>()?;
            (items, has_more)
        }
        Kind::Assignments => {
            let rows = dao::assignment_page(db, &actor, from, to, after.zip(cursor)).await?;
            let has_more = rows.len() > 250;
            let items = rows
                .into_iter()
                .take(250)
                .map(|r| {
                    let organisation_name = r.organisation_name.or(r.customer_name_fallback);
                    Ok(json!({
                        "id": r.id,
                        "starts_at": instant(&r.starts_at)?,
                        "ends_at": instant(&r.ends_at)?,
                        "job_claims": {
                            "job_id": r.job_id,
                            "title": r.job_title,
                            "course_run_id": r.course_run_id,
                            "organisation_id": r.organisation_id,
                            "organisation_name": organisation_name,
                        },
                    }))
                })
                .collect::<Result<Vec<_>>>()?;
            (items, has_more)
        }
    };
    Ok(json!({"items":items,"has_more":has_more}))
}
