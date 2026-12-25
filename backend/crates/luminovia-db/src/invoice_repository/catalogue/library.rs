//! Course library. Fetch child records once per bounded parent page.
use super::super::records::{instant, parse_rfc3339};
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
            let (row, mut sources) = wire_read_dao::block_with_sources(&mut *db, &key).await?;
            let Some(row) = row else {
                return Ok(Value::Null);
            };
            if sources.len() > 500 {
                return Err(ReadError::TooLarge);
            }
            sources.sort_by(|a, b| {
                b.is_primary
                    .cmp(&a.is_primary)
                    .then_with(|| match (&a.revision_on, &b.revision_on) {
                        (None, None) => std::cmp::Ordering::Equal,
                        (None, Some(_)) => std::cmp::Ordering::Less,
                        (Some(_), None) => std::cmp::Ordering::Greater,
                        (Some(x), Some(y)) => y.cmp(x),
                    })
                    .then_with(|| a.id.cmp(&b.id))
            });
            for s in sources {
                list.push(json!({"id":s.id,"file_name":s.file_name,"sha256":s.sha256,
 "page_count":s.page_count,"content_pages":s.content_pages,
 "created_on":s.created_on,"revision_on":s.revision_on,
 "is_primary":s.is_primary}));
            }
            return Ok(
                json!({"id":key,"code":row.code,"duration_days":row.duration_days,
 "duration_hours":row.duration_hours,"notes":row.notes,"building_block_sources":list}),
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
            let (rows, topics) =
                wire_read_dao::templates_with_topics(db, after.as_deref(), company.as_deref())
                    .await?;
            return Ok(Value::Array(templates(rows, topics)?));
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
                parse_rfc3339(at).ok_or(BAD)?;
            }
            let template = id(&template)?;
            let before_id = before_id.as_deref().map(id).transpose()?;
            let (raw_runs, start_rows) = wire_read_dao::linked_with_starts(
                db,
                &template,
                before_at.as_deref(),
                before_id.as_deref(),
            )
            .await?;
            let mut runs = Vec::with_capacity(raw_runs.len());
            for r in raw_runs {
                let at = crate::invoice_repository::period::stamp(&r.created_at)?;
                runs.push((at, r));
            }
            runs.sort_by(|(at_a, a), (at_b, b)| at_b.cmp(at_a).then_with(|| a.id.cmp(&b.id)));
            let mut first = std::collections::HashMap::<String, jiff::Timestamp>::new();
            for (run_id, raw_start) in start_rows {
                let Some(raw) = raw_start else {
                    continue;
                };
                let start = crate::invoice_repository::period::stamp(&raw)?;
                if let Some(existing) = first.get_mut(&run_id) {
                    *existing = (*existing).min(start);
                } else {
                    if first.len() == crate::invoice_repository::MAX_PAYMENTS {
                        return Err(ReadError::TooLarge);
                    }
                    first.insert(run_id, start);
                }
            }
            for (_, r) in runs {
                let sessions: Vec<_> = first
                    .get(&r.id)
                    .map(|at| json!({"starts_at":crate::invoice_repository::period::utc(*at)}))
                    .into_iter()
                    .collect();
                list.push(json!({"id":r.id,"created_at":instant(&r.created_at)?,"time_zone":r.time_zone,"course_sessions":sessions}));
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
            let (row, raw_slots) =
                wire_read_dao::export_run_with_slots(&mut *db, &run, &company).await?;
            let row = row.ok_or(DENIED)?;
            if raw_slots.len() > 60 {
                return Err(ReadError::TooLarge);
            }
            let mut slots = Vec::with_capacity(raw_slots.len());
            for (start, end) in raw_slots {
                let s_ts = crate::invoice_repository::period::stamp(&start)?;
                let e_ts = crate::invoice_repository::period::stamp(&end)?;
                slots.push((s_ts, e_ts, start, end));
            }
            slots.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let mut sessions = Vec::with_capacity(slots.len());
            for (_, _, start, end) in slots {
                sessions.push(json!({"starts_at":instant(&start)?,"ends_at":instant(&end)?}));
            }
            let delivery = row.delivery_type;
            let mut item = json!({"delivery_type":delivery,"time_zone":row.time_zone,
              "teaching_language":row.teaching_language,"sessions":sessions});
            if let Some(required) = row.required {
                item["exam_required"] = json!(required);
            }
            if delivery == "onsite"
                && let Some(place) = row.venue.as_deref().filter(|s| location(s))
            {
                item["venue"] = json!(place);
            }
            package["run"] = item;
            row.template_id
        }
        _ => return Err(BAD),
    };
    let (course, mut rows) =
        wire_read_dao::export_course_with_topics(&mut *db, &key, &company, run.is_some()).await?;
    let course = course.ok_or(DENIED)?;
    if rows.len() > 50 {
        return Err(ReadError::TooLarge);
    }
    rows.sort();
    let topics: Vec<_> = rows
        .into_iter()
        .map(|(kind, de, en)| json!({"kind":kind,"label_de":de,"label_en":en}))
        .collect();
    package["organisation_name"] = json!(course.name);
    package["course"] = json!({"title":course.title,"description":course.description,
    "syllabus":course.syllabus,"prerequisites":course.prerequisites,
    "exam_required":course.exam_required,"topics":topics});
    Ok(package)
}

fn templates(
    mut rows: Vec<wire_read_dao::TemplateRow>,
    mut topics: Vec<(String, String)>,
) -> Result<Vec<Value>> {
    if topics.len() > 10000 {
        return Err(ReadError::TooLarge);
    }
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    topics.sort();
    let mut list = Vec::with_capacity(rows.len());
    let mut ids = Vec::with_capacity(rows.len());
    for row in rows {
        ids.push(row.id.clone());
        let item = json!({
            "id": row.id,
            "exam_required": row.exam_required,
            "archived_at": row.archived_at.as_deref().map(instant).transpose()?,
            "course_template_topics": [],
            "title": row.title,
            "description": row.description,
            "syllabus": row.syllabus,
            "prerequisites": row.prerequisites,
            "owner_organisation_id": row.owner_organisation_id,
            "building_block_id": row.building_block_id,
            "building_block_source_id": row.building_block_source_id,
        });
        list.push(item);
    }
    if !ids.is_empty() {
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
