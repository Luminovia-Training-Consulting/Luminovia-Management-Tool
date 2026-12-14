use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Target {
    p_user_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Update {
    p_user_id: String,
    p_payload: Value,
    p_expected: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Expertise {
    p_user_id: String,
    p_topic_id: String,
    p_selected: bool,
}
pub(super) async fn load(
    db: &mut PgConnection,
    a: &PgRow,
    teacher: bool,
    write: bool,
) -> Result<Value> {
    if !flag(a, "roles")? {
        return Err(DENIED);
    }
    if write {
        sqlx::query("select id from private.catalogue_edit_profiles for no key update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    let p =
        sqlx::query("select display_name,locale,time_zone,active from private.catalogue_people")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let roles = sqlx::query_scalar::<_, String>("select role::text from private.catalogue_roles")
        .fetch_all(db)
        .await?;
    // Administrators may manage their peers. Management must not edit a
    // management or admin profile, even if it also has a lecturer role.
    if !flag(a, "admin")?
        && (!flag(a, "management")?
            || roles
                .iter()
                .any(|r| matches!(r.as_str(), "admin" | "management")))
    {
        return Err(DENIED);
    }
    if teacher
        && (!flag(&p, "active")?
            || !roles
                .iter()
                .any(|r| matches!(r.as_str(), "lecturer" | "senior_lecturer")))
    {
        return Err(DENIED);
    }
    Ok(
        json!({"display_name":text(&p,"display_name")?,"locale":text(&p,"locale")?,"time_zone":text(&p,"time_zone")?}),
    )
}
pub(super) async fn read(db: &mut PgConnection, p: Target) -> Result<Value> {
    let a = actor(db, Some(&id(&p.p_user_id)?), false, true).await?;
    if !flag(&a, "users")? {
        return Err(DENIED);
    }
    load(db, &a, false, false).await
}
pub(super) async fn save(db: &mut PgConnection, p: Update) -> Result<Value> {
    let key = id(&p.p_user_id)?;
    let a = actor(db, Some(&key), true, true).await?;
    if !flag(&a, "users")? {
        return Err(DENIED);
    }
    if load(db, &a, false, true).await? != p.p_expected {
        return Err(STALE);
    }
    update(db, &key, &p.p_payload).await
}
pub(super) async fn update(db: &mut PgConnection, key: &str, v: &Value) -> Result<Value> {
    if v.as_object().ok_or(BAD)?.len() != 3 {
        return Err(BAD);
    }
    let name = v["display_name"].as_str().ok_or(BAD)?.trim();
    let locale = string(v, "locale", 2)?;
    let zone = string(v, "time_zone", 128)?;
    if !(1..=120).contains(&name.chars().count())
        || name.contains('\0')
        || !matches!(locale, "de" | "en")
        || TimeZone::get(zone).is_err()
    {
        return Err(BAD);
    }
    let n = sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_CATALOGUE_EDIT_PROFILES,
    )
    .bind(key)
    .bind(name)
    .bind(locale)
    .bind(zone)
    .execute(&mut *db)
    .await?;
    if n.rows_affected() != 1 {
        return Err(DENIED);
    }
    audit(
        db,
        key,
        "account.profile_updated",
        json!({"fields":["display_name","locale","time_zone"]}),
    )
    .await?;
    Ok(json!({"display_name":name,"locale":locale,"time_zone":zone}))
}
pub(super) async fn change(db: &mut PgConnection, p: Expertise) -> Result<Value> {
    let key = id(&p.p_user_id)?;
    let a = actor(db, Some(&key), true, true).await?;
    if !flag(&a, "verify")? {
        return Err(DENIED);
    }
    load(db, &a, true, true).await?;
    select(db, &key, &id(&p.p_topic_id)?, p.p_selected).await?;
    Ok(Value::Null)
}
pub(super) async fn select(
    db: &mut PgConnection,
    key: &str,
    topic: &str,
    selected: bool,
) -> Result<()> {
    let n = if selected {
        sqlx::query(
            "select id from private.catalogue_edit_topics where id=$1::text::uuid for share",
        )
        .bind(topic)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
        sqlx::query("insert into private.catalogue_edit_expertise(user_id,topic_id) values($1::text::uuid,$2::text::uuid) on conflict do nothing")
 .bind(key).bind(topic).execute(&mut *db).await?
    } else {
        sqlx::query("delete from private.catalogue_edit_expertise where topic_id=$1::text::uuid and not verified").bind(topic).execute(&mut *db).await?
    };
    if n.rows_affected() != 0 {
        audit(
            db,
            key,
            "qualification.expertise_selection_changed",
            json!({"topic_id":topic,"selected":selected}),
        )
        .await?;
    } else if !selected
        && sqlx::query(
            "select topic_id from private.catalogue_topics where topic_id=$1::text::uuid",
        )
        .bind(topic)
        .fetch_optional(db)
        .await?
        .is_some()
    {
        return Err(STALE);
    }
    Ok(())
}
