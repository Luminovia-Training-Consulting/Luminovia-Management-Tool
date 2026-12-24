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
}

fn time(row: &PgRow, key: &str) -> Result<Option<String>> {
    row.try_get::<Option<&str>, _>(key)?
        .map(instant)
        .transpose()
}
fn append(target: &mut Value, key: &str, value: Value) -> Result<()> {
    target[key].as_array_mut().ok_or(INVALID)?.push(value);
    Ok(())
}
pub(super) async fn facets(db: &mut PgConnection, internal: bool, own: bool) -> Result<Value> {
    let lecturers = wire_read_dao::facet_lecturers(db, internal, own)
        .await?
        .into_iter()
        .map(|(id, display_name)| json!({ "id": id, "display_name": display_name }))
        .collect::<Vec<_>>();
    let companies = wire_read_dao::facet_companies(db, internal, own)
        .await?
        .into_iter()
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect::<Vec<_>>();
    Ok(json!({ "lecturers": lecturers, "companies": companies }))
}
pub(super) async fn page(db: &mut PgConnection, q: Page) -> Result<Value> {
    if q.before_at.is_some() != q.before_id.is_some() || (q.run.is_some() && q.before_at.is_some())
    {
        return Err(BAD);
    }
    if let Some(at) = &q.before_at {
        time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339)
            .map_err(|_| BAD)?;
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
    let mut index = HashMap::new();
    for r in rows {
        let key = text(&r, "id")?;
        index.insert(key.to_owned(), items.len());
        let mut row = json!({"id":key,"published":flag(&r,"published")?,"own_lecturers_only":flag(&r,"own_lecturers_only")?,
 "archived_at":time(&r,"archived_at")?,"created_at":instant(text(&r,"created_at")?)?,"course_sessions":[],"jobs":[],"topics":[]});
        for field in [
            "template_id",
            "organisation_id",
            "time_zone",
            "delivery_type",
            "venue",
            "teaching_language",
            "creation_origin",
        ] {
            row[field] = json!(r.try_get::<Option<&str>, _>(field)?);
        }
        items.push(row);
    }
    let ids = index.keys().cloned().collect::<Vec<_>>();
    let slots = wire_read_dao::slots(db, &ids).await?;
    if slots.len() > 10000 {
        return Err(ReadError::TooLarge);
    }
    for slot in slots {
        let pos = *index.get(text(&slot, "course_run_id")?).ok_or(INVALID)?;
        append(
            &mut items[pos],
            "course_sessions",
            json!({"id":text(&slot,"id")?,"starts_at":instant(text(&slot,"starts_at")?)?,"ends_at":instant(text(&slot,"ends_at")?)?}),
        )?;
    }
    let offers = wire_read_dao::offers(db, &ids, q.internal, q.own).await?;
    if offers.len() > 2000 {
        return Err(ReadError::TooLarge);
    }
    let keys = offers
        .iter()
        .map(|j| text(j, "id"))
        .collect::<Result<Vec<_>>>()?;
    let mut starts = if keys.is_empty() {
        HashMap::new()
    } else {
        crate::invoice_repository::period::earliest(
            db,
            crate::invoice_repository::period::Starts::LibraryOffer,
            keys.clone(),
        )
        .await?
    };
    let mut claims = HashMap::<String, Vec<Value>>::new();
    if q.assignments && !offers.is_empty() {
        let rows =
            crate::invoice_repository::projection_dao::library_assignments_for_many_job_id(&keys)
                .row_all(&mut *db)
                .await?;
        if rows.len() > 10000 {
            return Err(ReadError::TooLarge);
        }
        for r in rows {
            let profile = r
                .try_get::<Option<&str>, _>("display_name")?
                .map(|name| json!({"display_name":name}));
            claims.entry(text(&r,"job_id")?.to_owned()).or_default().push(json!({"lecturer_id":text(&r,"lecturer_id")?,"profiles":profile,"status":"confirmed"}));
        }
    }
    for j in offers {
        let pos = *index.get(text(&j, "course_run_id")?).ok_or(INVALID)?;
        let key = text(&j, "id")?;
        let first = starts
            .remove(key)
            .map(utc)
            .into_iter()
            .map(|at| json!({"starts_at":at}))
            .collect::<Vec<_>>();
        let mut row = json!({"id":key,"title":text(&j,"title")?,"status":text(&j,"status")?,
 "company_internal":flag(&j,"company_internal")?,"claim_deadline":time(&j,"claim_deadline")?,"first_session":first});
        if q.assignments {
            row["capacity"] = json!(j.try_get::<i32, _>("capacity")?);
            row["job_claims"] = Value::Array(claims.remove(key).unwrap_or_default());
        } else if q.own {
            row["own_claim"] = if flag(&j, "mine")? {
                json!([{"lecturer_id":actor}])
            } else {
                json!([])
            };
        }
        append(&mut items[pos], "jobs", row)?;
    }
    if q.metadata {
        metadata(db, &mut items, q.run.is_some()).await?;
    }
    Ok(Value::Array(items))
}

async fn metadata(db: &mut PgConnection, items: &mut [Value], full: bool) -> Result<()> {
    let mut companies = HashMap::new();
    let mut company_ids = items
        .iter()
        .filter_map(|row| row["organisation_id"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    company_ids.sort_unstable();
    company_ids.dedup();
    if !company_ids.is_empty() {
        for company in
            crate::invoice_repository::projection_dao::library_customers_for_many_id(&company_ids)
                .row_all(&mut *db)
                .await?
        {
            companies.insert(
                text(&company, "id")?.to_owned(),
                json!({"name":text(&company,"name")?,"archived_at":time(&company,"archived_at")?}),
            );
        }
    }
    let mut keys = items
        .iter()
        .filter_map(|row| row["template_id"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    keys.sort_unstable();
    keys.dedup();
    let mut templates = HashMap::new();
    if !keys.is_empty() {
        for row in wire_read_dao::templates(db, &keys, full).await? {
            let key = text(&row, "id")?;
            let mut item = json!({
                "id": key,
                "exam_required": flag(&row, "exam_required")?,
                "archived_at": time(&row, "archived_at")?,
            });
            let fields = if full {
                [
                    "title",
                    "description",
                    "syllabus",
                    "prerequisites",
                    "owner_organisation_id",
                    "building_block_id",
                    "building_block_source_id",
                ]
                .as_slice()
            } else {
                [
                    "title",
                    "description",
                    "owner_organisation_id",
                    "building_block_id",
                    "building_block_source_id",
                ]
                .as_slice()
            };
            for k in fields {
                item[k] = json!(row.try_get::<Option<&str>, _>(k)?);
            }
            templates.insert(key.to_owned(), item);
        }
    }
    let mut topics_by_template = HashMap::<String, Vec<Value>>::new();
    if !keys.is_empty() {
        let rows = wire_read_dao::topics(db, &keys).await?;
        if rows.len() > 2500 {
            return Err(ReadError::TooLarge);
        }
        for row in rows {
            let template_id = text(&row, "template_id")?;
            let kind = text(&row, "kind")?;
            let label_de = row
                .try_get::<Option<&str>, _>("label_de")?
                .unwrap_or_default()
                .trim();
            let label_en = row
                .try_get::<Option<&str>, _>("label_en")?
                .unwrap_or_default()
                .trim();
            let name = if !label_de.is_empty() {
                label_de
            } else {
                label_en
            };
            if !name.is_empty() {
                topics_by_template
                    .entry(template_id.to_owned())
                    .or_default()
                    .push(json!({"id": format!("{kind}:{name}"), "name": name}));
            }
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
