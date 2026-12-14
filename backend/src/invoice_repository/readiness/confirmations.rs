use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Day {
    p_run_id: String,
    p_day: String,
    p_schedule_key: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Access {
    p_run_id: String,
    p_access_key: String,
    p_prepared: bool,
}

async fn begin(db: &mut PgConnection, key: &str) -> Result<Actor> {
    let a = account(db).await?;
    target(db, key).await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended(auth.uid()::text,0))")
        .execute(db)
        .await?;
    Ok(a)
}
async fn activity(db: &mut PgConnection, key: &str, action: &str) -> Result<()> {
    sqlx::query("insert into private.start_confirm_activity(id,actor_id,action,resource_id,created_at) values(gen_random_uuid(),auth.uid(),$1,$2::text::uuid,clock_timestamp()) on conflict do nothing")
 .bind(action).bind(key).execute(db).await?;
    Ok(())
}
pub(super) async fn day(db: &mut PgConnection, p: Day) -> Result<Value> {
    let key = id(&p.p_run_id)?;
    let a = begin(db, &key).await?;
    let day = date(&p.p_day).ok_or(BAD)?.to_string();
    let assignments = schedule::days(db, &key).await?;
    let actual = assignments
        .get(&a.key)
        .and_then(|d| d.get(&day))
        .ok_or(DENIED)?;
    if actual != &p.p_schedule_key {
        return Err(STALE);
    }
    let result=sqlx::query("insert into private.start_confirm_days as d(course_run_id,lecturer_id,teaching_day,schedule_key) values($1::text::uuid,auth.uid(),$2::text::date,$3) on conflict(course_run_id,lecturer_id,teaching_day) do update set schedule_key=excluded.schedule_key,prepared_at=clock_timestamp() where d.schedule_key<>excluded.schedule_key")
 .bind(&key).bind(&day).bind(actual).execute(&mut *db).await?;
    if result.rows_affected() != 0 {
        activity(db, &key, "course.preparation.day_confirmed").await?
    }
    Ok(json!(day))
}
pub(super) async fn access(db: &mut PgConnection, p: Access) -> Result<Value> {
    let key = id(&p.p_run_id)?;
    let a = begin(db, &key).await?;
    let assignments = schedule::days(db, &key).await?;
    let own = assignments.get(&a.key).ok_or(DENIED)?;
    let delivery = schedule::delivery(db, &key).await?;
    let actual = schedule::access_key(&delivery, own).ok_or(DENIED)?;
    if actual != p.p_access_key {
        return Err(STALE);
    }
    let (sql, action) = if p.p_prepared {
        (
            "insert into private.start_confirm_access as a(course_run_id,lecturer_id,access_key) values($1::text::uuid,auth.uid(),$2) on conflict(course_run_id,lecturer_id) do update set access_key=excluded.access_key,confirmed_at=clock_timestamp() where a.access_key is distinct from excluded.access_key",
            "course.preparation.access_confirmed",
        )
    } else {
        (
            "delete from private.start_confirm_access where course_run_id=$1::text::uuid and lecturer_id=auth.uid() and access_key=$2",
            "course.preparation.access_reopened",
        )
    };
    if sqlx::query(sql)
        .bind(&key)
        .bind(actual)
        .execute(&mut *db)
        .await?
        .rows_affected()
        != 0
    {
        activity(db, &key, action).await?
    }
    Ok(json!(key))
}
