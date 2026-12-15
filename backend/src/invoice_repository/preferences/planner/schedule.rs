//! Course calendars respect the same course and customer visibility as the ordinary
//! lists. Keep hidden embeds null. Fetch related records by page, never per slot.
use super::*;
use std::collections::BTreeSet;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Window {
    p_from: String,
    p_to: String,
    p_after_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Metadata {
    p_job_ids: Vec<String>,
}
const PAGE: usize = 250;
fn topic(r: &PgRow) -> Result<Value> {
    Ok(
        json!({"id":text(r,"topic_id")?,"label_de":text(r,"label_de")?,"label_en":text(r,"label_en")?}),
    )
}
pub(in super::super) async fn courses(db: &mut PgConnection, w: Window) -> Result<Value> {
    let (start, end) = range(&w.p_from, &w.p_to)?;
    let after = w.p_after_id.as_deref().map(key).transpose()?;
    let mut runs=sqlx::query("select r.id::text,r.template_id::text,r.organisation_id::text,r.title,r.name
 from private.planner_runs r
 where ($3::text is null or r.id>$3::text::uuid)
 and exists(select from private.planner_course_slots s where s.course_run_id=r.id and s.starts_at<$2::text::timestamptz and s.ends_at>$1::text::timestamptz)
 order by r.id limit $4")
 .bind(&start).bind(&end).bind(after).bind((PAGE+1) as i64).fetch_all(&mut *db).await?;
    if runs.is_empty() {
        return Ok(json!({"items":[],"next_after":null}));
    }
    let more = runs.len() > PAGE;
    runs.truncate(PAGE);
    let mut ids = vec![];
    let mut templates = BTreeSet::new();
    for r in &runs {
        ids.push(text(r, "id")?);
        if r.try_get::<Option<&str>, _>("title")?.is_some() {
            templates.insert(text(r, "template_id")?);
        }
    }
    let cursor = if more { ids.last().copied() } else { None };
    let mut slots = BTreeMap::<String, Vec<Value>>::new();
    for row in sqlx::query("select course_run_id::text,id::text,starts_at::text,ends_at::text from private.planner_course_slots s
 where course_run_id=any($1::text[]::uuid[]) and starts_at<$3::text::timestamptz and ends_at>$2::text::timestamptz
 order by s.course_run_id,s.starts_at,s.id").bind(ids).bind(start).bind(end).fetch_all(&mut *db).await?{
 slots.entry(row.try_get("course_run_id")?).or_default().push(json!({"id":text(&row,"id")?,
 "starts_at":date(&row,"starts_at")?,"ends_at":date(&row,"ends_at")?}));
 }
    let mut topics = BTreeMap::<String, Vec<Value>>::new();
    if !templates.is_empty() {
        for row in sqlx::query(
            "select l.template_id::text,l.topic_id::text,l.label_de,l.label_en
 from private.planner_course_topics l
 where l.template_id=any($1::text[]::uuid[]) order by l.template_id,l.topic_id",
        )
        .bind(templates.into_iter().collect::<Vec<_>>())
        .fetch_all(db)
        .await?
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
    let mut items = Vec::with_capacity(runs.len());
    for r in &runs {
        let id = text(r, "id")?;
        let template = text(r, "template_id")?;
        let course=r.try_get::<Option<&str>,_>("title")?.map(|title|
 json!({"title":title,"course_template_topics":topics.get(template).map_or(&[][..],Vec::as_slice)}));
        let organisation = r
            .try_get::<Option<&str>, _>("name")?
            .map(|name| json!({"name":name}));
        items.push(json!({"id":id,"template_id":template,"organisation_id":r.try_get::<Option<&str>,_>("organisation_id")?,
 "course_sessions":slots.remove(id).ok_or(INVALID)?,"course_templates":course,"organisations":organisation}));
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
    let rows = sqlx::query(
        "select id::text,title,course_run_id::text,organisation_id::text,organisation_name,
        to_jsonb(j)->>'customer_name_fallback' as customer_name_fallback
 from private.planner_metadata j where j.id=any($1::text[]::uuid[]) order by j.id",
    )
    .bind(&ids)
    .fetch_all(&mut *db)
    .await?;
    let mut topics = BTreeMap::<String, Vec<Value>>::new();
    if !rows.is_empty() {
        for r in sqlx::query(
            "select id::text,topic_id::text,label_de,label_en from private.planner_topics t
 where t.id=any($1::text[]::uuid[]) order by t.id,t.label_de,t.topic_id",
        )
        .bind(ids)
        .fetch_all(db)
        .await?
        {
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
