use super::*;
fn bounded(value: &Value, key: &str, max: usize) -> Result<()> {
    if !(1..=max).contains(&string(value, key)?.trim_matches(' ').chars().count()) {
        return Err(BAD);
    }
    Ok(())
}
fn validate(content: &Value) -> Result<()> {
    fields(content, &["title", "levels", "competencies"])?;
    bounded(content, "title", 150)?;
    for (key, min, max) in [("levels", 2, 8), ("competencies", 1, 30)] {
        let items = content[key].as_array().ok_or(BAD)?;
        if !(min..=max).contains(&items.len()) {
            return Err(BAD);
        }
        let mut ids = HashSet::new();
        let mut codes = HashSet::new();
        for item in items {
            let uuid = string(item, "id")?;
            if id(uuid)? != uuid || !ids.insert(uuid) {
                return Err(BAD);
            }
            if key == "levels" {
                fields(item, &["id", "title"])?;
                bounded(item, "title", 100)?;
            } else {
                fields(item, &["id", "title", "code"])?;
                bounded(item, "title", 140)?;
                bounded(item, "code", 30)?;
                if !codes.insert(string(item, "code")?.trim_matches(' ').to_lowercase()) {
                    return Err(BAD);
                }
            }
        }
    }
    Ok(())
}
pub(super) async fn update(
    db: &mut PgConnection,
    org: &str,
    data: &Value,
    expected: i32,
    archive: bool,
) -> Result<Value> {
    let key = id(string(data, "id")?)?;
    let next = expected.checked_add(1).ok_or(STALE)?;
    let desired = if archive {
        fields(data, &["id", "archived"])?;
        if expected < 1 {
            return Err(BAD);
        }
        data["archived"].as_bool().ok_or(BAD)?
    } else {
        fields(data, &["id", "content"])?;
        validate(&data["content"])?;
        false
    };
    if expected == 0 {
        sqlx::query(
            "select pg_advisory_xact_lock(hashtextextended('competency-framework:'||$1,0))",
        )
        .bind(org)
        .execute(&mut *db)
        .await?;
        let all: Vec<String> = sqlx::query_scalar("select id::text from private.paths_frameworks")
            .fetch_all(&mut *db)
            .await?;
        if !all.contains(&key) {
            if all.len() >= 20 {
                return Err(BAD);
            }
            let result=sqlx::query("insert into private.path_skill_framework(id,organisation_id,revision) values($1::text::uuid,$2::text::uuid,1)").bind(&key).bind(org).execute(&mut *db).await;
            if let Err(e) = result {
                if e.as_database_error()
                    .is_some_and(|db| db.is_unique_violation())
                {
                    return Err(DENIED);
                }
                return Err(e.into());
            }
        }
    }
    let (head,archived):(i32,bool)=sqlx::query_as("select revision::int,archived from private.path_skill_framework where id=$1::text::uuid for update").bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let current:Option<(i32,String)>=sqlx::query_as("select revision::int,content::text from private.paths_definitions where framework_id=$1::text::uuid order by revision desc limit 1")
 .bind(&key).fetch_optional(&mut *db).await?;
    let content = if archive {
        if desired == archived && (head == expected || head == next) {
            return Ok(json!({"id":key,"revision":head}));
        }
        if head != expected {
            return Err(STALE);
        }
        current.ok_or(INVALID)?.1
    } else {
        if archived {
            return Err(DENIED);
        }
        if let Some((revision, ref existing)) = current {
            if revision == next && parse(existing)? == data["content"] {
                return Ok(json!({"id":key,"revision":next}));
            }
            if revision != expected {
                return Err(STALE);
            }
        } else if expected != 0 {
            return Err(STALE);
        }
        data["content"].to_string()
    };
    sqlx::query("insert into private.path_skill_definition(framework_id,revision,content,created_by) values($1::text::uuid,$2,$3::text::jsonb,auth.uid())")
 .bind(&key).bind(next).bind(content).execute(&mut *db).await?;
    sqlx::query(
        "update private.path_skill_framework set revision=$2,archived=$3 where id=$1::text::uuid",
    )
    .bind(&key)
    .bind(next)
    .bind(desired)
    .execute(&mut *db)
    .await?;
    if archive {
        sqlx::query("insert into private.path_skill_audit(actor_id,action,resource_id,details) values(auth.uid(),'competency.framework_archive_changed',$1::text::uuid,$2::text::jsonb)")
 .bind(&key).bind(json!({"archived":desired,"revision":next}).to_string()).execute(db).await?;
    }
    Ok(json!({"id":key,"revision":next}))
}
pub(super) async fn pin(
    db: &mut PgConnection,
    run: &str,
    data: &Value,
    expected: i32,
) -> Result<Value> {
    fields(data, &["framework_id", "framework_revision"])?;
    let key = id(string(data, "framework_id")?)?;
    let version = number(data, "framework_revision", 1)?;
    let (current, pinned) = competency::pin(db).await?;
    let actual:i32=sqlx::query_scalar("select revision::int from private.path_skill_framework where id=$1::text::uuid and not archived for share").bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if pinned["id"] == key
        && pinned["revision"] == version
        && (expected == current || expected == current - 1)
    {
        return Ok(json!({"revision":current}));
    }
    if current != expected || actual != version {
        return Err(STALE);
    }
    let next = expected.checked_add(1).ok_or(STALE)?;
    sqlx::query("insert into private.path_skill_pins(run_id,revision,framework_id,framework_revision,created_by) values($1::text::uuid,$2,$3::text::uuid,$4,auth.uid())")
 .bind(run).bind(next).bind(key).bind(version).execute(db).await?;
    Ok(json!({"revision":next}))
}
