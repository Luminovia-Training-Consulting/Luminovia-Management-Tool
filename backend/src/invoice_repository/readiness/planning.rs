use super::*;
use crate::invoice_repository::period as clock;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Assign {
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
    let locked:Vec<String>=sqlx::query_scalar("select id::text from private.start_assign_profiles where id in(auth.uid(),$1::text::uuid,$2::text::uuid) order by id for share").bind(&who).bind(&backup).fetch_all(&mut *db).await?;
    if !locked.contains(&a.key) || !actor(db).await?.manager {
        return Err(DENIED);
    }
    sqlx::query("select id from private.start_assign_run for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if !locked.contains(&who)
        || backup
            .as_ref()
            .is_some_and(|id| id == &who || !locked.contains(id))
    {
        return Err(BAD);
    }
    let saved:Option<(String,Option<String>,i32)>=sqlx::query_as("select responsible_user_id::text,backup_user_id::text,version from private.start_assign_policy where course_run_id=$1::text::uuid").bind(&key).fetch_optional(&mut *db).await?;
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
    sqlx::query(crate::activity_facts_sql::START_POLICY)
        .bind(key)
        .bind(who)
        .bind(backup)
        .bind(next)
        .execute(db)
        .await?;
    Ok(json!(next))
}
// Only planning needs policy data. Fetch it with the scoped run list so
// ownership never causes a separate database request per item.
macro_rules! runs {
    ($($tail:literal),+) => {concat!("select r.id::text,r.organisation_id::text,r.time_zone,r.delivery_type,
        r.title,r.organisation_name,r.customer,r.company_only,r.preparation_deadline::text ",$($tail),+)}
}
macro_rules! planned {
    ($tail:literal) => {
        runs!(
            ",p.responsible,p.backup,p.version,p.responsible_id::text,p.backup_id::text
        from private.start_run_index_v2 r left join private.start_policies p on p.course_run_id=r.id ",
            $tail
        )
    };
}
async fn courses(
    db: &mut PgConnection,
    key: Option<&str>,
    planning: bool,
    at: Timestamp,
) -> Result<(Vec<PgRow>, facts::Windows)> {
    if let Some(key) = key {
        target(db, key).await?;
        let sql = if planning {
            sqlx::query("select id from private.start_allowed where id=$1::text::uuid")
                .bind(key)
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            planned!("where r.id=$1::text::uuid")
        } else {
            runs!("from private.start_run_index_v2 r where r.id=$1::text::uuid")
        };
        let selected = sqlx::query(sql).bind(key).fetch_all(&mut *db).await?;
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
    let rows = if planning {
        bounded(
            sqlx::query(planned!(
                "where not r.company_only and r.offered and exists(
            select from private.start_run_times s where s.course_run_id=r.id
            and s.starts_at between $1::text::timestamptz and $2::text::timestamptz) limit 50001"
            ))
            .bind(utc(lower))
            .bind(utc(upper))
            .fetch_all(&mut *db)
            .await?,
        )?
    } else {
        bounded(sqlx::query(runs!("from private.start_run_index_v2 r where not r.company_only and
            (not exists(select from private.start_run_times s where s.course_run_id=r.id)
            or exists(select from private.start_run_times s where s.course_run_id=r.id and s.ends_at>=$1::text::timestamptz)) limit 50001"))
            .bind(utc(lower)).fetch_all(&mut *db).await?)?
    };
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
pub(super) async fn read(db: &mut PgConnection, p: Course) -> Result<Value> {
    let a = actor(db).await?;
    let key = p.p_course_run_id.as_deref().map(id).transpose()?;
    let mut result = Vec::new();
    let (selected, times) = courses(db, key.as_deref(), false, a.now).await?;
    for page in selected.chunks(batch::PAGE) {
        let mut batch = Batch::page(db, page)?;
        for raw in page {
            let course = facts::run(&times, raw)?;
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
        let names: Vec<(String, String)> = bounded(
            sqlx::query_as(
                "select id::text,name from private.start_staff order by name,id limit 50001",
            )
            .fetch_all(&mut *db)
            .await?,
        )?;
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
