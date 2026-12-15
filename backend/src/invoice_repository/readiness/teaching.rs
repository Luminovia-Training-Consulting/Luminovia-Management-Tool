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
        .bind(version.checked_add(1).ok_or(STALE)?)
        .bind(jiff::Timestamp::now().to_string())
        .fetch_optional(db)
        .await?
        .ok_or(STALE)?;
    Ok(json!({"materials_ready":m,"location_ready":l,"contact_ready":c,"version":v}))
}
#[derive(Default)]
struct Page {
    files: Vec<Value>,
    total: usize,
}

// Resolve one bounded page per distinct key. Count overflow in Rust using
// only owner IDs from the same repeatable-read snapshot.
async fn pages(
    db: &mut PgConnection,
    ids: &[&str],
    courses: bool,
) -> Result<HashMap<String, Page>> {
    let mut result = HashMap::with_capacity(ids.len());
    if ids.is_empty() {
        return Ok(result);
    }
    let (page, tail, limit) = if courses {
        (
            "select k.id::text owner_id,f.id::text,f.version_id::text,f.name,f.sha256,f.category
          from unnest($1::text[]::uuid[]) k(id) cross join lateral (
            select id,version_id,name,sha256,category,created_at from private.start_materials
            where run_id=k.id order by created_at,id limit 10
          ) f order by k.id,f.created_at,f.id",
            "select k.id::text from unnest($1::text[]::uuid[]) k(id) cross join lateral (
            select 1 from private.start_materials where run_id=k.id offset 10
          ) f",
            10,
        )
    } else {
        ("select k.id::text owner_id,f.id::text,f.name
          from unnest($1::text[]::uuid[]) k(id) cross join lateral (
            select id,name,created_at from private.start_job_files
            where job_id=k.id and direct_job=job_id and kind='material' order by created_at,id limit 20
          ) f order by k.id,f.created_at,f.id",
         "select k.id::text from unnest($1::text[]::uuid[]) k(id) cross join lateral (
            select 1 from private.start_job_files where job_id=k.id and direct_job=job_id and kind='material' offset 20
          ) f",20)
    };
    for r in sqlx::query(page).bind(ids).fetch_all(&mut *db).await? {
        let owner: String = r.try_get("owner_id")?;
        let entry: &mut Page = result.entry(owner).or_default();
        let mut file = json!({"id":r.try_get::<&str,_>("id")?,"name":r.try_get::<&str,_>("name")?});
        if courses {
            for field in ["version_id", "sha256", "category"] {
                file[field] = json!(r.try_get::<&str, _>(field)?);
            }
        }
        entry.files.push(file);
        entry.total += 1;
    }
    let full: Vec<_> = result
        .iter()
        .filter(|(_, p)| p.total == limit)
        .map(|(k, _)| k.clone())
        .collect();
    if !full.is_empty() {
        let mut stream = sqlx::query(tail).bind(full).fetch(db);
        while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            result
                .get_mut(row?.try_get::<&str, _>(0)?)
                .ok_or(INVALID)?
                .total += 1;
        }
    }
    Ok(result)
}

async fn preparation(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<HashMap<String, (usize, usize)>> {
    let mut counts = HashMap::with_capacity(ids.len());
    if ids.is_empty() {
        return Ok(counts);
    }
    let mut stream = sqlx::query(
        "select run_id::text,done from private.start_preparation
        where run_id=any($1::text[]::uuid[])",
    )
    .bind(ids)
    .fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
        let row = row?;
        let key: &str = row.try_get(0)?;
        let (done, total) = counts.entry(key.to_owned()).or_insert((0, 0));
        *total += 1;
        if *total > super::super::MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        *done += usize::from(row.try_get::<bool, _>(1)?);
    }
    Ok(counts)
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
    let mut jobs = BTreeSet::new();
    let mut courses = BTreeSet::new();
    let mut visible = BTreeSet::new();
    for raw in &rows {
        jobs.insert(raw.try_get::<&str, _>("job_id")?);
        if let Some(key) = raw.try_get::<Option<&str>, _>("course_run_id")? {
            courses.insert(key);
            if raw.try_get::<bool, _>("customer")? {
                visible.insert(key);
            }
        }
    }
    let courses: Vec<_> = courses.into_iter().collect();
    let documents = pages(db, &jobs.into_iter().collect::<Vec<_>>(), false).await?;
    let materials = pages(db, &courses, true).await?;
    let tasks = preparation(db, &courses).await?;
    let contacts = schedule::contacts(db, &visible.into_iter().collect::<Vec<_>>()).await?;
    let empty = Page::default();
    let mut sessions = Vec::with_capacity(rows.len());
    for raw in &rows {
        let mut row = facts::session(raw)?;
        let docs = documents
            .get(raw.try_get::<&str, _>("job_id")?)
            .unwrap_or(&empty);
        let course = raw.try_get::<Option<&str>, _>("course_run_id")?;
        let resources = course.and_then(|id| materials.get(id)).unwrap_or(&empty);
        let contact = course
            .filter(|_| row["customer"] == true)
            .and_then(|id| contacts.get(id));
        row.as_object_mut().ok_or(INVALID)?.remove("customer");
        row["course_contact"] = contact.cloned().unwrap_or_default();
        row["shared_preparation"] = course
            .map(|id| {
                let (done, total) = tasks.get(id).copied().unwrap_or_default();
                json!({"done":done,"total":total})
            })
            .unwrap_or_default();
        row["course_resources"] = Value::Array(resources.files.clone());
        row["course_resource_count"] = json!(resources.total);
        row["documents"] = Value::Array(docs.files.clone());
        row["document_count"] = json!(docs.total);
        sessions.push(row);
    }
    Ok(json!({"day":day.to_string(),"time_zone":a.zone,"sessions":sessions}))
}
