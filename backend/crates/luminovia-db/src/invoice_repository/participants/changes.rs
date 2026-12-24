use super::*;
pub(super) const CONFLICT: ReadError = ReadError::Conflict;

pub(super) async fn membership_lock(db: &mut PgConnection, user: &str) -> Result<()> {
    crate::invoice_repository::context_dao::Lock::key(format!("participant-membership:{}", user))
        .acquire(db)
        .await?;
    Ok(())
}
pub(super) async fn require(
    db: &mut PgConnection,
    query: crate::invoice_repository::row_dao::Rows,
) -> Result<()> {
    query.optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn company_lock(db: &mut PgConnection) -> Result<bool> {
    let edition: String = crate::invoice_repository::projection_dao::participant_writable()
        .scalar_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let internal = edition == "internal";
    if internal {
        require(
            db,
            crate::invoice_repository::row_dao::participant_lock_platform(),
        )
        .await?;
    } else {
        require(
            db,
            crate::invoice_repository::row_dao::participant_lock_installation(),
        )
        .await?;
    }
    require(
        db,
        crate::invoice_repository::row_dao::participant_lock_company(),
    )
    .await?;
    Ok(internal)
}
pub(super) async fn client_lock(db: &mut PgConnection) -> Result<()> {
    crate::invoice_repository::row_dao::participant_lock_client()
        .drain(db)
        .await?;
    Ok(())
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SetCompanyParticipantClassInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Class {
    p_organisation_id: String,
    p_user_id: String,
    p_expected_version: i32,
    #[cfg_attr(feature = "ts-bindings", ts(type = "string | null"))]
    p_class_id: Value,
}
pub(super) async fn class(db: &mut PgConnection, p: Class) -> Result<Value> {
    let user = uuid(&p.p_user_id)?;
    scope(db, &p.p_organisation_id, Some(&user)).await?;
    let edition: String = crate::invoice_repository::projection_dao::participant_writable()
        .scalar_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if edition != "internal" {
        require(
            db,
            crate::invoice_repository::row_dao::participant_lock_installation(),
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
        crate::invoice_repository::row_dao::participant_lock_people_on_id_sorted_share()
            .drain(&mut *db)
            .await?;
        crate::invoice_repository::projection_dao::participant_lock_roles()
            .row_all(&mut *db)
            .await?;
        require(
            db,
            crate::invoice_repository::row_dao::participant_class_membership(),
        )
        .await?;
        client_lock(db).await?;
    }
    let (version, previous): (i32, Option<String>) =
        crate::invoice_repository::projection_dao::participant_class_membership()
            .record_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if let Some(id) = &selected {
        crate::invoice_repository::row_dao::participant_class_options(id)
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    if version != p.p_expected_version {
        return Err(CONFLICT);
    }
    if previous != selected {
        let next = version.checked_add(1).ok_or(CONFLICT)?;
        let changed = crate::invoice_repository::scoped_activity_dao::Scoped::Class(
            next,
            selected.as_deref(),
            version,
        )
        .execute(db)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(CONFLICT);
        }
        crate::invoice_repository::journal_dao::participant_class_audit(
            db,
            &p.p_organisation_id,
            &(json!({"user_id":user,"class_id":selected}).to_string()),
        )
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
    require(
        db,
        crate::invoice_repository::row_dao::participant_profile(),
    )
    .await?;
    membership_lock(db, &person.p_user_id).await?;
    company_lock(db).await?;
    crate::invoice_repository::row_dao::participant_lock_people_on_id_sorted_no_key_update()
        .drain(&mut *db)
        .await?;
    client_lock(db).await?;
    let current = crate::invoice_repository::projection_dao::participant_profile_write()
        .row_optional(&mut *db)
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
        || !crate::invoice_repository::period::known_zone(&data.time_zone)
    {
        return Err(BAD);
    }
    crate::invoice_repository::period::arm_stored_zone(db, &data.time_zone).await?;
    let changed = crate::invoice_repository::scoped_activity_dao::Scoped::Profile(
        name,
        &data.locale,
        &data.time_zone,
    )
    .execute(db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(CONFLICT);
    }
    crate::invoice_repository::journal_dao::participant_profile_audit(&mut *db,&person.p_user_id,&(json!({"fields":["display_name","locale","time_zone"],"organisation_id":person.p_organisation_id}).to_string())).await?;
    profile(db, person).await
}
