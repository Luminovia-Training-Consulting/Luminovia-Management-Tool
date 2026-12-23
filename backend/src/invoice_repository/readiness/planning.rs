use super::*;
use crate::invoice_repository::period as clock;
mod dao;
pub(super) use dao::signatures;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SetCourseStartResponsibilityInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Assign {
    p_course_run_id: String,
    p_responsible: String,
    p_backup: Option<String>,
    p_version: i32,
}
pub(super) async fn assign(db: &mut PgConnection, p: Assign) -> Result<Value> {
    let key = id(&p.p_course_run_id)?;
    let who = id(&p.p_responsible)?;
    let backup = p.p_backup.as_deref().map(id).transpose()?;
    target(db, &key).await?;
    let a = actor(db).await?;
    if !a.manager {
        return Err(DENIED);
    }
    let locked = dao::lock_profiles(db, &who, backup.as_deref()).await?;
    if !locked.contains(&a.key) || !actor(db).await?.manager {
        return Err(DENIED);
    }
    dao::lock_run(db).await?.ok_or(DENIED)?;
    if !locked.contains(&who)
        || backup
            .as_ref()
            .is_some_and(|id| id == &who || !locked.contains(id))
    {
        return Err(BAD);
    }
    let saved = dao::saved_policy(db, &key).await?;
    if let Some((person, other, version)) = &saved
        && person == &who
        && other == &backup
        && (*version == p.p_version || p.p_version.checked_add(1) == Some(*version))
    {
        return Ok(json!(version));
    }
    if saved.map_or(0, |x| x.2) != p.p_version {
        return Err(STALE);
    }
    let next = p.p_version.checked_add(1).ok_or(STALE)?;
    dao::save_policy(db, key, who, backup, next).await?;
    Ok(json!(next))
}
async fn courses(
    db: &mut PgConnection,
    key: Option<&str>,
    planning: bool,
    at: Timestamp,
) -> Result<(Vec<PgRow>, facts::Windows)> {
    if let Some(key) = key {
        target(db, key).await?;
        if planning {
            dao::allowed(db, key).await?.ok_or(DENIED)?;
        }
        let selected = dao::selected(db, key, planning).await?;
        if !planning && selected.is_empty() {
            return Err(DENIED);
        }
        let times = facts::windows(db, &selected).await?;
        return Ok((selected, times));
    }
    // A range lookup narrows the candidates. An earlier session outside
    // the range can still exclude the course from the planning window.
    let lower = clock::shift(at, if planning { -86400 } else { -30 * 86400 })?;
    let upper = clock::shift(at, 7 * 86400)?;
    let rows = bounded(dao::range(db, utc(lower), planning.then(|| utc(upper))).await?)?;
    let times = facts::windows(db, &rows).await?;
    let mut ranked = Vec::with_capacity(rows.len());
    for row in rows {
        let id: String = row.try_get("id")?;
        let window = times.get(&id);
        if planning
            && !window.is_some_and(|&(start, end)| (lower..=upper).contains(&start) && end > lower)
        {
            continue;
        }
        ranked.push((window.map(|w| w.0), id, row));
    }
    ranked.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    if !planning {
        ranked.truncate(250);
    }
    Ok((ranked.into_iter().map(|(_, _, row)| row).collect(), times))
}
async fn company_managed_runs(db: &mut PgConnection, runs: &[PgRow]) -> Result<BTreeSet<String>> {
    let mut ids = Vec::with_capacity(runs.len());
    for row in runs {
        ids.push(row.try_get::<String, _>("id")?);
    }
    if ids.is_empty() {
        return Ok(BTreeSet::new());
    }
    let (sql, args) = crate::invoice_repository::builder::statement(
        sea_query::Query::select()
            .expr_as(crate::invoice_repository::builder::text("id"), "id")
            .from(("private", "start_run_index_v2"))
            .and_where(crate::invoice_repository::builder::uuid_set("id", &ids))
            .and_where(sea_query::Expr::col("company_manager")),
    );
    let matched: Vec<String> = sqlx::query_scalar_with(sql, args).fetch_all(db).await?;
    Ok(matched.into_iter().collect())
}
pub(super) async fn read(db: &mut PgConnection, p: Course) -> Result<Value> {
    let a = actor(db).await?;
    let key = p.p_course_run_id.as_deref().map(id).transpose()?;
    let mut result = Vec::new();
    let (selected, times) = courses(db, key.as_deref(), false, a.now).await?;
    let company_managed = if a.manager {
        BTreeSet::new()
    } else {
        company_managed_runs(db, &selected).await?
    };
    for page in selected.chunks(batch::PAGE) {
        let mut batch = Batch::page(db, page)?;
        for raw in page {
            let mut course = facts::run(&times, raw)?;
            let is_company_manager = course["id"]
                .as_str()
                .is_some_and(|id| company_managed.contains(id));
            course["company_manager"] = json!(is_company_manager);
            result.push(checklist::snapshot(&mut batch, &a, &course, false).await?);
        }
    }
    Ok(Value::Array(result))
}
pub(super) async fn planning(db: &mut PgConnection, p: Course) -> Result<Value> {
    let a = actor(db).await?;
    let key = p.p_course_run_id.as_deref().map(id).transpose()?;
    if key.is_none() && !a.manager {
        return Err(DENIED);
    }
    let mut staff = Vec::new();
    if key.is_some() && a.manager {
        let names = bounded(dao::staff(db).await?)?;
        staff = names
            .into_iter()
            .map(|(id, name)| json!({"id":id,"name":name}))
            .collect()
    }
    let mut items = Vec::new();
    let (selected, times) = courses(db, key.as_deref(), true, a.now).await?;
    'pages: for page in selected.chunks(batch::PAGE) {
        let mut batch = Batch::page(db, page)?;
        for raw in page {
            let course = facts::run(&times, raw)?;
            let view = checklist::snapshot(&mut batch, &a, &course, true).await?;
            let ready = matches!(view["status"].as_str(), Some("ready" | "completed"));
            if key.is_none() && ready {
                continue;
            }
            let id = course["id"].as_str().ok_or(INVALID)?;
            let policy = facts::policy(raw)?;
            let names = view["prepared_days"]
                .as_array()
                .ok_or(INVALID)?
                .iter()
                .filter_map(|v| v["display_name"].as_str())
                .collect::<BTreeSet<_>>();
            let responsible = if policy["responsible"].is_null() && !names.is_empty() {
                json!(names.into_iter().collect::<Vec<_>>().join(", "))
            } else {
                policy["responsible"].clone()
            };
            let deadline = time(&view["effective_deadline"])?;
            let status = if course["starts_at"].is_null() {
                "unscheduled"
            } else if ready {
                "ready"
            } else if deadline.is_some_and(|d| d <= a.now) {
                "overdue"
            } else {
                "pending"
            };
            let missing = view["checks"]
                .as_array()
                .ok_or(INVALID)?
                .iter()
                .filter(|v| v["applicable"] == true && v["complete"] == false)
                .map(|v| &v["code"])
                .collect::<Vec<_>>();
            items.push(json!({"id":id,"title":course["title"],"starts_at":course["starts_at"],"time_zone":course["time_zone"],"deadline":view["effective_deadline"],"status":status,"missing":missing,"responsible":responsible,"backup":policy["backup"],"version":policy["version"].as_i64().unwrap_or_default(),"responsible_id":policy["responsible_id"],"backup_id":policy["backup_id"]}));
            if items.len() == 100 {
                break 'pages;
            }
        }
    }
    Ok(json!({"items":items,"can_manage":a.manager,"staff":staff}))
}
