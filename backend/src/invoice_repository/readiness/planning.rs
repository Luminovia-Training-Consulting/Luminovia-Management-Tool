use super::*;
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
    sqlx::query("insert into private.start_assign_policy(course_run_id,responsible_user_id,backup_user_id,version) values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4) on conflict(course_run_id) do update set responsible_user_id=excluded.responsible_user_id,backup_user_id=excluded.backup_user_id,version=excluded.version,checked_at=null")
 .bind(key).bind(who).bind(backup).bind(next).execute(db).await?;
    Ok(json!(next))
}
async fn courses(db: &mut PgConnection, key: Option<&str>, planning: bool) -> Result<Vec<Value>> {
    let rows: Vec<String> = if let Some(key) = key {
        target(db, key).await?;
        if planning {
            sqlx::query("select id from private.start_allowed where id=$1::text::uuid")
                .bind(key)
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        }
        let rows = sqlx::query_scalar::<_, String>(
            "select to_jsonb(r)::text from private.start_runs r where id=$1::text::uuid",
        )
        .bind(key)
        .fetch_all(db)
        .await?;
        if !planning && rows.is_empty() {
            return Err(DENIED);
        }
        rows
    } else if planning {
        bounded(sqlx::query_scalar("select to_jsonb(r)::text from private.start_runs r where not company_only and offered and starts_at between now()-interval '1 day' and now()+interval '7 days' and ends_at>now()-interval '1 day' order by starts_at,id limit 50001").fetch_all(db).await?)?
    } else {
        sqlx::query_scalar("select to_jsonb(r)::text from private.start_runs r where not company_only and (ends_at is null or ends_at>=now()-interval '30 days') order by starts_at nulls first,id limit 250").fetch_all(db).await?
    };
    rows.iter().map(|s| decode(s)).collect()
}
pub(super) async fn read(db: &mut PgConnection, p: Course) -> Result<Value> {
    let a = actor(db).await?;
    let key = p.p_course_run_id.as_deref().map(id).transpose()?;
    let mut result = Vec::new();
    for course in courses(db, key.as_deref(), false).await? {
        result.push(checklist::snapshot(db, &a, &course, false).await?);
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
    for course in courses(db, key.as_deref(), true).await? {
        let view = checklist::snapshot(db, &a, &course, true).await?;
        let ready = matches!(view["status"].as_str(), Some("ready" | "completed"));
        if key.is_none() && ready {
            continue;
        }
        let id = course["id"].as_str().ok_or(INVALID)?;
        let policy:Option<String>=sqlx::query_scalar("select to_jsonb(p)::text from private.start_policies p where course_run_id=$1::text::uuid").bind(id).fetch_optional(&mut *db).await?;
        let policy = policy
            .as_deref()
            .map(decode)
            .transpose()?
            .unwrap_or_default();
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
            break;
        }
    }
    Ok(json!({"items":items,"can_manage":a.manager,"staff":staff}))
}
