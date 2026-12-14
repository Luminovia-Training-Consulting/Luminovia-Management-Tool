//! Course library. Fetch child records once per bounded parent page.
use super::super::records::instant;
use super::*;
use std::collections::HashMap;

#[derive(Deserialize)]
#[serde(tag = "p_lookup", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Query {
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
            let runs=sqlx::query("select r.id::text,r.created_at::text,time_zone from private.library_linked_runs r
 where template_id=$1::text::uuid and ($2::text is null or r.created_at<$2::text::timestamptz or
 (r.created_at=$2::text::timestamptz and r.id>$3::text::uuid)) order by r.created_at desc,r.id limit 250")
 .bind(id(&template)?).bind(before_at).bind(before_id.as_deref().map(id).transpose()?).fetch_all(&mut *db).await?;
            let mut positions = HashMap::new();
            for r in runs {
                let key = text(&r, "id")?;
                positions.insert(key.to_owned(), list.len());
                list.push(json!({"id":key,"created_at":instant(text(&r,"created_at")?)?,"time_zone":text(&r,"time_zone")?,"course_sessions":[]}));
            }
            if !positions.is_empty() {
                let rows=sqlx::query_as::<_,(String,String)>("select course_run_id::text,starts_at::text from private.library_linked_sessions s
 where course_run_id=any($1::text[]::uuid[]) order by course_run_id,s.starts_at limit 50001")
 .bind(positions.keys().cloned().collect::<Vec<_>>()).fetch_all(db).await?;
                if rows.len() > 50000 {
                    return Err(ReadError::TooLarge);
                }
                for (key, at) in rows {
                    if let Some(pos) = positions.remove(&key) {
                        list[pos]["course_sessions"] = json!([{"starts_at":instant(&at)?}]);
                    }
                }
            }
        }
    }
    Ok(Value::Array(list))
}
