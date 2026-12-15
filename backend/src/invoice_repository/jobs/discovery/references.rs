use super::*;
use crate::invoice_repository::contracts::coverage;
use std::collections::HashSet;
mod confirmation;
pub(in crate::invoice_repository::jobs) use confirmation::{
    Confirmation, accepted_fee, confirmation,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Titles {
    p_job_ids: Vec<String>,
}
pub(in crate::invoice_repository::jobs) async fn titles(
    db: &mut PgConnection,
    p: Titles,
) -> Result<Value> {
    if p.p_job_ids.len() > 1000 {
        return Err(BAD);
    }
    let keys = p
        .p_job_ids
        .iter()
        .map(|k| id(k))
        .collect::<Result<Vec<_>>>()?;
    let rows=sqlx::query_as::<_,(String,String)>("select id::text,title from private.discovery_titles where id=any($1::text[]::uuid[]) order by id").bind(keys).fetch_all(db).await?;
    Ok(Value::Array(
        rows.into_iter()
            .map(|(id, title)| json!({"id":id,"title":title}))
            .collect(),
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Source {
    p_job_id: String,
    p_source_id: String,
}

// The current job, not a catalog identifier supplied by a caller, establishes
// the link. Return no storage URL or permissions to the download adapter.
pub(in crate::invoice_repository::jobs) async fn source(
    db: &mut PgConnection,
    p: Source,
) -> Result<Value> {
    let row = sqlx::query(
        "select file_name,sha256,assigned,manager,teacher,courses,client
        from private.discovery_job_files where job_id=$1::text::uuid and source_id=$2::text::uuid",
    )
    .bind(id(&p.p_job_id)?)
    .bind(id(&p.p_source_id)?)
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    if !(row.try_get::<bool, _>("manager")? || row.try_get::<bool, _>("assigned")?)
        || !(row.try_get::<bool, _>("courses")?
            || (row.try_get::<bool, _>("teacher")? && !row.try_get::<bool, _>("client")?))
    {
        return Err(DENIED);
    }
    let digest = row.try_get::<&str, _>("sha256")?;
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(DENIED);
    }
    Ok(json!({
        "file_name":row.try_get::<&str,_>("file_name")?,
        "sha256":digest,
        "max_bytes":10 * 1024 * 1024
    }))
}

pub(in crate::invoice_repository::jobs) async fn block(
    db: &mut PgConnection,
    p: Job,
) -> Result<Value> {
    let row=sqlx::query("select template_id::text,building_block_id::text,building_block_source_id::text from private.discovery_sources where id=$1::text::uuid")
 .bind(id(&p.p_job_id)?).fetch_optional(db).await?.ok_or(DENIED)?;
    let Some(block) = row.try_get::<Option<&str>, _>(1)? else {
        return Ok(Value::Null);
    };
    Ok(
        json!({"template_id":row.try_get::<&str,_>(0)?,"building_block_id":block,"source_id":row.try_get::<Option<&str>,_>(2)?}),
    )
}
pub(in crate::invoice_repository::jobs) async fn offers(
    db: &mut PgConnection,
    _: Empty,
) -> Result<Value> {
    let actor = Viewer::load(db, true).await?;
    let mut out = vec![];
    for (key, mut j) in load(db, None, false, false).await? {
        j.quote(&actor)?;
        let Value::Object(mut object) = j.render(false, Value::Null)? else {
            return Err(INVALID);
        };
        for field in [
            "customer_hidden",
            "delivery_summary",
            "customer_reveal_at",
            "confirmed_count",
            "open_positions",
        ] {
            object.remove(field);
        }
        object.insert(
            "lifecycle_version".into(),
            json!(j.job.try_get::<i32, _>("lifecycle_version")?),
        );
        if j.flag("company_internal")? && j.optional("pricing_mode")? != Some("role_split") {
            for field in ["amount", "total_amount"] {
                object.insert(field.to_owned(), money(cents(j.text(field)?)?.into())?);
            }
        }
        if j.flag("released")? {
            for field in ["course_run_id", "created_by"] {
                object.insert(field.to_owned(), json!(j.optional(field)?));
            }
            for (slot, row) in object
                .get_mut("job_sessions")
                .and_then(Value::as_array_mut)
                .ok_or(INVALID)?
                .iter_mut()
                .zip(&j.slots)
            {
                slot["course_session_id"] =
                    json!(row.try_get::<Option<&str>, _>("course_session_id")?);
            }
        }
        out.push((
            std::cmp::Reverse(stamp(j.text("created_at")?)?),
            key,
            Value::Object(object),
        ));
    }
    out.sort_unstable_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    Ok(Value::Array(out.into_iter().map(|p| p.2).collect()))
}

pub(in crate::invoice_repository::jobs) async fn recommended(
    db: &mut PgConnection,
    _: Empty,
) -> Result<Value> {
    let actor = Viewer::load(db, true).await?;
    if !actor.row.try_get::<bool, _>("teacher")? {
        return Ok(json!([]));
    }
    let busy = ranking::occupied(db).await?;
    let contracts=bounded(sqlx::query("select id::text,parent_contract_id::text,effective_from::text,expires_at::text,status,revoked_at is not null as revoked from private.discovery_contracts order by version desc limit $1").bind(LIMIT).fetch_all(&mut *db).await?)?;
    let mut entries = HashMap::new();
    for (key, j) in load(db, None, true, true).await? {
        if !j.open(actor.now)? || ranking::conflicts(&busy, &j.times) {
            continue;
        }
        let end = j.times.iter().map(|s| s.1).max().ok_or(INVALID)?;
        if j.flag("requires_contract")?
            && coverage(
                &contracts,
                j.times[0].0.as_microsecond(),
                end.as_microsecond(),
            )?
            .is_none()
        {
            continue;
        }
        entries.insert(key, j);
    }
    let matching = dashboard::recommendations(db, &entries, false).await?;
    if matching.is_empty() {
        return Ok(json!([]));
    }
    let mut topic_favs = HashSet::new();
    let mut company_favs = HashSet::new();
    for (kind, key) in bounded(
        sqlx::query_as::<_, (String, String)>(
            "select kind,resource_id::text from private.discovery_favourites limit $1",
        )
        .bind(LIMIT)
        .fetch_all(&mut *db)
        .await?,
    )? {
        if kind == "topic" {
            topic_favs.insert(key);
        } else {
            company_favs.insert(key);
        }
    }
    let topics: HashSet<_> = bounded(
        sqlx::query_scalar::<_, String>(
            "select topic_id::text from private.notice_credentials limit $1",
        )
        .bind(LIMIT)
        .fetch_all(&mut *db)
        .await?,
    )?
    .into_iter()
    .collect();
    let mut out = vec![];
    let companies:HashMap<_,_>=bounded(sqlx::query_as::<_,(String,String)>("select id::text,organisation_id::text from private.dispatch_scope where released and visible and organisation_id is not null and id=any($1::text[]::uuid[]) limit $2").bind(matching.iter().collect::<Vec<_>>()).bind(LIMIT).fetch_all(db).await?)?.into_iter().collect();
    for key in matching {
        let j = entries.remove(&key).ok_or(INVALID)?;
        let matches = j.subjects.iter().filter(|s| topics.contains(&s.id)).count();
        let topic = j.subjects.iter().any(|s| topic_favs.contains(&s.id));
        let customer = companies
            .get(&key)
            .is_some_and(|k| company_favs.contains(k));
        let score = matches + 2 * usize::from(topic) + 2 * usize::from(customer);
        let first = j.times[0].0;
        let item = json!({"id":key,"title":j.text("title")?,"customer":j.optional("customer_name")?.unwrap_or_default(),"starts_at":utc(first),"time_zone":j.text("time_zone")?,
 "topic_matches":matches,"favourite_topic":topic,"favourite_customer":customer});
        out.push((std::cmp::Reverse(score), first, key, item));
    }
    out.sort_unstable_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    Ok(Value::Array(
        out.into_iter().take(20).map(|p| p.3).collect(),
    ))
}
