use super::*;

pub(super) async fn read(db: &mut PgConnection, p: Run) -> Result<Value> {
    let a = access(db, &p.p_run_id).await?;
    let last:Option<(i32,String,String)>=sqlx::query_as("select version,content::text,published_at::text from private.materials_revisions order by version desc limit 1")
 .fetch_optional(&mut *db).await?;
    let mut content = json!({"modules":[]});
    let mut at = None;
    let mut version = 0;
    if let Some((n, text, date)) = last {
        version = n;
        content = decode(&text)?;
        at = Some(instant(&date)?);
    }
    let mut result = json!({"can_edit":a.staff,"published_version":version,"published_at":at,
 "draft_version":0,"draft_base_version":0,"draft_content":null,"versions":[]});
    if a.staff {
        let versions:Vec<(i32,String,i32)>=sqlx::query_as("select version,published_at::text,jsonb_array_length(content->'modules') from private.materials_revisions order by version desc limit $1")
 .bind(LIMIT).fetch_all(&mut *db).await?;
        let mut history = Vec::new();
        for (number, date, count) in bounded(versions)? {
            history.push(
                json!({"version":number,"published_at":instant(&date)?,"module_count":count}),
            );
        }
        result["versions"] = Value::Array(history);
        result["draft_base_version"] = json!(version);
        result["review"] = Value::Null;
        let draft = sqlx::query(
            "select version,base_version,content::text,state,publish_at::text from private.materials_draft"
        ).fetch_optional(db).await?;
        if let Some(row) = draft {
            result["draft_version"] = json!(row.try_get::<i32, _>("version")?);
            result["draft_base_version"] = json!(row.try_get::<i32, _>("base_version")?);
            result["draft_content"] = decode(row.try_get("content")?)?;
            if let Some(state) = row
                .try_get::<Option<&str>, _>("state")?
                .filter(|s| *s != "cancelled")
            {
                let date = row
                    .try_get::<Option<&str>, _>("publish_at")?
                    .map(instant)
                    .transpose()?;
                result["review"] = json!({"state":state,"publish_at":date});
            }
        }
    } else {
        let ids: Vec<String> = sqlx::query_scalar(
            "select id::text from private.materials_resources where run_id=$1::text::uuid limit $2",
        )
        .bind(&a.run)
        .bind(LIMIT)
        .fetch_all(db)
        .await?;
        let available: BTreeSet<_> = bounded(ids)?.into_iter().collect();
        let modules = content["modules"].as_array_mut().ok_or(INVALID)?;
        modules.retain(|m| m["archived"] != true);
        for m in modules {
            m.as_object_mut().ok_or(INVALID)?.remove("archived");
            let lessons = m["lessons"].as_array_mut().ok_or(INVALID)?;
            lessons.retain(|l| l["archived"] != true);
            for lesson in lessons {
                lesson.as_object_mut().ok_or(INVALID)?.remove("archived");
                if let Some(refs) = lesson.get_mut("material_ids") {
                    refs.as_array_mut()
                        .ok_or(INVALID)?
                        .retain(|r| r.as_str().is_some_and(|id| available.contains(id)));
                }
            }
        }
    }
    result["published_content"] = content;
    Ok(result)
}
