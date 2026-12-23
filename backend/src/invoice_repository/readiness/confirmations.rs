use super::*;
mod dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "MarkCourseDayPreparedInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Day {
    p_run_id: String,
    p_day: String,
    p_schedule_key: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetCourseAccessPreparedInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Access {
    p_run_id: String,
    p_access_key: String,
    p_prepared: bool,
}

async fn begin(db: &mut PgConnection, key: &str) -> Result<Actor> {
    let a = account(db).await?;
    target(db, key).await?;
    dao::lock_actor(db).await?;
    Ok(a)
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
    let now = jiff::Timestamp::now().to_string();
    if dao::save_day(db, &key, &day, actual, &now).await? {
        dao::activity(db, &key, "course.preparation.day_confirmed", &now).await?;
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
    let now = jiff::Timestamp::now().to_string();
    let (changed, action) = if p.p_prepared {
        (
            dao::confirm_access(db, &key, &actual, &now).await?,
            "course.preparation.access_confirmed",
        )
    } else {
        (
            dao::reopen_access(db, &key, &actual).await?,
            "course.preparation.access_reopened",
        )
    };
    if changed {
        dao::activity(db, &key, action, &now).await?;
    }
    Ok(json!(key))
}
