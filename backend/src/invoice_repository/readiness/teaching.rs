use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Preparation {
    p_claim_id: String,
    p_item: String,
    p_done: bool,
    p_expected_version: i32,
}
pub(super) async fn prepare(db: &mut PgConnection, p: Preparation) -> Result<Value> {
    let claim = id(&p.p_claim_id)?;
    let update = match p.p_item.as_str() {
        "materials_ready" => {
            "update private.start_teach_checks set materials_ready=$2,version=$4,updated_at=$5::text::timestamptz
             where claim_id=$1::text::uuid and version=$3
             returning materials_ready,location_ready,contact_ready,version"
        }
        "location_ready" => {
            "update private.start_teach_checks set location_ready=$2,version=$4,updated_at=$5::text::timestamptz
             where claim_id=$1::text::uuid and version=$3
             returning materials_ready,location_ready,contact_ready,version"
        }
        "contact_ready" => {
            "update private.start_teach_checks set contact_ready=$2,version=$4,updated_at=$5::text::timestamptz
             where claim_id=$1::text::uuid and version=$3
             returning materials_ready,location_ready,contact_ready,version"
        }
        _ => return Err(BAD),
    };
    sqlx::query("select id from private.start_teach_claims where id=$1::text::uuid for update")
        .bind(&claim)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("insert into private.start_teach_checks(claim_id) values($1::text::uuid) on conflict do nothing").bind(&claim).execute(&mut *db).await?;
    let version: i32 = sqlx::query_scalar(
        "select version from private.start_teach_checks where claim_id=$1::text::uuid for update",
    )
    .bind(&claim)
    .fetch_one(&mut *db)
    .await?;
    if version != p.p_expected_version {
        return Err(STALE);
    }
    let (m, l, c, v): (bool, bool, bool, i32) = sqlx::query_as(update)
        .bind(claim)
        .bind(p.p_done)
        .bind(version)
        .bind(version.checked_add(1).ok_or(STALE)?).bind(jiff::Timestamp::now().to_string())
        .fetch_optional(db)
        .await?
        .ok_or(STALE)?;
    Ok(json!({"materials_ready":m,"location_ready":l,"contact_ready":c,"version":v}))
}
async fn course_info(db: &mut PgConnection, key: &str) -> Result<(Value, Value, usize, Value)> {
    let tasks: Vec<bool> = bounded(
        sqlx::query_scalar(
            "select done from private.start_preparation where run_id=$1::text::uuid limit 50001",
        )
        .bind(key)
        .fetch_all(&mut *db)
        .await?,
    )?;
    let summary = json!({"done":tasks.iter().filter(|v|**v).count(),"total":tasks.len()});
    let mut materials = Vec::new();
    for r in rows(db,"select id::text,version_id::text,name,sha256,category from private.start_materials where run_id=$1::text::uuid order by created_at,id limit 10",key).await?{
        materials.push(json!({"id":r.try_get::<&str,_>(0)?,"version_id":r.try_get::<&str,_>(1)?,"name":r.try_get::<&str,_>(2)?,"sha256":r.try_get::<&str,_>(3)?,"category":r.try_get::<&str,_>(4)?}));
    }
    let count = if materials.len() == 10 {
        10 + tail(
            db,
            "select 1 from private.start_materials where run_id=$1::text::uuid offset 10",
            key,
        )
        .await?
    } else {
        materials.len()
    };
    Ok((
        summary,
        Value::Array(materials),
        count,
        schedule::contact(db, key).await?,
    ))
}

// The repeatable-read transaction keeps this count aligned with the visible
// page. No names, hashes or other metadata are fetched past the display cap.
async fn tail(db: &mut PgConnection, sql: &'static str, key: &str) -> Result<usize> {
    let mut items = sqlx::query(sql).bind(key).fetch(db);
    let mut n = 0;
    while let Some(row) = std::future::poll_fn(|cx| items.as_mut().poll_next(cx)).await {
        row?;
        n += 1;
    }
    Ok(n)
}
async fn documents(db: &mut PgConnection, job: &str) -> Result<(Value, usize)> {
    let mut files = Vec::new();
    for r in rows(db,"select id::text,name from private.start_job_files where job_id=$1::text::uuid and direct_job=job_id and kind='material' order by created_at,id limit 20",job).await?{
        files.push(json!({"id":r.try_get::<&str,_>(0)?,"name":r.try_get::<&str,_>(1)?}));
    }
    let total = if files.len() == 20 {
        20+tail(db,"select 1 from private.start_job_files where job_id=$1::text::uuid and direct_job=job_id and kind='material' offset 20",job).await?
    } else {
        files.len()
    };
    Ok((Value::Array(files), total))
}
pub(super) async fn day(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let a = actor(db).await?;
    let zone = TimeZone::get(&a.zone).map_err(|_| INVALID)?;
    let day = zone.to_datetime(a.now).date();
    let start = midnight(day, &zone)?;
    let end = midnight(day.tomorrow().map_err(|_| INVALID)?, &zone)?;
    let rows = sqlx::query(
        "select id::text,starts_at::text,ends_at::text,claim_id::text,job_id::text,title,
        time_zone,delivery_type,course_run_id::text,customer_name,location,customer,materials_ready,
        location_ready,contact_ready,version,materials from private.start_teaching s
        where s.starts_at<$2::text::timestamptz and s.ends_at>$1::text::timestamptz
        order by s.starts_at,s.id limit 100",
    )
    .bind(utc(start))
    .bind(utc(end))
    .fetch_all(&mut *db)
    .await?;
    let mut courses = HashMap::new();
    let mut jobs = HashMap::new();
    let mut sessions = Vec::new();
    for raw in rows {
        let mut row = facts::session(&raw)?;
        let key = row["job_id"].as_str().ok_or(INVALID)?;
        if !jobs.contains_key(key) {
            jobs.insert(key.to_string(), documents(db, key).await?);
        }
        let (docs, total) = jobs.get(key).ok_or(INVALID)?;
        let mut shared = &Value::Null;
        let mut resources = Value::Array(Vec::new());
        let mut count = 0;
        let mut contact = &Value::Null;
        if let Some(course) = row["course_run_id"].as_str() {
            if !courses.contains_key(course) {
                courses.insert(course.to_string(), course_info(db, course).await?);
            }
            let info = courses.get(course).ok_or(INVALID)?;
            shared = &info.0;
            resources = info.1.clone();
            count = info.2;
            if row["customer"] == true {
                contact = &info.3
            }
        }
        let object = row.as_object_mut().ok_or(INVALID)?;
        object.remove("customer");
        row["course_contact"] = contact.clone();
        row["shared_preparation"] = shared.clone();
        row["course_resources"] = resources;
        row["course_resource_count"] = json!(count);
        row["documents"] = docs.clone();
        row["document_count"] = json!(total);
        sessions.push(row);
    }
    Ok(json!({"day":day.to_string(),"time_zone":a.zone,"sessions":sessions}))
}
