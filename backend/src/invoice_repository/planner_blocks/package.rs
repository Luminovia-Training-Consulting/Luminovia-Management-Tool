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
struct Native {
    title: String,
    job_title: Option<String>,
    times: Times,
}
async fn candidates(db: &mut PgConnection, org: &str) -> Result<Vec<Native>> {
    let mut map = BTreeMap::new();
    for row in rows(db,"select run_id::text,job_id::text,title,job_title,starts_at::text,ends_at::text from private.block_native where organisation_id=$1::text::uuid order by starts_at,ends_at limit 50001",org).await?{
 let key:(String,Option<String>)=(row.try_get(0)?,row.try_get(1)?);
 let candidate=map.entry(key).or_insert(Native{title:normal(row.try_get(2)?),job_title:row.try_get::<Option<&str>,_>(3)?.map(normal),times:Vec::new()});
 candidate.times.push((stamp(row.try_get(4)?)?,stamp(row.try_get(5)?)?));
 }
    Ok(map.into_values().collect())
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
    let imports=bounded(sqlx::query("select external_id,job_id::text,source::text from private.block_originals where organisation_id=$1::text::uuid and source_key=$2 limit 50001").bind(org).bind(source).fetch_all(&mut *db).await?)?;
    for row in imports {
        prior.insert(
            row.try_get::<String, _>(0)?,
            (row.try_get::<String, _>(1)?, decode(row.try_get(2)?)?),
        );
    }
    let previous=bounded(sqlx::query("select external_id,source::text from private.block_schedule where organisation_id=$1::text::uuid and source_key=$2 limit 50001").bind(org).bind(source).fetch_all(&mut *db).await?)?;
    for row in previous {
        internal.insert(row.try_get::<String, _>(0)?, decode(row.try_get(1)?)?);
    }
    let native = candidates(db, org).await?;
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
            let mut same = false;
            for candidate in native.iter().filter(|n| n.times == *slots) {
                count += 1;
                same |= candidate.title == title || candidate.job_title.as_ref() == Some(&title);
            }
            if same {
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
    for item in array(package, "jobs")? {
        if decisions
            .iter()
            .any(|b| b["external_id"] == item["external_id"] && b["decision"] == "new")
        {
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
    let template:String=sqlx::query_scalar("insert into private.block_load_templates(title,owner_organisation_id) values($1,$2::text::uuid) returning id::text")
 .bind(title).bind(org).fetch_one(&mut *db).await?;
    let origin = crate::invoice_repository::job_effects::origin(db, None).await?;
    let run:String=sqlx::query_scalar("insert into private.block_load_runs(template_id,organisation_id,time_zone,creation_origin) values($1::text::uuid,$2::text::uuid,'Europe/Berlin',$3) returning id::text")
 .bind(template).bind(org).bind(origin).fetch_one(&mut *db).await?;
    crate::invoice_repository::job_effects::inserted(db).await?;

    let starts = times.iter().map(|s| utc(s.0)).collect::<Vec<_>>();
    let ends = times.iter().map(|s| utc(s.1)).collect::<Vec<_>>();
    sqlx::query("insert into private.block_load_times(course_run_id,starts_at,ends_at) select $1::text::uuid,x.a::timestamptz,x.b::timestamptz from unnest($2::text[],$3::text[]) x(a,b)").bind(&run).bind(starts).bind(ends).execute(&mut *db).await?;
    let key:String=sqlx::query_scalar("insert into private.block_load_jobs(course_run_id,title,description,customer_name,delivery_type,time_zone,status,amount,total_amount,currency,rate_unit,terms,requires_contract,created_by) values($1::text::uuid,$2,'','Luminovia Management','online','Europe/Berlin','draft',0,0,'EUR','fixed_total','',true,auth.uid()) returning id::text")
 .bind(&run).bind(title).fetch_one(&mut *db).await?;
    sqlx::query("insert into private.block_load_slots(job_id,course_session_id,starts_at,ends_at) select $1::text::uuid,id,starts_at,ends_at from private.block_load_times where course_run_id=$2::text::uuid")
 .bind(&key).bind(&run).execute(&mut *db).await?;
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
