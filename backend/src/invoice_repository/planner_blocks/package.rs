use super::*;
use sha2::{Digest, Sha256};
use validation::Times;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Preview {
    p_organisation_id: String,
    p_package: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Import {
    p_organisation_id: String,
    p_package: Value,
    p_review_token: String,
}

fn normal(title: &str) -> String {
    title
        .trim_matches(' ')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
#[derive(Default)]
struct Matches {
    count: usize,
    titles: HashSet<String>,
}

// Keep only the schedules under review. Multiple jobs with identical sessions
// are distinct candidates, even when their titles also match.
fn record(index: &mut HashMap<&Times, Matches>, times: &Times, first: &PgRow) -> Result<()> {
    if let Some(matches) = index.get_mut(times) {
        matches.count += 1;
        matches.titles.insert(normal(first.try_get("title")?));
        if let Some(title) = first.try_get::<Option<&str>, _>("job_title")? {
            matches.titles.insert(normal(title));
        }
    }
    Ok(())
}

async fn candidates(
    db: &mut PgConnection,
    org: &str,
    index: &mut HashMap<&Times, Matches>,
) -> Result<()> {
    if index.is_empty() {
        return Ok(());
    }
    // Never prefilter individual slots by time. Dropping extra sessions would
    // turn a partial overlap into a false duplicate. Group by the whole job.
    let mut stream = sqlx::query(
        "select run_id::text,job_id::text,title,job_title,starts_at::text,ends_at::text
         from private.block_native n where organisation_id=$1::text::uuid
         order by n.run_id,n.job_id,n.starts_at,n.ends_at limit $2",
    )
    .bind(org)
    .bind(super::super::MAX_PAYMENTS as i64 + 1)
    .fetch(db);
    let mut first: Option<PgRow> = None;
    let mut slots = Times::new();
    let mut seen = 0;
    while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
        let row = row?;
        seen += 1;
        if seen > super::super::MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        if let Some(head) = &first {
            if head.try_get::<&str, _>("run_id")? != row.try_get::<&str, _>("run_id")?
                || head.try_get::<Option<&str>, _>("job_id")?
                    != row.try_get::<Option<&str>, _>("job_id")?
            {
                record(index, &slots, head)?;
                slots.clear();
                first = None;
            }
        }
        slots.push((
            stamp(row.try_get("starts_at")?)?,
            stamp(row.try_get("ends_at")?)?,
        ));
        first.get_or_insert(row);
    }
    if let Some(head) = first {
        record(index, &slots, &head)?;
    }
    Ok(())
}

async fn inspect(
    db: &mut PgConnection,
    org: &str,
    p: &Value,
    times: &HashMap<String, Times>,
) -> Result<Value> {
    let source = text(p, "source_key")?;
    let mut prior = HashMap::new();
    let mut internal = HashMap::new();
    let ids = times.keys().collect::<Vec<_>>();
    let imports = bounded(sqlx::query(
        "select external_id,job_id::text,source::text from private.block_originals
         where organisation_id=$1::text::uuid and source_key=$2 and external_id=any($3::text[]) limit 50001",
    ).bind(org).bind(source).bind(ids).fetch_all(&mut *db).await?)?;
    for row in imports {
        prior.insert(
            row.try_get::<String, _>(0)?,
            (row.try_get::<String, _>(1)?, decode(row.try_get(2)?)?),
        );
    }
    let planning_ids = array(p, "internal_schedule")?
        .iter()
        .map(|r| text(r, "external_id"))
        .collect::<Result<Vec<_>>>()?;
    if !planning_ids.is_empty() {
        let previous = bounded(sqlx::query(
            "select external_id,source::text from private.block_schedule
             where organisation_id=$1::text::uuid and source_key=$2 and external_id=any($3::text[]) limit 50001",
        ).bind(org).bind(source).bind(planning_ids).fetch_all(&mut *db).await?)?;
        for row in previous {
            internal.insert(row.try_get::<String, _>(0)?, decode(row.try_get(1)?)?);
        }
    }
    let mut native = HashMap::new();
    for (key, slots) in times {
        if !prior.contains_key(key) {
            native.entry(slots).or_default();
        }
    }
    candidates(db, org, &mut native).await?;
    let mut blocks = BTreeMap::new();
    for item in array(p, "jobs")? {
        let key = text(item, "external_id")?;
        let slots = times.get(key).ok_or(INVALID)?;
        let mut count = 0;
        let mut warning = None;
        let mut fields = BTreeSet::new();
        let old = prior.get(key);
        let decision = if let Some((_, previous)) = old {
            if previous == item {
                "unchanged"
            } else {
                for key in item
                    .as_object()
                    .ok_or(BAD)?
                    .keys()
                    .chain(previous.as_object().ok_or(INVALID)?.keys())
                {
                    if item.get(key) != previous.get(key) {
                        fields.insert(key);
                    }
                }
                "changed"
            }
        } else {
            let title = normal(text(item, "title")?);
            let matches = native.get(slots).ok_or(INVALID)?;
            count = matches.count;
            if matches.titles.contains(&title) {
                warning = Some("existing_title_and_sessions");
                "review_existing"
            } else {
                if count > 0 {
                    warning = Some("parallel_candidates")
                }
                "new"
            }
        };
        blocks.insert(key,json!({"external_id":key,"job_id":old.map(|(job,_)|job),"decision":decision,"candidate_count":count,"review_warning":warning,"session_count":slots.len(),"provisional":item["provisional"],"changed_fields":fields}));
    }
    let mut planning = BTreeMap::new();
    for item in array(p, "internal_schedule")? {
        let key = text(item, "external_id")?;
        let decision = match internal.get(key) {
            None => "new",
            Some(x) if x == item => "unchanged",
            Some(_) => "changed",
        };
        planning.insert(key, json!({"external_id":key,"decision":decision}));
    }
    let blocks = blocks.into_values().collect::<Vec<_>>();
    let planning = planning.into_values().collect::<Vec<_>>();
    let token = format!(
        "{:x}",
        Sha256::digest(canonical(&json!([org, p, blocks, planning])).as_bytes())
    );
    Ok(
        json!({"review_token":token,"blocks":blocks,"internal_rows":planning.len(),"internal_changes":planning}),
    )
}
pub(super) async fn preview(db: &mut PgConnection, p: Preview) -> Result<Value> {
    manager(db).await?;
    let org = id(&p.p_organisation_id)?;
    sqlx::query("select id from private.block_companies where id=$1::text::uuid")
        .bind(&org)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    let times = validation::package(&p.p_package)?;
    inspect(db, &org, &p.p_package, &times).await
}
pub(super) async fn import(db: &mut PgConnection, p: Import) -> Result<Value> {
    manager(db).await?;
    if !validation::digest(&p.p_review_token) {
        return Err(BAD);
    }
    let org = id(&p.p_organisation_id)?;
    target(db, &org).await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('training-block-import:'||$1,0))")
        .bind(&org)
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.block_load_company where id=$1::text::uuid for share")
        .bind(&org)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    let package = &p.p_package;
    let times = validation::package(package)?;
    let preview = inspect(db, &org, package, &times).await?;
    let decisions = array(&preview, "blocks")?;
    if preview["review_token"] != p.p_review_token
        && (decisions
            .iter()
            .any(|b| matches!(b["decision"].as_str(), Some("new" | "changed")))
            || array(&preview, "internal_changes")?
                .iter()
                .any(|r| r["decision"] != "unchanged"))
    {
        return Err(STALE);
    }
    let mut imported = 0;
    let new_ids = decisions
        .iter()
        .filter(|b| b["decision"] == "new")
        .map(|b| text(b, "external_id"))
        .collect::<Result<HashSet<_>>>()?;
    for item in array(package, "jobs")? {
        if new_ids.contains(text(item, "external_id")?) {
            insert(
                db,
                &org,
                package,
                item,
                times.get(text(item, "external_id")?).ok_or(INVALID)?,
            )
            .await?;
            imported += 1;
        }
    }
    let plans = array(package, "internal_schedule")?;
    if !plans.is_empty() {
        let keys = plans
            .iter()
            .map(|r| text(r, "external_id"))
            .collect::<Result<Vec<_>>>()?;
        let content = plans.iter().map(Value::to_string).collect::<Vec<_>>();
        sqlx::query("insert into private.block_load_schedule(organisation_id,source_key,external_id,source_version,source) select $1::text::uuid,$2,x.key,$3,x.row_data::jsonb from unnest($4::text[],$5::text[]) x(key,row_data) on conflict(organisation_id,source_key,external_id) do nothing")
 .bind(&org).bind(text(package,"source_key")?).bind(text(package,"source_version")?).bind(keys).bind(content).execute(&mut *db).await?;
    }
    let mut result = inspect(db, &org, package, &times).await?;
    result["imported"] = json!(imported);
    Ok(result)
}
async fn insert(
    db: &mut PgConnection,
    org: &str,
    p: &Value,
    item: &Value,
    times: &Times,
) -> Result<()> {
    let title = text(item, "title")?.trim_matches(' ');
    let template: String = sqlx::query_scalar(
        crate::invoice_repository::business_activity::CREATED_BLOCK_LOAD_TEMPLATES,
    )
    .bind(title)
    .bind(org)
    .fetch_one(&mut *db)
    .await?;
    let origin = crate::invoice_repository::job_effects::origin(db, None).await?;
    let run: String = sqlx::query_scalar(
        crate::invoice_repository::taxonomy::arm(
            db,
            crate::invoice_repository::business_activity::REVIEWED_CREATED_BLOCK_LOAD_RUNS,
        )
        .await?,
    )
    .bind(template)
    .bind(org)
    .bind(origin)
    .fetch_one(&mut *db)
    .await?;
    crate::invoice_repository::taxonomy::owners(db, &[&run]).await?;
    crate::invoice_repository::job_effects::inserted(db).await?;

    let starts = times.iter().map(|s| utc(s.0)).collect::<Vec<_>>();
    let ends = times.iter().map(|s| utc(s.1)).collect::<Vec<_>>();
    sqlx::query(crate::invoice_repository::business_activity::CREATED_BLOCK_LOAD_TIMES)
        .bind(&run)
        .bind(starts)
        .bind(ends)
        .execute(&mut *db)
        .await?;
    let key: String =
        sqlx::query_scalar(crate::invoice_repository::business_activity::CREATED_BLOCK_LOAD_JOBS)
            .bind(&run)
            .bind(title)
            .fetch_one(&mut *db)
            .await?;
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_CREATED_BLOCK_LOAD_SLOTS)
        .bind(&key)
        .bind(&run)
        .execute(&mut *db)
        .await?;
    sqlx::query("insert into private.block_load_imports(job_id,course_run_id,organisation_id,source_key,source_version,external_id,module_key,source,provisional) values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4,$5,$6,$7,$8::text::jsonb,$9)")
 .bind(&key).bind(&run).bind(org).bind(text(p,"source_key")?).bind(text(p,"source_version")?).bind(text(item,"external_id")?).bind(text(item,"module_key")?).bind(item.to_string()).bind(item["provisional"].as_bool().ok_or(BAD)?).execute(&mut *db).await?;
    audit(
        db,
        &key,
        "imported",
        json!({"source_version":p["source_version"]}),
    )
    .await
}
