use super::*;
pub(super) async fn change(
    db: &mut PgConnection,
    key: &str,
    v: &Value,
    expected: i32,
    remove: bool,
) -> Result<String> {
    let team = value_id(v, "team_id")?;
    let rows=sqlx::query("select id::text,version,locked,max_attempts::int,rubric::text from private.coursework_teams limit 51").fetch_all(&mut *db).await?;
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
        sqlx::query("delete from private.cw_assign_teams where id=$1::text::uuid")
            .bind(&team)
            .execute(db)
            .await?;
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
    let prior:Vec<String>=sqlx::query_scalar("select user_id::text from private.coursework_members where team_id=$1::text::uuid order by user_id")
        .bind(&team).fetch_all(&mut *db).await?;
    if prior != ids {
        if locked||sqlx::query("select id from private.coursework_attempts where team_id is null and user_id=any($1::text[]::uuid[]) limit 1")
            .bind(&ids).fetch_optional(&mut *db).await?.is_some(){return Err(STALE)}
        let active=sqlx::query("select user_id from private.cw_lock_enrolment where status='enrolled' and user_id=any($1::text[]::uuid[]) order by user_id for share")
            .bind(&ids).fetch_all(&mut *db).await?;
        if active.len() != ids.len() {
            return Err(DENIED);
        }
        if sqlx::query("select user_id from private.coursework_members where team_id<>$1::text::uuid and user_id=any($2::text[]::uuid[]) limit 1")
            .bind(&team).bind(&ids).fetch_optional(&mut *db).await?.is_some(){return Err(STALE)}
    }
    if previous.is_none() {
        if rows.len() >= 50 {
            return Err(ReadError::TooLarge);
        }
        sqlx::query("insert into private.cw_assign_teams(id,assignment_id,title,due_at,version,max_attempts,rubric)
            values($1::text::uuid,$2::text::uuid,$3,$4::text::timestamptz,1,$5,$6::text::jsonb)")
            .bind(&team).bind(key).bind(title).bind(due).bind(limit).bind(rubric).execute(&mut *db).await?;
    } else {
        let change=sqlx::query("update private.cw_assign_teams set title=$1,due_at=$2::text::timestamptz,max_attempts=$3,rubric=$4::text::jsonb,version=$5
            where id=$6::text::uuid and version=$7")
            .bind(title).bind(due).bind(limit).bind(rubric).bind(expected.checked_add(1).ok_or(STALE)?).bind(&team).bind(expected).execute(&mut *db).await?;
        if change.rows_affected() != 1 {
            return Err(STALE);
        }
    }
    if prior != ids {
        sqlx::query("delete from private.cw_assign_members where team_id=$1::text::uuid")
            .bind(&team)
            .execute(&mut *db)
            .await?;
        sqlx::query("insert into private.cw_assign_members(assignment_id,team_id,user_id) select $1::text::uuid,$2::text::uuid,u from unnest($3::text[]::uuid[]) u")
            .bind(key).bind(&team).bind(ids).execute(db).await?;
    }
    Ok(team)
}
