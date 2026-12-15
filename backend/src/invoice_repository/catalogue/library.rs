//! Course library. Fetch child records once per bounded parent page.
use super::super::records::instant;
use super::*;
mod runs;

#[derive(Deserialize)]
#[serde(tag = "p_lookup", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Query {
    Runs(runs::Page),
    Export {
        company: String,
        run: Option<String>,
        template: Option<String>,
    },
    Codes {
        after: Option<String>,
    },
    Block {
        block: String,
    },
    Reference {
        template: String,
    },
    Templates {
        company: Option<String>,
        after: Option<String>,
    },
    Linked {
        template: String,
        before_at: Option<String>,
        before_id: Option<String>,
    },
}

pub(super) async fn read(db: &mut PgConnection, q: Query) -> Result<Value> {
    let mut list = Vec::new();
    match q {
        Query::Runs(page) => return runs::page(db, page).await,
        Query::Export {
            company,
            run,
            template,
        } => return export(db, &company, run.as_deref(), template.as_deref()).await,
        Query::Codes { after } => {
            let codes = sqlx::query_as::<_, (String, String)>(
                "select id::text,code from private.library_blocks b
 where ($1::text is null or b.id>$1::text::uuid) order by b.id limit 250",
            )
            .bind(after.as_deref().map(id).transpose()?)
            .fetch_all(db)
            .await?;
            list.extend(
                codes
                    .into_iter()
                    .map(|(id, code)| json!({"id":id,"code":code})),
            );
        }
        Query::Block { block } => {
            let key = id(&block)?;
            let Some(row)=sqlx::query("select code,duration_days,duration_hours::float8,notes from private.library_blocks where id=$1::text::uuid")
 .bind(&key).fetch_optional(&mut *db).await? else{return Ok(Value::Null)};
            let sources=sqlx::query("select s.id::text,file_name,sha256,page_count,content_pages,created_on::text,revision_on::text,is_primary
 from private.library_sources s where building_block_id=$1::text::uuid order by is_primary desc,s.revision_on desc,s.id limit 501")
 .bind(&key).fetch_all(db).await?;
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
            let pair = sqlx::query_as::<_, (Option<String>, Option<String>)>(
                "select building_block_id::text,building_block_source_id::text
 from private.library_templates where id=$1::text::uuid",
            )
            .bind(id(&template)?)
            .fetch_optional(db)
            .await?;
            return Ok(pair.map_or(Value::Null,|(block,source)|json!({"building_block_id":block,"building_block_source_id":source})));
        }
        Query::Templates { company, after } => {
            let rows=sqlx::query("select t.id::text,title,description,syllabus,prerequisites,exam_required,archived_at::text,
 owner_organisation_id::text,building_block_id::text,building_block_source_id::text from private.library_templates t
 where ($1::text is null or t.id>$1::text::uuid) and ($2::text is null or owner_organisation_id=$2::text::uuid)
 order by t.id limit 50").bind(after.as_deref().map(id).transpose()?).bind(company.as_deref().map(id).transpose()?).fetch_all(&mut *db).await?;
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
            let runs=sqlx::query("select r.id::text,r.created_at::text,r.time_zone
 from private.library_linked_runs r
 where r.template_id=$1::text::uuid and ($2::text is null or r.created_at<$2::text::timestamptz or
 (r.created_at=$2::text::timestamptz and r.id>$3::text::uuid)) order by r.created_at desc,r.id limit 250")
 .bind(id(&template)?).bind(before_at).bind(before_id.as_deref().map(id).transpose()?).fetch_all(&mut *db).await?;
            let ids = runs
                .iter()
                .map(|r| text(r, "id"))
                .collect::<Result<Vec<_>>>()?;
            let first=crate::invoice_repository::period::earliest(db,
                "select course_run_id::text as claim_id,starts_at::text from private.library_linked_sessions where course_run_id=any($1::text[]::uuid[])",ids).await?;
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
            let row=sqlx::query("select template_id::text,time_zone,delivery_type::text,teaching_language::text,venue,required
 from private.library_export_runs where id=$1::text::uuid and organisation_id=$2::text::uuid")
             .bind(&run).bind(&company).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
            let slots = sqlx::query_as::<_, (String, String)>(
                "select s.starts_at::text,s.ends_at::text from private.library_export_sessions s
 where course_run_id=$1::text::uuid order by s.starts_at,s.ends_at limit 61",
            )
            .bind(&run)
            .fetch_all(&mut *db)
            .await?;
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
    let course=sqlx::query("select c.name,t.title,t.description,t.syllabus,t.prerequisites,t.exam_required from private.library_templates t
 join private.framework_companies c on c.listed and c.id=$2::text::uuid
 where t.id=$1::text::uuid and (t.owner_organisation_id=c.id or ($3 and t.owner_organisation_id is null))")
     .bind(&key).bind(&company).bind(run.is_some()).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let rows = sqlx::query_as::<_, (String, String, String)>(
        "select kind::text,label_de,label_en from private.library_export_topics
 where template_id=$1::text::uuid order by kind,label_de,label_en limit 51",
    )
    .bind(key)
    .fetch_all(db)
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
        let topics = sqlx::query_as::<_, (String, String)>(
            "select template_id::text,topic_id::text from private.library_topics
 where template_id=any($1::text[]::uuid[]) order by template_id,topic_id limit 10001",
        )
        .bind(&ids)
        .fetch_all(db)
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
