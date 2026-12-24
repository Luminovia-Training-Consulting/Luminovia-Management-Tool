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
fn topic(r: &PgRow) -> Result<Value> {
    Ok(
        json!({"id":text(r,"topic_id")?,"label_de":text(r,"label_de")?,"label_en":text(r,"label_en")?}),
    )
}
pub(in super::super) async fn courses(db: &mut PgConnection, w: Window) -> Result<Value> {
    let (start, end) = range(&w.p_from, &w.p_to)?;
    let after = w.p_after_id.as_deref().map(key).transpose()?;
    let rows = course_dao::runs_with_slots(db, &start, &end, after.as_deref()).await?;
    if rows.is_empty() {
        return Ok(json!({"items":[],"next_after":null}));
    }
    let mut runs = Vec::<&PgRow>::new();
    let mut ids = Vec::<&str>::new();
    let mut templates = BTreeSet::new();
    let mut slots = BTreeMap::<&str, Vec<Value>>::new();
    let mut more = false;
    for row in &rows {
        let id = text(row, "id")?;
        if ids.last().copied() != Some(id) {
            if runs.len() == PAGE {
                more = true;
                break;
            }
            runs.push(row);
            ids.push(id);
            if row.try_get::<Option<&str>, _>("title")?.is_some() {
                templates.insert(text(row, "template_id")?);
            }
        }
        slots.entry(id).or_default().push(json!({
            "id": text(row, "slot_id")?,
            "starts_at": date(row, "starts_at")?,
            "ends_at": date(row, "ends_at")?,
        }));
    }
    let cursor = if more { ids.last().copied() } else { None };
    let mut topics = BTreeMap::<String, Vec<Value>>::new();
    if !templates.is_empty() {
        for row in
            course_dao::template_topics(db, &templates.into_iter().collect::<Vec<_>>()).await?
        {
            let entry = if row.try_get::<Option<&str>, _>("topic_id")?.is_some() {
                topic(&row)?
            } else {
                Value::Null
            };
            topics
                .entry(row.try_get("template_id")?)
                .or_default()
                .push(json!({"topics":entry}));
        }
    }
    let mut lecturers = BTreeMap::<String, Vec<Value>>::new();
    for row in course_dao::course_lecturers(db, &ids).await? {
        lecturers
            .entry(row.try_get("course_run_id")?)
            .or_default()
            .push(json!({
                "id": text(&row, "lecturer_id")?,
                "display_name": row.try_get::<Option<&str>, _>("display_name")?.unwrap_or_default(),
            }));
    }
    let mut items = Vec::with_capacity(runs.len());
    for r in runs {
        let id = text(r, "id")?;
        let template = text(r, "template_id")?;
        let course=r.try_get::<Option<&str>,_>("title")?.map(|title|
 json!({"title":title,"course_template_topics":topics.get(template).map_or(&[][..],Vec::as_slice)}));
        let organisation = r
            .try_get::<Option<&str>, _>("name")?
            .map(|name| json!({"name":name}));
        items.push(json!({
            "id": id,
            "template_id": template,
            "organisation_id": r.try_get::<Option<&str>, _>("organisation_id")?,
            "time_zone": text(r, "time_zone")?,
            "course_sessions": slots.remove(id).ok_or(INVALID)?,
            "course_templates": course,
            "organisations": organisation,
            "lecturers": lecturers.remove(id).unwrap_or_default(),
        }));
    }
    Ok(json!({"items":items,"next_after":cursor}))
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
            topics.entry(r.try_get("id")?).or_default().push(topic(&r)?);
        }
    }
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        let id = text(&r, "id")?;
        let organisation_name = r
            .try_get::<Option<&str>, _>("organisation_name")?
            .or(r.try_get::<Option<&str>, _>("customer_name_fallback")?)
            .unwrap_or_default();
        items.push(json!({"id":id,"title":text(&r,"title")?,"course_run_id":r.try_get::<Option<&str>,_>("course_run_id")?,
 "organisation_id":r.try_get::<Option<&str>,_>("organisation_id")?,
 "organisation_name":organisation_name,
 "topics":topics.remove(id).unwrap_or_default()}));
    }
    Ok(Value::Array(items))
}
