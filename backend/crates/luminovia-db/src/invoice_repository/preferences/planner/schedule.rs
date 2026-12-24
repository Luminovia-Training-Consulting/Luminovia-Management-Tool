//! Course calendars respect the same course and customer visibility as the ordinary
//! lists. Keep hidden embeds null. Fetch related records by page, never per slot.
use super::*;
use std::collections::BTreeSet;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CalendarCourseRunsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Window {
    p_from: String,
    p_to: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_after_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_include_events: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "AssignmentCalendarMetadataInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Metadata {
    p_job_ids: Vec<String>,
}
use super::course_dao::PAGE;
pub(in super::super) async fn courses(db: &mut PgConnection, w: Window) -> Result<Value> {
    let (start, end) = range(&w.p_from, &w.p_to)?;
    let after = w.p_after_id.as_deref().map(key).transpose()?;
    let include_events = w.p_include_events && w.p_after_id.is_none();
    let rows = course_dao::runs_with_slots(db, &start, &end, after.as_deref()).await?;
    let mut payload = if rows.is_empty() {
        json!({"items":[],"next_after":null})
    } else {
        let mut runs = Vec::<&course_dao::RunSlotRow>::new();
        let mut ids = Vec::<&str>::new();
        let mut templates = BTreeSet::new();
        let mut slots = BTreeMap::<&str, Vec<Value>>::new();
        let mut more = false;
        for row in &rows {
            let id = row.id.as_str();
            if ids.last().copied() != Some(id) {
                if runs.len() == PAGE {
                    more = true;
                    break;
                }
                runs.push(row);
                ids.push(id);
                if row.title.is_some() {
                    templates.insert(row.template_id.as_str());
                }
            }
            slots.entry(id).or_default().push(json!({
                "id": row.slot_id,
                "starts_at": instant(&row.starts_at)?,
                "ends_at": instant(&row.ends_at)?,
            }));
        }
        let cursor = if more { ids.last().copied() } else { None };
        let mut topics = BTreeMap::<String, Vec<Value>>::new();
        if !templates.is_empty() {
            for row in
                course_dao::template_topics(db, &templates.into_iter().collect::<Vec<_>>()).await?
            {
                let entry = if let Some(topic_id) = row.topic_id {
                    json!({
                        "id": topic_id,
                        "label_de": row.label_de.ok_or(INVALID)?,
                        "label_en": row.label_en.ok_or(INVALID)?,
                    })
                } else {
                    Value::Null
                };
                topics
                    .entry(row.template_id)
                    .or_default()
                    .push(json!({"topics":entry}));
            }
        }
        let mut lecturers = BTreeMap::<String, Vec<Value>>::new();
        for row in course_dao::course_lecturers(db, &ids).await? {
            lecturers.entry(row.course_run_id).or_default().push(json!({
                "id": row.lecturer_id,
                "display_name": row.display_name.unwrap_or_default(),
            }));
        }
        let mut items = Vec::with_capacity(runs.len());
        for r in runs {
            let id = r.id.as_str();
            let template = r.template_id.as_str();
            let course = r.title.as_deref().map(|title| {
                json!({
                    "title": title,
                    "course_template_topics": topics.get(template).map_or(&[][..], Vec::as_slice),
                })
            });
            let organisation = r.name.as_deref().map(|name| json!({"name":name}));
            items.push(json!({
                "id": id,
                "template_id": template,
                "organisation_id": r.organisation_id,
                "time_zone": r.time_zone,
                "course_sessions": slots.remove(id).ok_or(INVALID)?,
                "course_templates": course,
                "organisations": organisation,
                "lecturers": lecturers.remove(id).unwrap_or_default(),
            }));
        }
        json!({"items":items,"next_after":cursor})
    };
    if include_events {
        payload["events"] = super::global::published(db, start, end).await?;
    }
    Ok(payload)
}
pub(in super::super) async fn metadata(db: &mut PgConnection, m: Metadata) -> Result<Value> {
    if m.p_job_ids.len() > 1000 {
        return Err(BAD);
    }
    let ids = m
        .p_job_ids
        .iter()
        .map(|id| key(id))
        .collect::<Result<BTreeSet<_>>>()?
        .into_iter()
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(json!([]));
    }
    let rows = course_dao::metadata(db, &ids).await?;
    let mut topics = BTreeMap::<String, Vec<Value>>::new();
    if !rows.is_empty() {
        for r in course_dao::job_topics(db, &ids).await? {
            topics.entry(r.id).or_default().push(json!({
                "id": r.topic_id,
                "label_de": r.label_de,
                "label_en": r.label_en,
            }));
        }
    }
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        let organisation_name = r
            .organisation_name
            .or(r.customer_name_fallback)
            .unwrap_or_default();
        let row_topics = topics.remove(&r.id).unwrap_or_default();
        items.push(json!({
            "id": r.id,
            "title": r.title,
            "course_run_id": r.course_run_id,
            "organisation_id": r.organisation_id,
            "organisation_name": organisation_name,
            "topics": row_topics,
        }));
    }
    Ok(Value::Array(items))
}
