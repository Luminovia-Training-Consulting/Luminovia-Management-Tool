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
    company: Option<String>,
    run: Option<String>,
    before_at: Option<String>,
    before_id: Option<String>,
    assignments: bool,
    metadata: bool,
    own: bool,
    internal: bool,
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
    let rows = wire_read_dao::page(
        db,
        &actor,
        q.run.as_deref().map(id).transpose()?.as_deref(),
        q.company.as_deref().map(id).transpose()?.as_deref(),
        q.before_at.as_deref(),
        q.before_id.as_deref().map(id).transpose()?.as_deref(),
        q.internal,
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
 "archived_at":time(&r,"archived_at")?,"created_at":instant(text(&r,"created_at")?)?,"course_sessions":[],"jobs":[]});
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
    let offers = wire_read_dao::offers(db, &ids, q.internal).await?;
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
    let company_ids = items
        .iter()
        .filter_map(|row| row["organisation_id"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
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
    let keys = items
        .iter()
        .filter_map(|row| row["template_id"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    let rows = wire_read_dao::templates(db, &keys).await?;
    let mut templates = HashMap::new();
    for mut template in super::templates(db, rows).await? {
        if !full {
            let fields = template.as_object_mut().ok_or(INVALID)?;
            fields.remove("syllabus");
            fields.remove("prerequisites");
        }
        templates.insert(template["id"].as_str().ok_or(INVALID)?.to_owned(), template);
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
    }
    Ok(())
}
