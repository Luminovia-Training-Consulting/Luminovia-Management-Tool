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
    {
        return Err(BAD);
    }
    crate::invoice_repository::period::arm_zone(db, zone).await?;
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
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OwnExpertise {
    p_topic_id: String,
    p_selected: bool,
}

pub(super) async fn save_own(db: &mut PgConnection, p: OwnExpertise) -> Result<Value> {
    use crate::invoice_repository::taxonomy;

    let topic = id(&p.p_topic_id)?;
    // Serialize even when the link does not exist yet. Management changes
    // and evidence commands take this profile lock before the topic link.
    let key: String =
        sqlx::query_scalar("select id::text from private.catalogue_lock_profile for no key update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let roles =
        sqlx::query("select role from private.catalogue_lock_roles order by role for share")
            .fetch_all(&mut *db)
            .await?;
    if roles.is_empty() {
        return Err(DENIED);
    }

    let change = if p.p_selected {
        // Active topics only for new links. A repeat must not reset a verification.
        let statement = taxonomy::topics(db, &[&topic], taxonomy::sql::OWN_EXPERTISE).await?;
        sqlx::query(statement)
            .bind(&topic)
            .execute(&mut *db)
            .await?
    } else {
        // An archived topic may still be removed from the user's own selections.
        deselect(db, &key, &topic, Selection::Own).await?
    };
    record_selection(db, &key, &topic, p.p_selected, change, Selection::Own).await?;
    Ok(Value::Null)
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
        sqlx::query(
            crate::invoice_repository::taxonomy::topics(
                db,
                &[topic],
                crate::invoice_repository::taxonomy::sql::LECTURER,
            )
            .await?,
        )
        .bind(key)
        .bind(topic)
        .execute(&mut *db)
        .await?
    } else {
        deselect(db, key, topic, Selection::Managed).await?
    };
    record_selection(db, key, topic, selected, n, Selection::Managed).await
}

async fn record_selection(
    db: &mut PgConnection,
    key: &str,
    topic: &str,
    selected: bool,
    change: sqlx::postgres::PgQueryResult,
    scope: Selection,
) -> Result<()> {
    if change.rows_affected() != 0 {
        audit(
            db,
            key,
            "qualification.expertise_selection_changed",
            json!({"topic_id":topic,"selected":selected}),
        )
        .await?;
    } else if !selected {
        // Repeated removals are a no-op. Never present a verified link as removed.
        let existing = match scope {
            Selection::Own => {
                "select topic_id from private.own_expertise_selected where topic_id=$1::text::uuid"
            }
            Selection::Managed => {
                "select topic_id from private.catalogue_topics where topic_id=$1::text::uuid"
            }
        };
        if sqlx::query(existing)
            .bind(topic)
            .fetch_optional(db)
            .await?
            .is_some()
        {
            return Err(STALE);
        }
    }
    Ok(())
}

enum Selection {
    Own,
    Managed,
}

// The profile and topic selection are locked by the same transaction.
// Unrelated deletes, including profile purge, keep the database hook.
async fn deselect(
    db: &mut PgConnection,
    key: &str,
    topic: &str,
    scope: Selection,
) -> Result<sqlx::postgres::PgQueryResult> {
    let (statement, native) = match scope {
        Selection::Own => (
            "delete from private.own_expertise_links where user_id=$1::text::uuid and topic_id=$2::text::uuid and not verified",
            true,
        ),
        Selection::Managed => (
            "delete from private.catalogue_edit_expertise where user_id=$1::text::uuid and topic_id=$2::text::uuid and not verified",
            matches!(
                sqlx::query_scalar::<_, Option<String>>(
                    "select current_setting('request.path',true)"
                )
                .fetch_one(&mut *db)
                .await?
                .as_deref(),
                Some("/rpc/course_catalogue_json_apply" | "/rpc/set_lecturer_expertise")
            ),
        ),
    };
    if native {
        sqlx::query("select set_config('luminovia.deselect_user',$1::text::uuid::text,true),set_config('luminovia.deselect_topic',$2::text::uuid::text,true)").bind(key).bind(topic).execute(&mut *db).await?;
    }
    let change = sqlx::query(statement)
        .bind(key)
        .bind(topic)
        .execute(&mut *db)
        .await?;
    if native {
        if change.rows_affected() == 1 {
            withdraw(db, key, topic).await?;
        }
        sqlx::query("select set_config('luminovia.deselect_user','',true),set_config('luminovia.deselect_topic','',true)").execute(db).await?;
    }
    Ok(change)
}

async fn withdraw(db: &mut PgConnection, key: &str, topic: &str) -> Result<()> {
    let state:Option<(i32,Option<String>)>=sqlx::query_as("select version,evidence_id::text from private.deselect_state where user_id=$1::text::uuid and topic_id=$2::text::uuid for update").bind(key).bind(topic).fetch_optional(&mut *db).await?;
    let Some((prior, proof)) = state else {
        return Ok(());
    };
    let next = prior.checked_add(1).ok_or(INVALID)?;
    if let Some(id) = proof.as_deref() {
        let active:bool=sqlx::query_scalar("select withdrawn_at is null from private.deselect_proof where id=$1::text::uuid for update").bind(id).fetch_optional(&mut *db).await?.ok_or(STALE)?;
        if active {
            let action_at = jiff::Timestamp::now().to_string();
            sqlx::query("update private.deselect_proof set withdrawn_at=$2::text::timestamptz where id=$1::text::uuid and withdrawn_at is null returning id").bind(id).bind(&action_at).fetch_one(&mut *db).await?;
        }
    }
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_DESELECT_STATE)
        .bind(key)
        .bind(topic)
        .bind(next)
        .bind(prior)
        .fetch_one(&mut *db)
        .await?;
    sqlx::query("insert into private.deselect_events(user_id,topic_id,actor_id,action,version,evidence_id) values($1::text::uuid,$2::text::uuid,auth.uid(),'deselect',$3,$4::text::uuid)").bind(key).bind(topic).bind(next).bind(proof).execute(db).await?;
    Ok(())
}
