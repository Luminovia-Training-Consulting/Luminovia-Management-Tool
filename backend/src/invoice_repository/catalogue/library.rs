//! Course library. Fetch child records once per bounded parent page.
use super::super::records::instant;
use super::*;
pub(crate) mod runs;
mod wire_read_dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseLibraryInput"))]
#[serde(tag = "p_lookup", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Query {
    Runs(runs::Page),
    Export {
        company: String,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        run: Option<String>,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        template: Option<String>,
    },
    Codes {
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        after: Option<String>,
    },
    Block {
        block: String,
    },
    Reference {
        template: String,
    },
    Templates {
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        company: Option<String>,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        after: Option<String>,
    },
    Linked {
        template: String,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        before_at: Option<String>,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        before_id: Option<String>,
    },
    Facets {
        #[serde(default)]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
        internal: bool,
        #[serde(default)]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
        own: bool,
    },
}

pub(super) async fn read(db: &mut PgConnection, q: Query) -> Result<Value> {
    let mut list = Vec::new();
    match q {
        Query::Runs(page) => return runs::page(db, page).await,
        Query::Facets { internal, own } => return runs::facets(db, internal, own).await,
        Query::Export {
            company,
            run,
            template,
        } => return export(db, &company, run.as_deref(), template.as_deref()).await,
        Query::Codes { after } => {
            let after = after.as_deref().map(id).transpose()?;
            let codes = wire_read_dao::codes(db, after.as_deref()).await?;
            list.extend(
                codes
                    .into_iter()
                    .map(|(id, code)| json!({"id":id,"code":code})),
            );
        }
        Query::Block { block } => {
            let key = id(&block)?;
            let Some(row) = wire_read_dao::block(&mut *db, &key).await? else {
                return Ok(Value::Null);
            };
            let sources = wire_read_dao::sources(db, &key).await?;
            if sources.len() > 500 {
                return Err(ReadError::TooLarge);
            }
            for s in sources {
                list.push(json!({"id":text(&s,"id")?,"file_name":text(&s,"file_name")?,"sha256":text(&s,"sha256")?,
 "page_count":s.try_get::<i32,_>("page_count")?,"content_pages":s.try_get::<Vec<i32>,_>("content_pages")?,
 "created_on":s.try_get::<Option<&str>,_>("created_on")?,"revision_on":s.try_get::<Option<&str>,_>("revision_on")?,
 "is_primary":flag(&s,"is_primary")?}));
            }
            return Ok(
                json!({"id":key,"code":text(&row,"code")?,"duration_days":row.try_get::<i32,_>("duration_days")?,
 "duration_hours":row.try_get::<f64,_>("duration_hours")?,"notes":text(&row,"notes")?,"building_block_sources":list}),
            );
        }
        Query::Reference { template } => {
            let pair = crate::invoice_repository::projection_dao::library_templates_for_id(&id(
                &template,
            )?)
            .record_optional::<(Option<String>, Option<String>)>(db)
            .await?;
            return Ok(pair.map_or(Value::Null,|(block,source)|json!({"building_block_id":block,"building_block_source_id":source})));
        }
        Query::Templates { company, after } => {
            let after = after.as_deref().map(id).transpose()?;
            let company = company.as_deref().map(id).transpose()?;
            let rows = wire_read_dao::templates(db, after.as_deref(), company.as_deref()).await?;
            return Ok(Value::Array(templates(db, rows).await?));
        }
        Query::Linked {
            template,
            before_at,
            before_id,
        } => {
            if before_at.is_some() != before_id.is_some() {
                return Err(BAD);
            }
            if let Some(at) = &before_at {
                time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339)
                    .map_err(|_| BAD)?;
            }
            let template = id(&template)?;
            let before_id = before_id.as_deref().map(id).transpose()?;
            let runs =
                wire_read_dao::linked(db, &template, before_at.as_deref(), before_id.as_deref())
                    .await?;
            let ids = runs
                .iter()
                .map(|r| text(r, "id"))
                .collect::<Result<Vec<_>>>()?;
            let first = crate::invoice_repository::period::earliest(
                db,
                crate::invoice_repository::period::Starts::LibraryLinked,
                ids,
            )
            .await?;
            for r in runs {
                let sessions: Vec<_> = first
                    .get(text(&r, "id")?)
                    .map(|at| json!({"starts_at":crate::invoice_repository::period::utc(*at)}))
                    .into_iter()
                    .collect();
                list.push(json!({"id":text(&r,"id")?,"created_at":instant(text(&r,"created_at")?)?,"time_zone":text(&r,"time_zone")?,"course_sessions":sessions}));
            }
        }
    }
    Ok(Value::Array(list))
}

/// Portable company downloads have no IDs, notes, budget or offer details.
/// Select all parts in the caller's single scoped read transaction.
async fn export(
    db: &mut PgConnection,
    company: &str,
    run: Option<&str>,
    template: Option<&str>,
) -> Result<Value> {
    use crate::invoice_repository::exchange::portable::location;
    let company = id(company)?;
    let mut package = json!({"format":"luminovia.course","version":1});
    let key = match (run, template) {
        (None, Some(template)) => id(template)?,
        (Some(run), None) => {
            let run = id(run)?;
            let row = wire_read_dao::export_run(&mut *db, &run, &company)
                .await?
                .ok_or(DENIED)?;
            let slots = wire_read_dao::export_slots(&mut *db, &run).await?;
            if slots.len() > 60 {
                return Err(ReadError::TooLarge);
            }
            let mut sessions = Vec::with_capacity(slots.len());
            for (start, end) in slots {
                sessions.push(json!({"starts_at":instant(&start)?,"ends_at":instant(&end)?}));
            }
            let delivery = text(&row, "delivery_type")?;
            let mut item = json!({"delivery_type":delivery,"time_zone":text(&row,"time_zone")?,
              "teaching_language":row.try_get::<Option<&str>,_>("teaching_language")?,"sessions":sessions});
            if let Some(required) = row.try_get::<Option<bool>, _>("required")? {
                item["exam_required"] = json!(required);
            }
            if delivery == "onsite"
                && let Some(place) = row
                    .try_get::<Option<&str>, _>("venue")?
                    .filter(|s| location(s))
            {
                item["venue"] = json!(place);
            }
            package["run"] = item;
            text(&row, "template_id")?.to_owned()
        }
        _ => return Err(BAD),
    };
    let course = wire_read_dao::export_course(&mut *db, &key, &company, run.is_some())
        .await?
        .ok_or(DENIED)?;
    let rows =
        crate::invoice_repository::projection_dao::library_export_topics_for_template_id(&key)
            .record_all::<(String, String, String)>(db)
            .await?;
    if rows.len() > 50 {
        return Err(ReadError::TooLarge);
    }
    let topics: Vec<_> = rows
        .into_iter()
        .map(|(kind, de, en)| json!({"kind":kind,"label_de":de,"label_en":en}))
        .collect();
    package["organisation_name"] = json!(text(&course, "name")?);
    package["course"] = json!({"title":text(&course,"title")?,"description":text(&course,"description")?,
    "syllabus":text(&course,"syllabus")?,"prerequisites":text(&course,"prerequisites")?,
    "exam_required":flag(&course,"exam_required")?,"topics":topics});
    Ok(package)
}

async fn templates(db: &mut PgConnection, rows: Vec<PgRow>) -> Result<Vec<Value>> {
    let mut list = Vec::with_capacity(rows.len());
    let mut ids = Vec::new();
    for row in rows {
        let key = text(&row, "id")?;
        ids.push(key.to_owned());
        let mut item = json!({"id":key,"exam_required":flag(&row,"exam_required")?,
 "archived_at":row.try_get::<Option<&str>,_>("archived_at")?.map(instant).transpose()?,"course_template_topics":[]});
        for k in [
            "title",
            "description",
            "syllabus",
            "prerequisites",
            "owner_organisation_id",
            "building_block_id",
            "building_block_source_id",
        ] {
            item[k] = json!(row.try_get::<Option<&str>, _>(k)?);
        }
        list.push(item);
    }
    if !ids.is_empty() {
        let topics =
            crate::invoice_repository::projection_dao::library_topics_for_many_template_id(&ids)
                .record_all::<(String, String)>(db)
                .await?;
        if topics.len() > 10000 {
            return Err(ReadError::TooLarge);
        }
        for (parent, topic) in topics {
            let pos = ids.binary_search(&parent).map_err(|_| INVALID)?;
            list[pos]["course_template_topics"]
                .as_array_mut()
                .ok_or(INVALID)?
                .push(json!({"topic_id":topic}));
        }
    }
    Ok(list)
}
