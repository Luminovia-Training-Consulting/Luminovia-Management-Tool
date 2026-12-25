//! Course directory. Parent limits apply before reading slots or allocations.
//! No customer names, contacts or identity fields are inferred from related jobs.
mod wire_read_dao;
use super::super::*;
use super::instant;
use std::collections::HashMap;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseLibraryRunsPage"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    actor: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    company: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    run: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    before_at: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    before_id: Option<String>,
    assignments: bool,
    metadata: bool,
    own: bool,
    internal: bool,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    lecturer: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    search: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    include_readiness: bool,
}

fn time(value: Option<&str>) -> Result<Option<String>> {
    value.map(instant).transpose()
}
fn append(target: &mut Value, key: &str, value: Value) -> Result<()> {
    target[key].as_array_mut().ok_or(INVALID)?.push(value);
    Ok(())
}
pub(super) async fn facets(db: &mut PgConnection, internal: bool, own: bool) -> Result<Value> {
    let wire_read_dao::Facets {
        lecturers,
        companies,
    } = wire_read_dao::facets(db, internal, own).await?;
    let lecturers = lecturers
        .into_iter()
        .map(|(id, display_name)| json!({ "id": id, "display_name": display_name }))
        .collect::<Vec<_>>();
    let companies = companies
        .into_iter()
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect::<Vec<_>>();
    Ok(json!({ "lecturers": lecturers, "companies": companies }))
}
fn pg_opt_cmp(a: &Option<String>, b: &Option<String>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(x), Some(y)) => x.cmp(y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}
pub(super) async fn page(db: &mut PgConnection, q: Page) -> Result<Value> {
    if q.before_at.is_some() != q.before_id.is_some() || (q.run.is_some() && q.before_at.is_some())
    {
        return Err(BAD);
    }
    if let Some(at) = &q.before_at {
        crate::invoice_repository::records::parse_rfc3339(at).ok_or(BAD)?;
    }
    let actor = id(&q.actor)?;
    let run = q.run.as_deref().map(id).transpose()?;
    let company = q.company.as_deref().map(id).transpose()?;
    let before_id = q.before_id.as_deref().map(id).transpose()?;
    let lecturer = q.lecturer.as_deref().map(id).transpose()?;
    let search = q
        .search
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if search.is_some_and(|value| value.contains('\0') || value.chars().count() > 200) {
        return Err(BAD);
    }
    let rows = wire_read_dao::page(
        db,
        &wire_read_dao::PageQuery {
            actor: &actor,
            run: run.as_deref(),
            company: company.as_deref(),
            before_at: q.before_at.as_deref(),
            before_id: before_id.as_deref(),
            internal: q.internal,
            own: q.own,
            lecturer: lecturer.as_deref(),
            search,
        },
    )
    .await?;
    if rows.is_empty() {
        return Ok(json!([]));
    }
    let mut items = Vec::with_capacity(rows.len());
    let mut index = HashMap::with_capacity(rows.len());
    for r in rows {
        let key = r.id;
        index.insert(key.clone(), items.len());
        let row = json!({
            "id": key,
            "published": r.published,
            "own_lecturers_only": r.own_lecturers_only,
            "archived_at": time(r.archived_at.as_deref())?,
            "created_at": instant(&r.created_at)?,
            "course_sessions": [],
            "jobs": [],
            "topics": [],
            "template_id": r.template_id,
            "organisation_id": r.organisation_id,
            "time_zone": r.time_zone,
            "delivery_type": r.delivery_type,
            "venue": r.venue,
            "teaching_language": r.teaching_language,
            "creation_origin": r.creation_origin,
        });
        items.push(row);
    }
    let ids = index.keys().cloned().collect::<Vec<_>>();
    let (company_ids, template_ids) = if q.metadata {
        let mut companies = items
            .iter()
            .filter_map(|row| row["organisation_id"].as_str().map(str::to_owned))
            .collect::<Vec<_>>();
        companies.sort_unstable();
        companies.dedup();
        let mut templates = items
            .iter()
            .filter_map(|row| row["template_id"].as_str().map(str::to_owned))
            .collect::<Vec<_>>();
        templates.sort_unstable();
        templates.dedup();
        (companies, templates)
    } else {
        (Vec::new(), Vec::new())
    };
    let full = q.run.is_some();
    let mut children = wire_read_dao::run_children(
        db,
        &wire_read_dao::ChildrenQuery {
            run_ids: &ids,
            internal: q.internal,
            own: q.own,
            assignments: q.assignments,
            metadata: q.metadata,
            full,
            company_ids: &company_ids,
            template_ids: &template_ids,
        },
    )
    .await?;
    if children.slots.len() > 10000 {
        return Err(ReadError::TooLarge);
    }
    let mut slots = Vec::with_capacity(children.slots.len());
    for slot in children.slots {
        let at = crate::invoice_repository::period::stamp(&slot.starts_at)?;
        slots.push((at, slot));
    }
    slots.sort_by(|(at_a, a), (at_b, b)| {
        a.course_run_id
            .cmp(&b.course_run_id)
            .then_with(|| at_a.cmp(at_b))
            .then_with(|| a.id.cmp(&b.id))
    });
    for (_, slot) in slots {
        let pos = *index.get(&slot.course_run_id).ok_or(INVALID)?;
        append(
            &mut items[pos],
            "course_sessions",
            json!({
                "id": slot.id,
                "starts_at": instant(&slot.starts_at)?,
                "ends_at": instant(&slot.ends_at)?,
            }),
        )?;
    }
    if children.offers.len() > 2000 {
        return Err(ReadError::TooLarge);
    }
    children.offers.sort_by(|a, b| {
        a.course_run_id
            .cmp(&b.course_run_id)
            .then_with(|| a.id.cmp(&b.id))
    });
    let keys = children
        .offers
        .iter()
        .map(|j| j.id.as_str())
        .collect::<Vec<_>>();
    let mut starts = if keys.is_empty() {
        HashMap::new()
    } else {
        crate::invoice_repository::period::earliest(
            db,
            crate::invoice_repository::period::Starts::LibraryOffer,
            keys,
        )
        .await?
    };
    let mut claims = HashMap::<String, Vec<Value>>::new();
    if q.assignments && !children.offers.is_empty() {
        if children.assignments.len() > 10000 {
            return Err(ReadError::TooLarge);
        }
        children.assignments.sort_by(|a, b| {
            a.job_id
                .cmp(&b.job_id)
                .then_with(|| a.lecturer_id.cmp(&b.lecturer_id))
        });
        for r in children.assignments {
            let profile = r.display_name.map(|name| json!({ "display_name": name }));
            claims.entry(r.job_id).or_default().push(
                json!({"lecturer_id": r.lecturer_id, "profiles": profile, "status": "confirmed"}),
            );
        }
    }
    for j in &children.offers {
        let pos = *index.get(&j.course_run_id).ok_or(INVALID)?;
        let key = j.id.as_str();
        let first = starts
            .remove(key)
            .map(utc)
            .into_iter()
            .map(|at| json!({"starts_at":at}))
            .collect::<Vec<_>>();
        let mut row = json!({
            "id": key,
            "title": &j.title,
            "status": &j.status,
            "company_internal": j.company_internal,
            "claim_deadline": time(j.claim_deadline.as_deref())?,
            "first_session": first,
        });
        if q.assignments {
            row["capacity"] = json!(j.capacity);
            row["job_claims"] = Value::Array(claims.remove(key).unwrap_or_default());
        } else if q.own {
            row["own_claim"] = if j.mine {
                json!([{"lecturer_id": actor}])
            } else {
                json!([])
            };
        }
        append(&mut items[pos], "jobs", row)?;
    }
    if q.metadata {
        apply_metadata(
            &mut items,
            full,
            children.customers,
            children.templates,
            children.topics,
        )?;
    }
    if q.include_readiness {
        let active_ids = items
            .iter()
            .filter(|item| item["archived_at"].is_null())
            .filter_map(|item| item["id"].as_str().map(str::to_owned))
            .collect::<Vec<_>>();
        let mut readiness = if active_ids.is_empty() {
            HashMap::new()
        } else {
            crate::invoice_repository::training::overview::card_progress_map(
                db,
                &active_ids,
                jiff::Timestamp::now(),
            )
            .await?
        };
        for item in &mut items {
            let value = item["id"]
                .as_str()
                .and_then(|key| readiness.remove(key))
                .unwrap_or(Value::Null);
            item["readiness"] = value;
        }
    }
    Ok(Value::Array(items))
}

fn apply_metadata(
    items: &mut [Value],
    full: bool,
    customer_rows: Vec<wire_read_dao::CustomerRow>,
    template_rows: Vec<wire_read_dao::TemplateRow>,
    mut topic_rows: Vec<wire_read_dao::TopicRow>,
) -> Result<()> {
    let mut companies = HashMap::with_capacity(customer_rows.len());
    for company in customer_rows {
        companies.insert(
            company.id,
            json!({"name": company.name, "archived_at": time(company.archived_at.as_deref())?}),
        );
    }
    if template_rows.len() > 50 {
        return Err(ReadError::TooLarge);
    }
    let mut templates = HashMap::with_capacity(template_rows.len());
    for row in template_rows {
        let key = row.id;
        let mut item = json!({
            "id": &key,
            "exam_required": row.exam_required,
            "archived_at": time(row.archived_at.as_deref())?,
            "title": row.title,
            "description": row.description,
            "owner_organisation_id": row.owner_organisation_id,
            "building_block_id": row.building_block_id,
            "building_block_source_id": row.building_block_source_id,
        });
        if full {
            item["syllabus"] = json!(row.syllabus);
            item["prerequisites"] = json!(row.prerequisites);
        }
        templates.insert(key, item);
    }
    if topic_rows.len() > 2500 {
        return Err(ReadError::TooLarge);
    }
    topic_rows.sort_by(|a, b| {
        a.template_id
            .cmp(&b.template_id)
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| pg_opt_cmp(&a.label_de, &b.label_de))
            .then_with(|| pg_opt_cmp(&a.label_en, &b.label_en))
    });
    let mut topics_by_template = HashMap::<String, Vec<Value>>::new();
    for row in topic_rows {
        let label_de = row.label_de.as_deref().unwrap_or_default().trim();
        let label_en = row.label_en.as_deref().unwrap_or_default().trim();
        let name = if !label_de.is_empty() {
            label_de
        } else {
            label_en
        };
        if !name.is_empty() {
            topics_by_template
                .entry(row.template_id)
                .or_default()
                .push(json!({"id": format!("{}:{name}", row.kind), "name": name}));
        }
    }
    let field = if full {
        "course_templates"
    } else {
        "course_template_summary"
    };
    for item in items {
        item["organisations"] = item["organisation_id"]
            .as_str()
            .and_then(|k| companies.get(k))
            .cloned()
            .unwrap_or(Value::Null);
        item[field] = item["template_id"]
            .as_str()
            .and_then(|k| templates.get(k))
            .cloned()
            .unwrap_or(Value::Null);
        item["topics"] = item["template_id"]
            .as_str()
            .and_then(|k| topics_by_template.get(k))
            .cloned()
            .map(Value::Array)
            .unwrap_or_else(|| Value::Array(Vec::new()));
    }
    Ok(())
}
