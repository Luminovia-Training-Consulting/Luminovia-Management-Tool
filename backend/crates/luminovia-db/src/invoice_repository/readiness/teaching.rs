use super::*;
mod dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveTeachingPreparationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Preparation {
    p_claim_id: String,
    p_item: String,
    p_done: bool,
    p_expected_version: i32,
}
pub(super) async fn prepare(db: &mut PgConnection, p: Preparation) -> Result<Value> {
    let claim = id(&p.p_claim_id)?;
    let item = match p.p_item.as_str() {
        "materials_ready" => "materials_ready",
        "location_ready" => "location_ready",
        "contact_ready" => "contact_ready",
        _ => return Err(BAD),
    };
    let version = dao::lock_check(db, &claim).await?;
    if version != p.p_expected_version {
        return Err(STALE);
    }
    let (m, l, c, v) = dao::set_check(
        db,
        &claim,
        item,
        p.p_done,
        version,
        version.checked_add(1).ok_or(STALE)?,
        &jiff::Timestamp::now().to_string(),
    )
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
    let limit = if courses { 10 } else { 20 };
    for r in dao::file_page(db, ids, courses).await? {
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
        dao::visit_file_tail(db, &full, courses, |owner| {
            result.get_mut(owner).ok_or(INVALID)?.total += 1;
            Ok(())
        })
        .await?;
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
    dao::visit_preparation(db, ids, |key, ready| {
        let (done, total) = counts.entry(key.to_owned()).or_insert((0, 0));
        *total += 1;
        if *total > super::super::MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        *done += usize::from(ready);
        Ok(())
    })
    .await?;
    Ok(counts)
}
pub(super) async fn day(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let a = actor(db).await?;
    let zone = TimeZone::get(&a.zone).map_err(|_| INVALID)?;
    let day = zone.to_datetime(a.now).date();
    let start = midnight(day, &zone)?;
    let end = midnight(day.tomorrow().map_err(|_| INVALID)?, &zone)?;
    let rows = dao::sessions(db, utc(start), utc(end)).await?;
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
