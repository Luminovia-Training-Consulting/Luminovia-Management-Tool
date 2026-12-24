use super::*;
mod dao;
fn default_true() -> bool {
    true
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "MarkCourseDayPreparedInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Day {
    p_run_id: String,
    p_day: String,
    p_schedule_key: String,
    #[serde(default = "default_true")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_prepared: bool,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_lecturer_id: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetCourseAccessPreparedInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Access {
    p_run_id: String,
    p_access_key: String,
    p_prepared: bool,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_lecturer_id: Option<String>,
}

pub(super) fn target_lecturer(actor: &Actor, requested: Option<&str>) -> Result<String> {
    match requested {
        Some(raw) => {
            let lecturer = id(raw)?;
            if lecturer != actor.key && !actor.manager {
                return Err(DENIED);
            }
            Ok(lecturer)
        }
        None => Ok(actor.key.clone()),
    }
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
    let lecturer = target_lecturer(&a, p.p_lecturer_id.as_deref())?;
    let day = date(&p.p_day).ok_or(BAD)?.to_string();
    let assignments = schedule::days(db, &key).await?;
    let actual = assignments
        .get(&lecturer)
        .and_then(|d| d.get(&day))
        .ok_or(DENIED)?;
    if actual != &p.p_schedule_key {
        return Err(STALE);
    }
    let now = jiff::Timestamp::now().to_string();
    let (changed, action) = if p.p_prepared {
        (
            dao::save_day(db, &key, &lecturer, &day, actual, &now).await?,
            "course.preparation.day_confirmed",
        )
    } else {
        (
            dao::reopen_day(db, &key, &lecturer, &day, actual).await?,
            "course.preparation.day_reopened",
        )
    };
    if changed {
        dao::activity(db, &key, action, &now).await?;
    }
    Ok(json!(day))
}
pub(super) async fn access(db: &mut PgConnection, p: Access) -> Result<Value> {
    let key = id(&p.p_run_id)?;
    let a = begin(db, &key).await?;
    let lecturer = target_lecturer(&a, p.p_lecturer_id.as_deref())?;
    let assignments = schedule::days(db, &key).await?;
    let own = assignments.get(&lecturer).ok_or(DENIED)?;
    let delivery = schedule::delivery(db, &key).await?;
    let actual = schedule::access_key(&delivery, own).ok_or(DENIED)?;
    if actual != p.p_access_key {
        return Err(STALE);
    }
    let now = jiff::Timestamp::now().to_string();
    let (changed, action) = if p.p_prepared {
        (
            dao::confirm_access(db, &key, &lecturer, &actual, &now).await?,
            "course.preparation.access_confirmed",
        )
    } else {
        (
            dao::reopen_access(db, &key, &lecturer, &actual).await?,
            "course.preparation.access_reopened",
        )
    };
    if changed {
        dao::activity(db, &key, action, &now).await?;
    }
    Ok(json!(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(key: &str, manager: bool) -> Actor {
        Actor {
            key: key.to_owned(),
            name: String::new(),
            manager,
            lecturer: !manager,
            now: Timestamp::UNIX_EPOCH,
            zone: "UTC".to_owned(),
        }
    }

    #[test]
    fn target_lecturer_allows_self_or_manager_and_rejects_peer_override() {
        let own_id = "00000000-0000-0000-0000-000000000001";
        let peer_id = "00000000-0000-0000-0000-000000000002";
        let lecturer = actor(own_id, false);
        assert_eq!(target_lecturer(&lecturer, None).unwrap(), own_id);
        assert_eq!(target_lecturer(&lecturer, Some(own_id)).unwrap(), own_id);
        assert!(matches!(
            target_lecturer(&lecturer, Some(peer_id)),
            Err(DENIED)
        ));
        let manager = actor(own_id, true);
        assert_eq!(target_lecturer(&manager, None).unwrap(), own_id);
        assert_eq!(target_lecturer(&manager, Some(peer_id)).unwrap(), peer_id);
        assert!(matches!(
            target_lecturer(&manager, Some("not-a-uuid")),
            Err(BAD)
        ));
    }

    #[test]
    fn day_defaults_to_prepared_without_lecturer_override() {
        let input: Day = serde_json::from_value(json!({
            "p_run_id": "00000000-0000-0000-0000-000000000001",
            "p_day": "2040-01-02",
            "p_schedule_key": "abc",
        }))
        .unwrap();
        assert!(input.p_prepared);
        assert!(input.p_lecturer_id.is_none());
    }
}
