use super::*;
mod wire_read_dao;
pub(super) async fn change(
    db: &mut PgConnection,
    key: &str,
    v: &Value,
    expected: i32,
    remove: bool,
) -> Result<String> {
    let team = value_id(v, "team_id")?;
    let rows = crate::invoice_repository::projection_dao::coursework_teams_by_id()
        .row_all(&mut *db)
        .await?;
    let previous = rows
        .iter()
        .find(|r| text(r, "id").ok() == Some(team.as_str()));
    if previous.map(|r| n(r, "version")).transpose()?.unwrap_or(0) != expected {
        return Err(STALE);
    }
    let locked = previous
        .map(|r| flag(r, "locked"))
        .transpose()?
        .unwrap_or(false);
    if remove {
        if previous.is_none() {
            return Err(DENIED);
        }
        if locked {
            return Err(STALE);
        }
        wire_read_dao::remove(db, &team).await?;
        return Ok(team);
    }
    let title = string(v, "title", 1, 100)?;
    let due = match v.get("due_at").ok_or(BAD)? {
        Value::Null => None,
        t => Some(utc(actions::deadline(t)?)),
    };
    let limit = match v.get("max_attempts") {
        Some(Value::Null) => None,
        Some(l) => Some(number(l, 1, 10)?),
        None => previous
            .map(|r| r.try_get::<Option<i32>, _>("max_attempts"))
            .transpose()?
            .flatten(),
    };
    let rubric = match v.get("rubric") {
        Some(Value::Null) => None,
        Some(r) => {
            actions::rubric(r)?;
            Some(r.to_string())
        }
        None => previous
            .map(|r| r.try_get::<Option<String>, _>("rubric"))
            .transpose()?
            .flatten(),
    };
    let people = v["member_ids"].as_array().ok_or(BAD)?;
    if !(1..=20).contains(&people.len()) {
        return Err(BAD);
    }
    let ids = people
        .iter()
        .map(|u| id(u.as_str().ok_or(BAD)?))
        .collect::<Result<BTreeSet<_>>>()?;
    if ids.len() != people.len() {
        return Err(BAD);
    }
    let ids = ids.into_iter().collect::<Vec<_>>();
    let prior: Vec<String> =
        crate::invoice_repository::projection_dao::coursework_members_for_team_id(&team)
            .scalar_all(&mut *db)
            .await?;
    if prior != ids {
        if locked || wire_read_dao::attempted(&mut *db, &ids).await? {
            return Err(STALE);
        }
        let active = wire_read_dao::enrolled(&mut *db, &ids).await?;
        if active != ids.len() {
            return Err(DENIED);
        }
        if wire_read_dao::other_team(&mut *db, &team, &ids).await? {
            return Err(STALE);
        }
    }
    if previous.is_none() {
        if rows.len() >= 50 {
            return Err(ReadError::TooLarge);
        }
        crate::invoice_repository::insert_dao::cw_assign_teams(
            &mut *db, &team, key, title, due, limit, rubric,
        )
        .await?;
    } else {
        let changed = wire_read_dao::update(
            &mut *db,
            wire_read_dao::UpdateTeamArgs {
                team: &team,
                title,
                due,
                limit,
                rubric,
                version: expected.checked_add(1).ok_or(STALE)?,
                expected,
            },
        )
        .await?;
        if changed != 1 {
            return Err(STALE);
        }
    }
    if prior != ids {
        wire_read_dao::remove_members(&mut *db, &team).await?;
        wire_read_dao::insert_members(db, &team, key, ids).await?;
    }
    Ok(team)
}
