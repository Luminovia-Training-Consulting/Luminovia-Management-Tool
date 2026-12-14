use super::*;
pub(super) const CONFLICT: ReadError = ReadError::Conflict;

pub(super) async fn membership_lock(db: &mut PgConnection, user: &str) -> Result<()> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('participant-membership:'||$1,0))")
        .bind(user)
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn require(db: &mut PgConnection, query: &'static str) -> Result<()> {
    sqlx::query(query).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn company_lock(db: &mut PgConnection) -> Result<bool> {
    let edition: String =
        sqlx::query_scalar("select edition::text from private.participant_writable")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let internal = edition == "internal";
    if internal {
        require(
            db,
            "select enabled from private.participant_lock_platform for share",
        )
        .await?;
    } else {
        require(
            db,
            "select singleton from private.participant_lock_installation for share",
        )
        .await?;
    }
    require(
        db,
        "select id from private.participant_lock_company for share",
    )
    .await?;
    Ok(internal)
}
pub(super) async fn client_lock(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select organisation_id from private.participant_lock_client for share")
        .fetch_all(db)
        .await?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Class {
    p_organisation_id: String,
    p_user_id: String,
    p_expected_version: i32,
    p_class_id: Value,
}
pub(super) async fn class(db: &mut PgConnection, p: Class) -> Result<Value> {
    let user = uuid(&p.p_user_id)?;
    scope(db, &p.p_organisation_id, Some(&user)).await?;
    let edition: String =
        sqlx::query_scalar("select edition::text from private.participant_writable")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if edition != "internal" {
        require(
            db,
            "select singleton from private.participant_lock_installation for share",
        )
        .await?;
    }
    if p.p_expected_version < 1 {
        return Err(BAD);
    }
    let selected = match p.p_class_id {
        Value::Null => None,
        Value::String(id) => Some(uuid(&id)?),
        _ => return Err(BAD),
    };
    membership_lock(db, &user).await?;
    if !company_lock(db).await? {
        sqlx::query("select id from private.participant_lock_people order by id for share")
            .fetch_all(&mut *db)
            .await?;
        sqlx::query("select user_id,role from private.participant_lock_roles order by user_id,role for share").fetch_all(&mut *db).await?;
        require(
            db,
            "select version from private.participant_class_membership for share",
        )
        .await?;
        client_lock(db).await?;
    }
    let (version, previous): (i32, Option<String>) = sqlx::query_as(
        "select version,class_id::text from private.participant_class_membership for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if let Some(id) = &selected {
        sqlx::query("select id from private.participant_class_options where id=$1::text::uuid for key share")
            .bind(id).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    }
    if version != p.p_expected_version {
        return Err(CONFLICT);
    }
    if previous != selected {
        let next = version.checked_add(1).ok_or(CONFLICT)?;
        let changed=sqlx::query("update private.participant_class_membership set version=$1,class_id=$2::text::uuid where version=$3")
            .bind(next).bind(&selected).bind(version).execute(&mut *db).await?;
        if changed.rows_affected() != 1 {
            return Err(CONFLICT);
        }
        sqlx::query(
            "insert into private.participant_class_audit(actor_id,action,resource_id,details)
            values(auth.uid(),'company.participant_class_changed',$1::text::uuid,$2::text::jsonb)",
        )
        .bind(p.p_organisation_id)
        .bind(json!({"user_id":user,"class_id":selected}).to_string())
        .execute(db)
        .await?;
    }
    Ok(Value::Null)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    p_organisation_id: String,
    p_user_id: String,
    p_expected: Value,
    p_payload: Details,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Details {
    display_name: String,
    locale: String,
    time_zone: String,
}
pub(super) async fn save(db: &mut PgConnection, p: Profile) -> Result<Value> {
    let person = Person {
        p_user_id: uuid(&p.p_user_id)?,
        p_organisation_id: uuid(&p.p_organisation_id)?,
    };
    scope(db, &person.p_organisation_id, Some(&person.p_user_id)).await?;
    require(db, "select display_name from private.participant_profile").await?;
    membership_lock(db, &person.p_user_id).await?;
    company_lock(db).await?;
    sqlx::query("select id from private.participant_lock_people order by id for no key update")
        .fetch_all(&mut *db)
        .await?;
    client_lock(db).await?;
    let current = sqlx::query(
        "select display_name,locale::text,time_zone from private.participant_profile_write",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if p.p_expected
        != json!({"display_name":current.try_get::<&str,_>("display_name")?,
        "locale":current.try_get::<&str,_>("locale")?,"time_zone":current.try_get::<&str,_>("time_zone")?})
    {
        return Err(CONFLICT);
    }
    let data = p.p_payload;
    let name = data.display_name.trim_matches(' ');
    if !(1..=120).contains(&name.chars().count())
        || !matches!(data.locale.as_str(), "de" | "en")
        || name.contains('\0')
        || data.time_zone.contains('\0')
    {
        return Err(BAD);
    }
    sqlx::query("select name from pg_catalog.pg_timezone_names where name=$1")
        .bind(&data.time_zone)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    let changed = sqlx::query(
        "update private.participant_profile_write set display_name=$1,locale=$2,time_zone=$3",
    )
    .bind(name)
    .bind(data.locale)
    .bind(data.time_zone)
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(CONFLICT);
    }
    sqlx::query("insert into private.participant_profile_audit(actor_id,action,resource_id,details)
        values(auth.uid(),'account.profile_updated',$1::text::uuid,$2::text::jsonb)")
        .bind(&person.p_user_id).bind(json!({"fields":["display_name","locale","time_zone"],"organisation_id":person.p_organisation_id}).to_string()).execute(&mut *db).await?;
    profile(db, person).await
}
