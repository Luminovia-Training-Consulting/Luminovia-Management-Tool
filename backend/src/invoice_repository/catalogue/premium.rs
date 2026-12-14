use super::*;
use crate::invoice_repository::consent_effects;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Activation {
    p_organisation_id: String,
    p_field: String,
    p_enabled: bool,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Toggle {
    p_organisation_id: String,
    p_enabled: bool,
    p_expected_version: i32,
    p_request_id: String,
}

pub(super) async fn platform(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select enabled from private.catalogue_lms_platform for share")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn read(db: &mut PgConnection, p: Organisation) -> Result<Value> {
    context(db, &id(&p.p_organisation_id)?).await?;
    state(db).await
}
pub(super) async fn state(db: &mut PgConnection) -> Result<Value> {
    let row = sqlx::query(
        "select enabled,activation,self_service,version,staff from private.catalogue_licence",
    )
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    let enabled = row
        .try_get::<Option<bool>, _>("enabled")?
        .unwrap_or_default();
    Ok(
        json!({"entitled":enabled,"active":enabled&&flag(&row,"activation")?,
 "delegated":row.try_get::<Option<bool>,_>("self_service")?.unwrap_or_default(),
 "version":row.try_get::<Option<i32>,_>("version")?.unwrap_or_default(),
 "can_delegate":flag(&row,"staff")?}),
    )
}
async fn locked(db: &mut PgConnection) -> Result<Value> {
    sqlx::query("select id from private.catalogue_lms_company for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if state(db).await?["can_delegate"] != true {
        sqlx::query("select organisation_id from private.catalogue_lms_membership for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    state(db).await
}
async fn ensure(db: &mut PgConnection, key: &str) -> Result<(bool, bool, i32, Option<i32>)> {
    let read = "select enabled,activation,version,webhook_access_epoch from private.catalogue_lms_settings for update";
    if let Some(row) = sqlx::query_as(read).fetch_optional(&mut *db).await? {
        return Ok(row);
    }
    sqlx::query(crate::invoice_repository::business_activity::CREATED_CATALOGUE_LMS_SETTINGS)
        .bind(key)
        .execute(&mut *db)
        .await?;
    Ok(sqlx::query_as(read).fetch_one(db).await?)
}

pub(super) async fn activation(db: &mut PgConnection, p: Activation) -> Result<Value> {
    let key = id(&p.p_organisation_id)?;
    let version = p.p_expected_version;
    if version < 0 {
        return Err(BAD);
    }
    actor(db, Some(&key), true, false).await?;
    platform(db).await?;
    let current = locked(db).await?;
    let staff = current["can_delegate"] == true;
    let (field, command) = match p.p_field.as_str() {
        "delegation" if staff => (
            "delegated",
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_CATALOGUE_LMS_ENTITLED,
        ),
        "activation" if current["entitled"] == true && (staff || current["delegated"] == true) => (
            "active",
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_CATALOGUE_LMS_SETTINGS,
        ),
        "delegation" | "activation" => return Err(DENIED),
        _ => return Err(BAD),
    };
    if current["version"] != version {
        return Err(STALE);
    }
    if current[field] == p.p_enabled {
        return Ok(current);
    }
    let (enabled, activation, prior, epoch) = ensure(db, &key).await?;
    if prior != version {
        return Err(STALE);
    }
    let after = if field == "active" {
        enabled && p.p_enabled
    } else {
        enabled && activation
    };
    let epoch = consent_effects::next_epoch(epoch, prior, enabled && activation, after)?;
    consent_effects::epoch(db, &key).await?;
    let next = version.checked_add(1).ok_or(STALE)?;
    if sqlx::query(command)
        .bind(p.p_enabled)
        .bind(next)
        .bind(utc(Timestamp::now()))
        .bind(version)
        .bind(epoch)
        .execute(&mut *db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(STALE);
    }
    consent_effects::epoch(db, "").await?;
    audit(
        db,
        &key,
        &format!("company.lms_{}", p.p_field),
        json!({"enabled":p.p_enabled,"version":next}),
    )
    .await?;
    state(db).await
}
pub(super) async fn toggle(db: &mut PgConnection, p: Toggle) -> Result<Value> {
    let key = id(&p.p_organisation_id)?;
    actor(db, Some(&key), true, false).await?;
    platform(db).await?;
    entitle(
        db,
        &key,
        p.p_enabled,
        p.p_expected_version,
        &id(&p.p_request_id)?,
        false,
    )
    .await
}
pub(super) async fn entitle(
    db: &mut PgConnection,
    key: &str,
    enabled: bool,
    version: i32,
    req: &str,
    created: bool,
) -> Result<Value> {
    if version < 0 {
        return Err(BAD);
    }
    if locked(db).await?["can_delegate"] != true {
        return Err(DENIED);
    }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('company-premium:'||$1,0))")
        .bind(key)
        .execute(&mut *db)
        .await?;
    if let Some(r)=sqlx::query("select organisation_id::text,requested_enabled,expected_version,result::text from private.catalogue_org_history where request_id=$1::text::uuid").bind(req).fetch_optional(&mut *db).await?{
 if text(&r,"organisation_id")?!=key||flag(&r,"requested_enabled")?!=enabled||r.try_get::<i32,_>("expected_version")?!=version{return Err(BAD)}
 return serde_json::from_str(text(&r,"result")?).map_err(|_|INVALID)
 }
    let (old, activation, prior, epoch) = ensure(db, key).await?;
    let (status, active, actual) = if version != prior {
        ("conflict", old, prior)
    } else if old == enabled {
        ("unchanged", old, prior)
    } else {
        let next = prior.checked_add(1).ok_or(STALE)?;
        let epoch =
            consent_effects::next_epoch(epoch, prior, old && activation, enabled && activation)?;
        consent_effects::epoch(db, key).await?;
        if sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_CATALOGUE_LMS_ENTITLED_2,
        )
        .bind(enabled)
        .bind(next)
        .bind(utc(Timestamp::now()))
        .bind(prior)
        .bind(epoch)
        .execute(&mut *db)
        .await?
        .rows_affected()
            != 1
        {
            return Err(STALE);
        }
        consent_effects::epoch(db, "").await?;
        ("updated", enabled, next)
    };
    let mut result = json!({"status":status,"enabled":active,"version":actual});
    if created {
        result["organisation_created"] = json!(true);
    }
    sqlx::query("insert into private.catalogue_org_events(actor_id,organisation_id,request_id,previous_enabled,requested_enabled,previous_version,expected_version,result) values(auth.uid(),$1::text::uuid,$2::text::uuid,$3,$4,$5,$6,$7)").bind(key).bind(req).bind(old).bind(enabled).bind(prior).bind(version).bind(status).execute(&mut *db).await?;
    audit(db,key,&format!("company.premium.{status}"),json!({"requested_enabled":enabled,"previous_enabled":old,"expected_version":version,"actual_version":actual,"request_id":req})).await?;
    sqlx::query("insert into private.catalogue_org_history(actor_id,request_id,organisation_id,requested_enabled,expected_version,result) values(auth.uid(),$1::text::uuid,$2::text::uuid,$3,$4,$5::text::jsonb)").bind(req).bind(key).bind(enabled).bind(version).bind(result.to_string()).execute(db).await?;
    Ok(result)
}

pub(super) async fn patch(
    db: &mut PgConnection,
    key: &str,
    req: &str,
    fields: &std::collections::BTreeSet<&str>,
    values: &Value,
) -> Result<()> {
    let mut s = state(db).await?;
    if fields.contains("entitled") {
        let result = entitle(
            db,
            key,
            values["entitled"].as_bool().ok_or(BAD)?,
            records::version(&s, "version")?,
            req,
            false,
        )
        .await?;
        if result["status"] == "conflict" {
            return Err(STALE);
        }
        s = state(db).await?;
    }
    for (k, field) in [("delegated", "delegation"), ("active", "activation")] {
        if fields.contains(k) && s[k] != values[k] {
            s = activation(
                db,
                Activation {
                    p_organisation_id: key.to_owned(),
                    p_field: field.to_owned(),
                    p_enabled: values[k].as_bool().ok_or(BAD)?,
                    p_expected_version: records::version(&s, "version")?,
                },
            )
            .await?;
        }
    }
    Ok(())
}
