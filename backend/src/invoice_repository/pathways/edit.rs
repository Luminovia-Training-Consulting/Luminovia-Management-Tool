use super::*;

pub(super) async fn begin(
    db: &mut PgConnection,
    pid: &str,
    org: &str,
    person: &str,
) -> Result<Option<PgRow>> {
    scope(db, pid, org, person).await?;
    let a = actor(db).await?;
    if !flag(&a, "writable")? || (!person.is_empty() && !flag(&a, "staff")?) {
        return Err(DENIED);
    }
    if text(&a, "edition")? != "internal" {
        sqlx::query("select singleton from private.path_lock_identity for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    if person.is_empty() {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended('learning-program:'||$1,0))")
            .bind(pid)
            .execute(&mut *db)
            .await?;
    }
    let existing = sqlx::query("select id from private.path_write_program for update")
        .fetch_optional(&mut *db)
        .await?;
    if existing.is_none() {
        if org.is_empty() {
            return Err(DENIED);
        }
        return Ok(None);
    }
    let p = selected(db).await?;
    let owner = text(&p, "organisation_id")?;
    if !flag(&p, "manager")? || (!org.is_empty() && owner != org) {
        return Err(DENIED);
    }
    scope(db, pid, &owner, person).await?;
    Ok(Some(p))
}

pub(super) async fn lock_scope(db: &mut PgConnection, participant: bool) -> Result<()> {
    if text(&actor(db).await?, "edition")? == "internal" {
        sqlx::query("select singleton from private.path_lock_platform for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.path_lock_org for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.path_lock_profile order by id for share")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select user_id from private.path_lock_role order by user_id,role for share")
        .fetch_all(&mut *db)
        .await?;
    if participant {
        sqlx::query("select user_id from private.path_lock_placement for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select user_id from private.paths_members where user_id=(select person from private.paths_actor) and active").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    }
    sqlx::query("select organisation_id from private.path_lock_client for share")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select id from private.paths_orgs where manager and id=(select org from private.paths_actor where writable)").fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn audit(
    db: &mut PgConnection,
    pid: &str,
    action: &str,
    details: Value,
) -> Result<()> {
    sqlx::query(crate::admin_activity::PATH_WRITE_AUDIT)
        .bind(action)
        .bind(pid)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn steps(db: &mut PgConnection) -> Result<Vec<(i32, Option<String>)>> {
    Ok(sqlx::query_as(
        "select position::int,course_id::text from private.paths_steps order by position",
    )
    .fetch_all(db)
    .await?)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_program_id: String,
    p_organisation_id: String,
    p_title: String,
    p_description: String,
    p_sequential: bool,
    p_course_ids: Vec<String>,
    p_archived: bool,
    p_expected_version: i32,
}
pub(super) async fn save(db: &mut PgConnection, q: Save) -> Result<Value> {
    let pid = id(&q.p_program_id)?;
    let org = id(&q.p_organisation_id)?;
    let title = q.p_title.trim_matches(' ');
    let description = q.p_description.trim_matches(' ');
    if q.p_expected_version < 0
        || !(1..=140).contains(&title.chars().count())
        || title.chars().any(char::is_control)
        || description.chars().count() > 4000
        || !(2..=30).contains(&q.p_course_ids.len())
    {
        return Err(BAD);
    }
    let ids = q
        .p_course_ids
        .iter()
        .map(|s| id(s))
        .collect::<Result<Vec<_>>>()?;
    let previous = begin(db, &pid, &org, "").await?;
    let mut same = false;
    let mut archived = false;
    let mut version = 0;
    if let Some(p) = &previous {
        let equal = steps(db)
            .await?
            .iter()
            .map(|(_, course)| course.as_ref())
            .eq(ids.iter().map(Some));
        if !equal
            && (parse(&text(p, "path_rules")?)? != json!({})
                || !super::curriculum(db).await?.is_null())
        {
            return Err(STALE);
        }
        same = equal
            && text(p, "title")? == title
            && text(p, "description")? == description
            && flag(p, "sequential")? == q.p_sequential;
        archived = flag(p, "archived")?;
        version = p.try_get("version")?;
    }
    let mut titles = HashMap::<String, String>::new();
    if !same || !q.p_archived {
        if ids.iter().collect::<HashSet<_>>().len() != ids.len() {
            return Err(BAD);
        }
        let runs=sqlx::query("select id from private.path_lock_run where id=any($1::text[]::uuid[]) order by id for share").bind(&ids).fetch_all(&mut *db).await?;
        if runs.len() != ids.len() {
            return Err(DENIED);
        }
        if !same {
            let rows:Vec<(String,String)>=sqlx::query_as("select id::text,title from private.paths_runs where organisation_id=$1::text::uuid and id=any($2::text[]::uuid[])").bind(&org).bind(&ids).fetch_all(&mut *db).await?;
            titles.extend(rows);
        }
    }
    lock_scope(db, false).await?;
    if same && archived == q.p_archived {
        return Ok(json!(pid));
    }
    if version != q.p_expected_version || (!same && has_members(db).await?) {
        return Err(STALE);
    }
    let at: Option<String> = if q.p_archived {
        Some(
            sqlx::query_scalar("select statement_timestamp()::text")
                .fetch_one(&mut *db)
                .await?,
        )
    } else {
        None
    };
    if previous.is_some() {
        let next = version.checked_add(1).ok_or(STALE)?;
        let changed = sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_PATH_WRITE_PROGRAM,
        )
        .bind(title)
        .bind(description)
        .bind(q.p_sequential)
        .bind(at)
        .bind(next)
        .bind(&pid)
        .bind(version)
        .execute(&mut *db)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(STALE);
        }
    } else {
        sqlx::query(crate::invoice_repository::business_activity::CREATED_PATH_WRITE_PROGRAM)
            .bind(&pid)
            .bind(&org)
            .bind(title)
            .bind(description)
            .bind(q.p_sequential)
            .bind(at)
            .execute(&mut *db)
            .await?;
    }
    if !same {
        sqlx::query(crate::invoice_repository::business_activity::DELETED_PATH_WRITE_STEPS)
            .bind(&pid)
            .execute(&mut *db)
            .await?;
        let names: Vec<_> = ids
            .iter()
            .map(|key| titles.remove(key).ok_or(DENIED))
            .collect::<Result<_>>()?;
        sqlx::query(
            crate::invoice_repository::taxonomy::arm(
                db,
                crate::invoice_repository::business_activity::CREATED_PATH_WRITE_STEPS,
            )
            .await?,
        )
        .bind(&pid)
        .bind(&ids)
        .bind(&names)
        .bind(&ids)
        .execute(&mut *db)
        .await?;
    }
    audit(
        db,
        &pid,
        "learning.program.saved",
        json!({"organisation_id":org,"archived":q.p_archived}),
    )
    .await?;
    Ok(json!(pid))
}
