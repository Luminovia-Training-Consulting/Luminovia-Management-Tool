use super::*;
mod wire_read_dao;
pub use wire_read_dao::company_create_hooks;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    p_organisation_id: String,
    p_mode: String,
    p_lead_hours: i32,
    p_expected_revision: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    #[serde(deserialize_with = "nullable_id")]
    p_id: Option<String>,
    p_payload: Value,
}
fn nullable_id<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}

pub(super) async fn settings(db: &mut PgConnection, p: Organisation) -> Result<Value> {
    context(db, &id(&p.p_organisation_id)?).await?;
    visibility(db).await?.ok_or(DENIED)
}
pub(super) async fn visibility(db: &mut PgConnection) -> Result<Option<Value>> {
    let Some(r) = crate::invoice_repository::projection_dao::catalogue_visibility()
        .row_optional(db)
        .await?
    else {
        return Ok(None);
    };
    Ok(Some(
        json!({"mode":r.try_get::<Option<&str>,_>("mode")?.unwrap_or("inherit"),
 "lead_hours":r.try_get::<Option<i32>,_>("lead_hours")?.unwrap_or(r.try_get::<i32,_>("default_hours")?),
 "revision":r.try_get::<Option<i32>,_>("revision")?.unwrap_or_default()}),
    ))
}
pub(super) async fn change(db: &mut PgConnection, p: Policy) -> Result<Value> {
    let key = id(&p.p_organisation_id)?;
    actor(db, Some(&key), true, false).await?;
    lock(db).await?;
    policy(db, &key, &p.p_mode, p.p_lead_hours, p.p_expected_revision).await
}
pub(super) async fn policy(
    db: &mut PgConnection,
    key: &str,
    mode: &str,
    hours: i32,
    expected: i32,
) -> Result<Value> {
    if !matches!(
        mode,
        "inherit" | "scheduled" | "on_confirmation" | "management_only"
    ) || !(0..=8760).contains(&hours)
        || expected < 0
    {
        return Err(BAD);
    }
    let current = visibility(db).await?.ok_or(DENIED)?;
    if current["revision"] != expected {
        return Err(STALE);
    }
    let next = expected.checked_add(1).ok_or(STALE)?;
    let n = if expected == 0 {
        crate::invoice_repository::insert_dao::catalogue_org_policy(&mut *db, key, mode, hours)
            .await?
    } else {
        crate::invoice_repository::mutation_dao::update_catalogue_org_policy(
            &mut *db, mode, hours, next, expected,
        )
        .await?
    };
    if n.rows_affected() != 1 {
        return Err(STALE);
    }
    audit(
        db,
        key,
        "assignment.customer_visibility_changed",
        json!({"mode":mode,"lead_hours":hours}),
    )
    .await?;
    Ok(json!({"mode":mode,"lead_hours":hours,"revision":next}))
}
pub(super) async fn lock(db: &mut PgConnection) -> Result<()> {
    crate::invoice_repository::row_dao::catalogue_org_company_on_id_update()
        .optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    let create = p.p_id.is_none();
    let key = match p.p_id {
        Some(key) => id(&key)?,
        None => crate::invoice_repository::request_keys::fresh()?,
    };
    let a = actor(db, Some(&key), true, false).await?;
    if !flag(&a, "companies")? {
        return Err(DENIED);
    }
    let req = p
        .p_payload
        .get("premium_request_id")
        .map(|v| id(v.as_str().ok_or(BAD)?))
        .transpose()?;
    if let Some(req) = &req {
        if !create || p.p_payload["archived"] == true {
            return Err(BAD);
        }
        if !(flag(&a, "admin")? || flag(&a, "management")?) {
            return Err(DENIED);
        }
        crate::invoice_repository::context_dao::Lock::actor(
            "organisation-create-premium:",
            format!(":{}", req),
        )
        .acquire(&mut *db)
        .await?;
        if let Some((company, value)) =
            crate::invoice_repository::projection_dao::catalogue_org_history_for_request_id(&req)
                .record_optional::<(String, String)>(&mut *db)
                .await?
        {
            if serde_json::from_str::<Value>(&value).map_err(|_| INVALID)?["organisation_created"]
                != true
            {
                return Err(BAD);
            }
            return Ok(json!(company));
        }
        premium::platform(db).await?;
    }
    if !create {
        lock(db).await?;
    }
    store(db, &key, &p.p_payload, create).await?;
    if let Some(req) = req {
        let result = premium::entitle(db, &key, true, 0, &req, true).await?;
        if result["status"] != "updated" {
            return Err(STALE);
        }
    }
    Ok(json!(key))
}
pub(super) async fn store(db: &mut PgConnection, key: &str, v: &Value, create: bool) -> Result<()> {
    let name = v["name"].as_str().ok_or(BAD)?.trim();
    if name.is_empty() || name.chars().count() > 200 || name.contains('\0') {
        return Err(BAD);
    }
    let country = if v["country"].is_null() {
        None
    } else {
        Some(string(v, "country", 100)?)
    };
    let field = |k: &str, default: &'static str, max| {
        if v.get(k).is_none() {
            Ok(default)
        } else {
            string(v, k, max)
        }
    };
    let zone = field("time_zone", "Europe/Berlin", 128)?;
    crate::invoice_repository::period::arm_zone(db, zone).await?;
    let notes = field("private_notes", "", 8000)?;
    let tags = match v.get("tags") {
        Some(value) => serde_json::from_value::<Vec<String>>(value.clone()).map_err(|_| BAD)?,
        None => vec![],
    };
    if tags.len() > 20
        || tags
            .iter()
            .any(|t| t.contains('\0') || t.chars().count() > 60)
    {
        return Err(BAD);
    }
    let archived = match v.get("archived") {
        Some(b) => b.as_bool().ok_or(BAD)?,
        None => false,
    };
    let old: Option<String> = if create {
        None
    } else {
        crate::invoice_repository::projection_dao::catalogue_org_company()
            .scalar_one(&mut *db)
            .await?
    };
    let date = archived.then(|| old.unwrap_or_else(|| utc(Timestamp::now())));
    let affected = if create {
        wire_read_dao::create(
            &mut *db,
            key,
            name,
            country,
            zone,
            field("industry", "", 200)?,
            field("city", "", 200)?,
            tags,
            date,
        )
        .await?
    } else {
        sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_CATALOGUE_ORG_COMPANY,
        )
        .bind(key)
        .bind(name)
        .bind(country)
        .bind(zone)
        .bind(field("industry", "", 200)?)
        .bind(field("city", "", 200)?)
        .bind(tags)
        .bind(date)
        .execute(&mut *db)
        .await?
        .rows_affected()
    };
    if affected != 1 {
        return Err(STALE);
    }
    if sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_CATALOGUE_ORG_NOTES,
    )
    .bind(notes)
    .execute(&mut *db)
    .await?
    .rows_affected()
        == 0
    {
        sqlx::query(crate::invoice_repository::business_activity::CREATED_CATALOGUE_ORG_NOTES)
            .bind(key)
            .bind(notes)
            .execute(&mut *db)
            .await?;
    }
    audit(db, key, "organisation.saved", json!({"created":create})).await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contact {
    #[serde(deserialize_with = "nullable_id")]
    p_id: Option<String>,
    p_organisation_id: String,
    p_payload: Value,
}
pub(super) async fn contact(db: &mut PgConnection, p: Contact) -> Result<Value> {
    let company = id(&p.p_organisation_id)?;
    let key = p.p_id.as_deref().map(id).transpose()?;
    if !flag(&actor(db, Some(&company), true, false).await?, "companies")? {
        return Err(DENIED);
    }
    save_contact(db, &company, key.as_deref(), &p.p_payload)
        .await
        .map(Value::String)
}
pub(super) async fn save_contact(
    db: &mut PgConnection,
    company: &str,
    key: Option<&str>,
    v: &Value,
) -> Result<String> {
    let field = |k: &str| match &v[k] {
        Value::Null => Ok(""),
        Value::String(s) if !s.contains('\0') => Ok(s.as_str()),
        _ => Err(BAD),
    };
    let name = field("name")?.trim();
    let email = field("email")?;
    if name.is_empty()
        || name.chars().count() > 120
        || email.chars().count() > 254
        || (!email.is_empty() && !crate::invoice_repository::links::reachable(name, email, ""))
    {
        return Err(BAD);
    }
    let archived = v
        .get("archived")
        .map(|x| x.as_bool().ok_or(BAD))
        .transpose()?
        .unwrap_or(false);
    context(db, company).await?;
    crate::invoice_repository::row_dao::catalogue_org_company_on_id_share()
        .optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    let old = if let Some(k) = key {
        crate::invoice_repository::projection_dao::catalogue_org_contacts_for_id(&k)
            .scalar_optional::<Option<String>>(&mut *db)
            .await?
            .ok_or(BAD)?
    } else {
        None
    };
    let date = archived.then(|| old.unwrap_or_else(|| utc(Timestamp::now())));
    let sql = if key.is_some() {
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_CATALOGUE_ORG_CONTACTS
    } else {
        crate::invoice_repository::business_activity::CREATED_CATALOGUE_ORG_CONTACTS
    };
    let saved: String = sqlx::query_scalar(sql)
        .bind(key.unwrap_or(company))
        .bind(name)
        .bind(field("position")?)
        .bind(email)
        .bind(field("phone")?)
        .bind(field("notes")?)
        .bind(date)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(STALE)?;
    audit(
        db,
        &saved,
        "organisation.contact.saved",
        json!({"organisation_id":company,"created":key.is_none()}),
    )
    .await?;
    Ok(saved)
}
